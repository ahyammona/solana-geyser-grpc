use agave_geyser_plugin_interface::geyser_plugin_interface::{
    GeyserPlugin, GeyserPluginError, ReplicaAccountInfoVersions,
    ReplicaTransactionInfoVersions, SlotStatus,
    Result as PluginResult,
};
use tokio::sync::broadcast;
use tokio::runtime::Runtime;
use tonic::transport::Server;
use std::cell::UnsafeCell;
use std::sync::Arc;

mod config;
mod grpc_server;
mod hotspot_tracker;
mod slot_tracker;

// bring proto into scope at crate level so all modules can use it
use grpc_server::proto::{
    geyser_event::Payload,
    AccountUpdate, GeyserEvent, HotspotAlert, SlotHealth,
};
use grpc_server::UpdateSender;
use hotspot_tracker::HotspotTracker;
use slot_tracker::SlotTracker;

const BROADCAST_CAPACITY: usize = 100_000;

/// Inner state that needs mutation through `&self` (required by the GeyserPlugin trait).
/// All callbacks are called from a single thread by the validator, so a plain
/// `UnsafeCell` is sound here — there is no concurrent access.
struct PluginInner {
    hotspot_tracker: HotspotTracker,
    slot_tracker:    SlotTracker,
}

pub struct GrpcGeyserPlugin {
    runtime: Option<Arc<Runtime>>,
    tx:      Option<UpdateSender>,
    inner:   UnsafeCell<PluginInner>,
}

// SAFETY: The validator calls plugin callbacks sequentially from one thread.
unsafe impl Send for GrpcGeyserPlugin {}
unsafe impl Sync for GrpcGeyserPlugin {}

impl Default for GrpcGeyserPlugin {
    fn default() -> Self {
        Self {
            runtime: None,
            tx:      None,
            inner:   UnsafeCell::new(PluginInner {
                hotspot_tracker: HotspotTracker::default(),
                slot_tracker:    SlotTracker::default(),
            }),
        }
    }
}

impl std::fmt::Debug for GrpcGeyserPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "GrpcGeyserPlugin")
    }
}

impl GrpcGeyserPlugin {
    fn send(&self, event: GeyserEvent) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(event);
        }
    }

    /// SAFETY: caller must ensure no other borrow of `inner` is live.
    /// All GeyserPlugin callbacks are invoked sequentially, so this is safe.
    #[inline(always)]
    fn inner_mut(&self) -> &mut PluginInner {
        unsafe { &mut *self.inner.get() }
    }
}

impl GeyserPlugin for GrpcGeyserPlugin {
    fn name(&self) -> &'static str { "solana-geyser-grpc-pro" }

    fn on_load(&mut self, config_file: &str, _is_reload: bool) -> PluginResult<()> {
        env_logger::init();

        let cfg = config::PluginConfig::load(config_file).map_err(|e| {
            GeyserPluginError::ConfigFileReadError { msg: e.to_string() }
        })?;

        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .thread_name("geyser-grpc")
                .enable_all()
                .build()
                .expect("tokio runtime failed"),
        );

        let (tx, _) = broadcast::channel::<GeyserEvent>(BROADCAST_CAPACITY);
        let server  = grpc_server::make_server(tx.clone());
        let addr    = cfg.grpc_bind_addr.parse().map_err(|e: std::net::AddrParseError| {
            GeyserPluginError::ConfigFileReadError { msg: e.to_string() }
        })?;

        runtime.spawn(async move {
            log::info!("gRPC server listening on {}", addr);
            Server::builder()
                .add_service(server)
                .serve(addr)
                .await
                .expect("gRPC server crashed");
        });

        self.tx      = Some(tx);
        self.runtime = Some(runtime);
        log::info!("GrpcGeyserPlugin loaded");
        Ok(())
    }

    fn on_unload(&mut self) { self.tx.take(); }

    fn update_account(
        &self,
        account: ReplicaAccountInfoVersions,
        slot: u64,
        is_startup: bool,
    ) -> PluginResult<()> {
        if is_startup { return Ok(()); }

        let info = match account {
            ReplicaAccountInfoVersions::V0_0_3(i) => i,
            _ => return Ok(()),
        };

        let pubkey = bs58::encode(info.pubkey).into_string();
        let owner  = bs58::encode(info.owner).into_string();

        // emit raw account update
        self.send(GeyserEvent {
            slot,
            payload: Some(Payload::Account(AccountUpdate {
                pubkey:        pubkey.clone(),
                owner:         owner.clone(),
                lamports:      info.lamports,
                data:          info.data.to_vec(),
                write_version: info.write_version,
                executable:    info.executable,
            })),
        });

        // hotspot detection
        let this = self.inner_mut();
        if let Some(result) = this.hotspot_tracker.record_write(&pubkey, &owner, slot) {
            self.send(GeyserEvent {
                slot,
                payload: Some(Payload::Hotspot(HotspotAlert {
                    pubkey:                result.pubkey,
                    owner:                 result.owner,
                    writes_last_10_slots:  result.writes_last_10_slots,
                    writes_last_100_slots: result.writes_last_100_slots,
                    level:                 result.level as i32,
                    slot,
                })),
            });
        }

        Ok(())
    }

    // Agave 3.x: renamed from update_transaction to notify_transaction
    fn notify_transaction(
        &self,
        transaction: ReplicaTransactionInfoVersions,
        slot: u64,
    ) -> PluginResult<()> {
        let info = match transaction {
            ReplicaTransactionInfoVersions::V0_0_2(i) => i,
            _ => return Ok(()),
        };

        if info.transaction_status_meta.status.is_err() {
            return Ok(());
        }

        let sig      = info.signature.to_string();
        let message  = info.transaction.message();
        let _ = sig; // retained for future use

        let fee     = info.transaction_status_meta.fee;
        let cu_used = info.transaction_status_meta
            .compute_units_consumed
            .unwrap_or(0);

        let this = self.inner_mut();
        this.slot_tracker.record_transaction(slot, fee, cu_used);

        Ok(())
    }

    // Agave 3.x: status is &SlotStatus not SlotStatus
    fn update_slot_status(
        &self,
        slot: u64,
        parent: Option<u64>,
        status: &SlotStatus,
    ) -> PluginResult<()> {
        let this = self.inner_mut();

        let status_u32: u32 = match status {
            SlotStatus::Processed => {
                this.slot_tracker.on_slot_start(slot, parent.unwrap_or(slot.saturating_sub(1)));
                0
            }
            SlotStatus::Confirmed           => 1,
            SlotStatus::Rooted              => 2,
            // Newer agave-geyser-plugin-interface variants — not tracked for slot health
            SlotStatus::FirstShredReceived  => return Ok(()),
            SlotStatus::Completed           => return Ok(()),
            SlotStatus::CreatedBank         => return Ok(()),
            SlotStatus::Dead(_reason)       => return Ok(()),
        };

        if let Some(result) = this.slot_tracker.on_slot_status(slot, status_u32) {
            self.send(GeyserEvent {
                slot,
                payload: Some(Payload::SlotHealth(SlotHealth {
                    slot,
                    confirmation_time_ms:  result.confirmation_time_ms,
                    is_fork:               result.is_fork,
                    parent_hash:           result.parent_hash,
                    transaction_count:     result.transaction_count,
                    total_fees_lamports:   result.total_fees_lamports,
                    block_fullness_pct:    result.block_fullness_pct,
                    compute_units_used:    result.compute_units_used,
                    compute_units_max:     result.compute_units_max,
                    status:                result.status as i32,
                })),
            });
        }

        if slot % 10 == 0 {
            this.hotspot_tracker.evict_old_slots(slot);
        }

        Ok(())
    }

    fn account_data_notifications_enabled(&self) -> bool { true }
    fn transaction_notifications_enabled(&self) -> bool  { true }
}

#[no_mangle]
pub fn _create_plugin() -> *mut dyn GeyserPlugin {
    Box::into_raw(Box::new(GrpcGeyserPlugin::default()))
}