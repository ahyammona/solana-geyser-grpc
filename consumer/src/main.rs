pub mod proto {
    tonic::include_proto!("geyser");
}

use proto::{
    geyser_stream_client::GeyserStreamClient,
    geyser_event::Payload,
    SubscribeRequest,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = GeyserStreamClient::connect("http://127.0.0.1:10000").await?;

    let request = SubscribeRequest {
        program_filter:   vec![],
        want_hotspot:     true,
        want_slot_health: true,
        want_accounts:    false,
    };

    let mut stream = client.subscribe(request).await?.into_inner();

    println!("Connected. Streaming Hotspot + Slot Health...\n");

    while let Some(event) = stream.message().await? {
        match event.payload {
            Some(Payload::Hotspot(h)) => {
                let level = match h.level {
                    0 => "🟡 WARM",
                    1 => "🟠 HOT",
                    _ => "🔴 CRITICAL",
                };
                println!(
                    "{} [slot {}] {} (owner: {:.8}…) writes_10={} writes_100={}",
                    level, event.slot,
                    &h.pubkey[..8.min(h.pubkey.len())],
                    h.owner,
                    h.writes_last_10_slots,
                    h.writes_last_100_slots,
                );
            }
            Some(Payload::SlotHealth(s)) => {
                println!(
                    "⛓  SLOT {} | {}ms | txns={} | fees={:.4}◎ | fullness={:.1}% | fork={}",
                    s.slot,
                    s.confirmation_time_ms,
                    s.transaction_count,
                    s.total_fees_lamports as f64 / 1_000_000_000.0,
                    s.block_fullness_pct,
                    s.is_fork,
                );
            }
            _ => {}
        }
    }

    Ok(())
}