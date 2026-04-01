use std::collections::HashMap;
use std::time::Instant;

pub struct SlotEntry {
    pub started_at: Instant,
    pub parent_hash: String,
    pub transaction_count: u32,
    pub total_fees: u64,
    pub compute_units_used: u64,
    pub is_fork: bool,
}

pub struct SlotHealthResult {
    #[allow(dead_code)]
    pub slot: u64,
    pub confirmation_time_ms: u64,
    pub is_fork: bool,
    pub parent_hash: String,
    pub transaction_count: u32,
    pub total_fees_lamports: u64,
    pub block_fullness_pct: f32,
    pub compute_units_used: u64,
    pub compute_units_max: u64,
    pub status: u32, // 0=processed, 1=confirmed, 2=rooted
}

const MAX_COMPUTE_UNITS: u64 = 48_000_000; // Solana's current block CU limit

#[derive(Default)]
pub struct SlotTracker {
    slots: HashMap<u64, SlotEntry>,
    last_rooted: u64,
}

impl SlotTracker {
    pub fn on_slot_start(&mut self, slot: u64, parent: u64) {
        let is_fork = slot != parent + 1;
        self.slots.insert(slot, SlotEntry {
            started_at: Instant::now(),
            parent_hash: String::new(),
            transaction_count: 0,
            total_fees: 0,
            compute_units_used: 0,
            is_fork,
        });
    }

    pub fn record_transaction(
        &mut self,
        slot: u64,
        fee: u64,
        compute_units: u64,
    ) {
        if let Some(entry) = self.slots.get_mut(&slot) {
            entry.transaction_count += 1;
            entry.total_fees += fee;
            entry.compute_units_used += compute_units;
        }
    }

    pub fn on_slot_status(
        &mut self,
        slot: u64,
        status: u32,
    ) -> Option<SlotHealthResult> {
        let entry = self.slots.get(&slot)?;

        let confirmation_time_ms = entry.started_at.elapsed().as_millis() as u64;
        let fullness = entry.compute_units_used as f32 / MAX_COMPUTE_UNITS as f32 * 100.0;

        // only emit on confirmed or rooted — not every processed
        if status == 0 { return None; }

        let result = SlotHealthResult {
            slot,
            confirmation_time_ms,
            is_fork: entry.is_fork,
            parent_hash: entry.parent_hash.clone(),
            transaction_count: entry.transaction_count,
            total_fees_lamports: entry.total_fees,
            block_fullness_pct: fullness,
            compute_units_used: entry.compute_units_used,
            compute_units_max: MAX_COMPUTE_UNITS,
            status,
        };

        // clean up rooted slots — they're finalized
        if status == 2 {
            self.slots.retain(|s, _| *s > slot.saturating_sub(50));
            self.last_rooted = slot;
        }

        Some(result)
    }
}