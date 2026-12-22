// Milliseconds since MASTER_ACTIVATION. A missing/short BUSY pulse is
// ambiguous, so keep R44's full wait in that case.
pub fn refresh_deadline(partial: bool, elapsed: u64, pulse: u64) -> u64 {
    let (minimum_pulse, fallback) = if partial { (100, 1050) } else { (500, 4200) };
    if pulse < minimum_pulse {
        fallback.max(elapsed)
    } else {
        elapsed + 25
    }
}

#[test]
fn valid_pulse_keeps_a_guard_even_if_the_panel_is_slow() {
    assert_eq!(refresh_deadline(true, 335, 330), 360);
    assert_eq!(refresh_deadline(false, 3205, 3200), 3230);
    assert_eq!(refresh_deadline(true, 1290, 1240), 1315);
}

#[test]
fn absent_or_suspicious_pulse_retains_original_floor() {
    assert_eq!(refresh_deadline(true, 500, 0), 1050);
    assert_eq!(refresh_deadline(false, 500, 0), 4200);
    assert_eq!(refresh_deadline(true, 141, 99), 1050);
    assert_eq!(refresh_deadline(false, 700, 499), 4200);
}

// Keep a small, read-only history of the last completed refreshes. No key,
// layer or screen content is collected. Times are monotonic milliseconds.
pub const SLOTS: usize = 12;
pub const PACKET: usize = 32;
pub struct History {
    seq: u32,
    samples: [[u8; PACKET]; SLOTS],
}
impl History {
    pub const fn new() -> Self {
        Self {
            seq: 0,
            samples: [[0; PACKET]; SLOTS],
        }
    }
    pub fn record(&mut self, partial: bool, ok: bool, times: [u32; 5]) {
        let slot = &mut self.samples[self.seq as usize % SLOTS];
        self.seq = self.seq.wrapping_add(1);
        slot[..4].copy_from_slice(b"R47D");
        slot[4..8].copy_from_slice(&self.seq.to_le_bytes());
        slot[8] = u8::from(partial);
        slot[9] = u8::from(ok);
        for (field, value) in slot[12..].chunks_exact_mut(4).zip(times) {
            field.copy_from_slice(&value.to_le_bytes());
        }
    }
    pub fn read(&self, slot: usize) -> [u8; PACKET] {
        self.samples[slot]
    }
}

#[test]
fn usb_timing_history_wraps_and_preserves_completed_records() {
    let mut history = History::new();
    assert_eq!(history.read(0), [0; PACKET]);
    for i in 1..=13 {
        history.record(i > 1, true, [i, 1, 25, 320, 370]);
    }
    let bytes = history.read(0);
    assert_eq!(&bytes[..4], b"R47D");
    assert_eq!(bytes[4], 13);
    assert_eq!(bytes[8..10], [1, 1]);
    assert_eq!(bytes[12], 13);
    assert_eq!(&bytes[28..], &370_u32.to_le_bytes());
    assert_eq!(history.read(1)[4], 2);
}
