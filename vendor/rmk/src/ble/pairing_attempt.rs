// The host may retry a single connection several times per second.
// Count a fresh attempt after a quiet interval, without expiring desktop status.
pub struct Attempts {
    pub slot: u8,
    pub sequence: u32,
    last_ms: u64,
    pub started: u64,
}

impl Attempts {
    pub const fn new() -> Self {
        Self {
            slot: 0,
            sequence: 0,
            last_ms: 0,
            started: 0,
        }
    }

    pub fn update(&mut self, slot: u8, now: u64) -> bool {
        let changed = self.slot != slot;
        let fresh = changed || now.saturating_sub(self.last_ms) >= 1500;
        self.last_ms = now;
        self.slot = slot;
        if slot == 0 {
            return changed;
        }
        if fresh {
            self.started = now;
            self.sequence = self.sequence.wrapping_add(1);
        }
        fresh
    }
}

#[test]
fn retries_and_new_attempts() {
    let mut a = Attempts::new();
    assert!(!a.update(0, 0));
    assert!(a.update(2, 10));
    for i in 1..=20 {
        assert!(!a.update(2, 10 + 400 * i));
    }
    assert_eq!(a.sequence, 1);
    assert!(a.update(2, 9510));
    assert_eq!(a.sequence, 2);
    assert!(a.update(1, 9600));
    assert!(a.update(0, 9700));
    assert_eq!(a.slot, 0);
    assert!(a.update(1, 9800));
    assert_eq!(a.sequence, 4);
}
