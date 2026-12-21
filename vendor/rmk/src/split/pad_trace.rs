// R29: volatile, leased diagnostic transport. Each frame fits the existing Pad MTU.
use crate::RawMutex;
use core::cell::RefCell;
use embassy_sync::{blocking_mutex::Mutex, channel::Channel, signal::Signal};
type Frame = [u8; 16];
pub(super) static COMMAND: Signal<RawMutex, u8> = Signal::new();
pub(super) static QUEUE: Channel<RawMutex, Frame, 16> = Channel::new();
static RX: Channel<RawMutex, Frame, 32> = Channel::new();
fn now() -> u64 {
    embassy_time::Instant::now().as_millis()
}
struct Host {
    id: u8,
    renewed: u64,
    ack: Option<u64>,
    live: bool,
    overflow: bool,
}
static HOST: Mutex<RawMutex, RefCell<Host>> = Mutex::new(RefCell::new(Host {
    id: 0,
    renewed: 0,
    ack: None,
    live: false,
    overflow: false,
}));
static SENSOR: Mutex<RawMutex, RefCell<(u8, u64)>> = Mutex::new(RefCell::new((0, 0)));
pub fn session() -> u8 {
    SENSOR.lock(|s| {
        let (id, until) = *s.borrow();
        if now() < until { id } else { 0 }
    })
}
pub(super) fn lease(id: u8) {
    let change = session() != id;
    SENSOR.lock(|s| *s.borrow_mut() = (id, now() + 1450));
    if change {
        QUEUE.clear();
        super::pad::CHANGED.signal(());
    }
}
pub fn send(frame: Frame) {
    let _ = QUEUE.try_send(frame);
}
pub(super) fn ack(id: u8) {
    HOST.lock(|s| {
        let mut h = s.borrow_mut();
        if h.live && h.id == id {
            h.ack = Some(now());
        }
    });
}
pub(super) fn receive(mut f: Frame) {
    if !HOST.lock(|s| {
        let h = s.borrow();
        h.live && h.id == f[0]
    }) {
        return;
    }
    let code = f[3];
    if (1..=17).contains(&code) {
        f[3] |= super::pad::test_block(code);
    }
    if RX.try_send(f).is_err() {
        HOST.lock(|s| s.borrow_mut().overflow = true);
    }
}
// 2 starts, 3 reads up to three samples and renews, 4 stops. No flash writes.
pub fn read(op: u16) -> (u32, [u8; 48]) {
    let at = now();
    let (id, ok, loss) = HOST.lock(|s| {
        let mut h = s.borrow_mut();
        if op == 2 {
            h.id = h.id.wrapping_add(1).max(1);
            h.live = true;
            h.ack = None;
            h.overflow = false;
        }
        if op == 4 {
            h.live = false;
            h.ack = None;
        }
        if op == 4 || h.live && (op == 2 || at.saturating_sub(h.renewed) >= 300) {
            COMMAND.signal(if h.live { h.id } else { 0 });
            h.renewed = at;
        }
        (
            h.id,
            h.ack.is_some_and(|a| at.saturating_sub(a) < 950),
            core::mem::take(&mut h.overflow),
        )
    });
    if op != 3 {
        RX.clear();
    }
    let mut data = [0; 48];
    let mut n = 0u32;
    for chunk in data.chunks_exact_mut(16) {
        let Ok(f) = RX.try_receive() else { break };
        chunk.copy_from_slice(&f);
        n += 1;
    }
    (
        n | ((id as u32) << 8) | ((ok as u32) << 16) | ((loss as u32) << 17),
        data,
    )
}
