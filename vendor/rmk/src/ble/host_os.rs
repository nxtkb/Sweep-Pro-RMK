// Slots 0..5 are USB, BT1..5. Legacy manual values (1..5) remain usable
// until detection supplies a newer hint (8 | OS). Zero means unknown.
use super::routes::{COMMIT, SAVED};
use crate::{RawMutex, state};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
use embassy_sync::signal::Signal;
use rmk_types::{connection::ConnectionType, protocol::rynk::RynkError};
static SLOTS: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicU8 = AtomicU8::new(255);
static USB_HINT: AtomicU8 = AtomicU8::new(0);
pub(crate) static CHANGE: Signal<RawMutex, ()> = Signal::new();
#[path = "host_rules.rs"]
mod rules;
pub fn packed() -> u32 {
    SLOTS.load(Relaxed)
}
pub fn restore(bits: u32) {
    SLOTS.store(bits, Relaxed);
    refresh()
}
pub fn valid(bits: u32) -> bool {
    rules::valid(bits)
}
fn slot(n: u8) -> u8 {
    ((packed() >> (4 * n)) & 15) as u8
}
pub(crate) fn target() -> u8 {
    let s = state::current_connection_status();
    match s.decide_active() {
        Some(ConnectionType::Usb) => 0,
        Some(ConnectionType::Ble) if s.selected < 5 => s.selected + 1,
        _ => 255,
    }
}
fn fallback() -> u8 {
    let old = crate::split::pad::get()[46];
    (old & 127) + 1
}
pub(crate) fn refresh() {
    let n = target();
    let os = if n < 6 { rules::effective(slot(n), fallback()) } else { 0 };
    let session = rules::session(n, os);
    if ACTIVE.swap(session, Relaxed) != session && n < 6 {
        CHANGE.signal(())
    }
}
pub(crate) fn os() -> u8 {
    let v = ACTIVE.load(Relaxed);
    if v == 255 { 1 } else { v & 7 }
}
pub const TOGGLE_BASE: u8 = 30;
pub(crate) use rules::toggled_base;
pub(crate) fn layer() -> u8 {
    rules::layer(os())
}
fn set(n: u8, v: u8) {
    let shift = n * 4;
    let prev = SLOTS.try_update(Relaxed, Relaxed, |old| {
        let next = (old & !(15 << shift)) | ((v as u32) << shift);
        (next != old).then_some(next)
    });
    if prev.is_ok() || SAVED.load(Relaxed) == 4 {
        SAVED.store(0, Relaxed);
        COMMIT.signal(());
        refresh()
    }
}
pub(super) fn clear(i: u8) {
    if i < 5 {
        set(i + 1, 0)
    }
}
pub(super) fn hint(i: u8, name: &[u8]) {
    if i < 5 {
        if let Some(v) = rules::detect(name) {
            set(i + 1, 8 | v)
        }
    }
}
pub(crate) fn command(req: [u8; 2]) -> Result<[u8; 10], RynkError> {
    match req {
        [255, 0] => {}
        [129, v @ 1..=3] => {
            if let Some(n) = rules::only_peer(super::routes::report()[8]) {
                set(n, 8 | v)
            }
        }
        [128, v @ 1..=3] => {
            USB_HINT.store(v, Relaxed);
            set(0, 8 | v)
        }
        [n @ 0..=5, v @ 0..=5] => {
            let hint = if n == 0 {
                USB_HINT.load(Relaxed)
            } else {
                rules::detect(&super::routes::snapshot().1[(n - 1) as usize]).unwrap_or(0)
            };
            set(n, if v == 0 && hint != 0 { 8 | hint } else { v });
        }
        _ => return Err(RynkError::Invalid),
    }
    let mut b = [0; 10];
    for n in 0..6 {
        b[n] = slot(n as u8)
    }
    b[6] = target();
    b[7] = os();
    b[8] = SAVED.load(Relaxed);
    b[9] = fallback();
    Ok(b)
}
