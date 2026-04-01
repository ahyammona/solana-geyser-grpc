# solana-geyser-grpc

A high-performance [Agave](https://github.com/anza-xyz/agave) Geyser plugin that streams real-time Solana validator data over gRPC — slot health metrics, account write hotspot detection, and raw account/transaction events.

Built as a lean alternative to managed geyser services for developers who want direct validator-level data without the subscription cost.

---

## What It Does

The plugin loads as a `.so` shared library into the Agave validator. On every slot, account write, and transaction, it runs analytics at the plugin layer and broadcasts protobuf events to any connected gRPC consumer.

```
Agave Validator
└── GrpcGeyserPlugin (.so)
    ├── SlotTracker      → confirmation latency, fees, compute usage, fork detection
    ├── HotspotTracker   → accounts with abnormal write frequency
    └── gRPC Server      → broadcast stream to N consumers
            │
            ▼
    Your Consumer (dashboard, bot, indexer...)
```

---

## Event Types

### `SlotHealth`
Emitted when a slot reaches `Confirmed` or `Rooted` status.

| Field | Description |
|---|---|
| `slot` | Slot number |
| `confirmation_time_ms` | Time from `Processed` → `Confirmed` in ms |
| `transaction_count` | Transactions in this slot |
| `total_fees_lamports` | Total fees collected |
| `block_fullness_pct` | Compute units used / max (%) |
| `is_fork` | Whether this slot was on a fork |
| `parent_hash` | Parent slot hash |

### `HotspotAlert`
Fired when an account exceeds write frequency thresholds within a rolling slot window.

| Level | Threshold |
|---|---|
| `WARM` | 10+ writes / 10 slots |
| `HOT` | 50+ writes / 10 slots |
| `CRITICAL` | 100+ writes / 10 slots |

### `AccountUpdate`
Raw account data on every write — filterable by owner program ID.

---

## Project Structure

```
solana-geyser-grpc/
├── plugin/          # The .so geyser plugin (loads into validator)
│   └── src/
│       ├── lib.rs             # GeyserPlugin trait impl
│       ├── slot_tracker.rs    # Slot health analytics
│       ├── hotspot_tracker.rs # Write frequency detection
│       ├── grpc_server.rs     # Tonic gRPC broadcast server
│       └── config.rs          # JSON config loader
├── consumer/        # Example gRPC subscriber CLI
├── proto/
│   └── geyser.proto           # Protobuf schema
└── config/
    └── plugin_config.json     # Plugin configuration
```

---

## Requirements

- Rust 1.75+
- Agave validator (tested against `agave-geyser-plugin-interface` v2.3.x)
- Protobuf compiler (`protoc`)

---

## Build

```bash
# Clone the repo
git clone https://github.com/ahyammona/solana-geyser-grpc.git
cd solana-geyser-grpc

# Build the plugin .so and consumer binary
cargo build --release
```

Output:
- Plugin: `target/release/libsolana_geyser_grpc.so`
- Consumer: `target/release/consumer`

---

## Configuration

Edit `config/plugin_config.json`:

```json
{
  "libpath": "/path/to/target/release/libsolana_geyser_grpc.so",
  "grpc_bind_addr": "127.0.0.1:10000"
}
```

| Field | Description |
|---|---|
| `libpath` | Absolute path to the compiled `.so` |
| `grpc_bind_addr` | Address for the gRPC server to bind on |

---

## Running

### 1. Start the validator with the plugin

```bash
solana-test-validator \
  --geyser-plugin-config config/plugin_config.json
```

For a real validator, add to your `validator.sh` startup args:
```bash
--geyser-plugin-config /path/to/plugin_config.json
```

### 2. Run the consumer

```bash
cargo run --release --bin consumer
```

Example output:
```
Connected. Streaming Hotspot + Slot Health...

⛓  SLOT 105 | 22ms | txns=0 | fees=0.0000◎ | fullness=0.0% | fork=false
🟡 WARM [slot 106] SysvarRe (owner: Sysvar11…) writes_10=10 writes_100=100
⛓  SLOT 106 | 23ms | txns=0 | fees=0.0000◎ | fullness=0.0% | fork=false
```

---

## Subscribing via gRPC

The plugin exposes a standard gRPC endpoint. Use the proto definition at `proto/geyser.proto` to generate a client in any language.

```proto
service GeyserStream {
  rpc Subscribe(SubscribeRequest) returns (stream GeyserEvent);
}
```

**Subscribe request flags:**

| Flag | Description |
|---|---|
| `want_slot_health` | Receive slot confirmation events |
| `want_hotspot` | Receive account hotspot alerts |
| `want_accounts` | Receive raw account updates |
| `program_filter` | Filter account updates by owner program ID |

---

## Filtering Account Updates

To subscribe only to accounts owned by a specific program (e.g. Raydium):

```rust
SubscribeRequest {
    program_filter:   vec!["675kPX9MHTjS2zt1qfr1NYHuzeLXfQM9H24wFSUt1Mp8".to_string()],
    want_accounts:    true,
    want_hotspot:     false,
    want_slot_health: false,
}
```

---

## Compatibility

| Component | Version |
|---|---|
| `agave-geyser-plugin-interface` | 2.1 – 2.3.x |
| Tonic | 0.11 |
| Tokio | 1.x |

> **Note:** The plugin handles all `SlotStatus` variants introduced in Agave 2.3 (`FirstShredReceived`, `Completed`, `CreatedBank`, `Dead`).

---

## License

MIT
