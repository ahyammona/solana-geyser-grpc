use std::collections::{HashMap, VecDeque};

const WARM_THRESHOLD: u32     = 10;
const HOT_THRESHOLD: u32      = 50;
const CRITICAL_THRESHOLD: u32 = 100;
const WINDOW_SIZE: usize      = 10; // slots

#[derive(Default)]
pub struct HotspotTracker {
    // pubkey -> ring buffer of (slot, write_count)
    write_history: HashMap<String, VecDeque<(u64, u32)>>,
    // pubkey -> owner (for the alert)
    owners: HashMap<String, String>,
}

pub struct HotspotResult {
    pub pubkey: String,
    pub owner: String,
    pub writes_last_10_slots: u32,
    pub writes_last_100_slots: u32,
    pub level: u32, // 0=WARM, 1=HOT, 2=CRITICAL
    #[allow(dead_code)]
    pub slot: u64,
}

impl HotspotTracker {
    pub fn record_write(
        &mut self,
        pubkey: &str,
        owner: &str,
        slot: u64,
    ) -> Option<HotspotResult> {
        self.owners.insert(pubkey.to_string(), owner.to_string());

        let history = self.write_history
            .entry(pubkey.to_string())
            .or_default();

        // increment count for this slot or push new entry
        if let Some(last) = history.back_mut() {
            if last.0 == slot {
                last.1 += 1;
            } else {
                history.push_back((slot, 1));
            }
        } else {
            history.push_back((slot, 1));
        }

        // keep only last 100 slots
        while history.len() > 100 {
            history.pop_front();
        }

        // count writes in last 10 and 100 slots
        let writes_10: u32 = history
            .iter()
            .rev()
            .take(WINDOW_SIZE)
            .map(|(_, c)| c)
            .sum();

        let writes_100: u32 = history.iter().map(|(_, c)| c).sum();

        // only alert if we cross a threshold
        let level = if writes_10 >= CRITICAL_THRESHOLD {
            2
        } else if writes_10 >= HOT_THRESHOLD {
            1
        } else if writes_10 >= WARM_THRESHOLD {
            0
        } else {
            return None;
        };

        Some(HotspotResult {
            pubkey: pubkey.to_string(),
            owner: owner.to_string(),
            writes_last_10_slots: writes_10,
            writes_last_100_slots: writes_100,
            level,
            slot,
        })
    }

    pub fn evict_old_slots(&mut self, current_slot: u64) {
        let cutoff = current_slot.saturating_sub(100);
        for history in self.write_history.values_mut() {
            history.retain(|(slot, _)| *slot >= cutoff);
        }
        // remove accounts with no recent history
        self.write_history.retain(|_, h| !h.is_empty());
    }
}