// Last completed physical refresh attempt. USB reads never wake the panel.
use core::sync::atomic::{AtomicU8, Ordering};

static LAST: AtomicU8 = AtomicU8::new(0);

pub fn record(pulse_ms: Option<u64>) {
    let code = match pulse_ms {
        Some(0) => 2, // BUSY did not rise
        Some(_) => 1, // rose and returned to idle
        None => 3,    // timed out waiting for idle
    };
    LAST.store(code, Ordering::Relaxed);
}

pub fn report() -> [u8; 5] {
    let mut packet = *b"EPD1\0";
    packet[4] = LAST.load(Ordering::Relaxed);
    packet
}

#[test]
fn reports_only_completed_attempts_and_recovers() {
    assert_eq!(report(), *b"EPD1\x00");
    record(Some(0));
    assert_eq!(report(), *b"EPD1\x02");
    record(Some(935));
    assert_eq!(report(), *b"EPD1\x01");
    assert_eq!(report(), *b"EPD1\x01");
    record(None);
    assert_eq!(report(), *b"EPD1\x03");
    record(Some(0));
    assert_eq!(report(), *b"EPD1\x02");
    record(Some(3201));
    assert_eq!(report(), *b"EPD1\x01");
}
