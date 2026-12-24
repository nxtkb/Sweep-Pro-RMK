// NXTKB R43: the same endpoint runs over USB and the encrypted Rynk GATT session.
use crate::{
    RawMutex,
    channel::{BLE_PROFILE_CHANNEL, BleProfileAction},
    state,
};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use embassy_sync::signal::Signal;
use rmk_types::{
    ble::BleState,
    connection::{ConnectionType, UsbState},
    protocol::rynk::RynkError,
};
pub static COMMIT: Signal<RawMutex, ()> = Signal::new();
pub static SAVED: AtomicU8 = AtomicU8::new(2);
static AUTO: AtomicBool = AtomicBool::new(false);
pub fn auto_usb() -> bool {
    AUTO.load(Relaxed)
}
pub fn settings() -> u8 {
    super::host_limit() | ((auto_usb() as u8) << 7)
}
pub fn restore(v: u8) {
    AUTO.store(v & 128 != 0, Relaxed);
    super::set_host_limit(v & 127);
}
fn configured(s: UsbState) -> bool {
    matches!(s, UsbState::Configured | UsbState::Suspended)
}
pub fn report() -> [u8; 16] {
    let s = state::current_connection_status();
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(b"BLE2");
    b[4] = super::host_limit();
    b[5] = SAVED.load(Relaxed);
    b[6] = s.selected;
    b[7] = match s.decide_active() {
        Some(ConnectionType::Ble) => 1,
        Some(ConnectionType::Usb) => 2,
        _ => 0,
    };
    for (i, v) in s.ble.iter().enumerate().take(5) {
        if v.state == BleState::Connected {
            b[8] |= 1 << i;
            b[10 + i] = super::interval_units(i);
        }
        if v.bonded {
            b[9] |= 1 << i;
        }
    }
    b[15] = configured(s.usb) as u8 | ((auto_usb() as u8) << 1);
    b
}
pub(crate) fn route(req: [u8; 2]) -> Result<[u8; 16], RynkError> {
    match req {
        [0, 0] => {}
        [1, 0] if configured(state::current_connection_status().usb) => {
            state::set_preferred_connection(ConnectionType::Usb)
        }
        [1, 0] => return Err(RynkError::NotReady),
        [1, n @ 1..=5] if n as usize <= crate::NUM_BLE_PROFILES => {
            BLE_PROFILE_CHANNEL
                .try_send(BleProfileAction::Switch(n - 1))
                .map_err(|_| RynkError::Busy)?;
        }
        [2, 1..=3] | [3, 0..=1] => {
            SAVED.store(0, Relaxed);
            if req[0] == 2 {
                super::set_host_limit(req[1]);
            } else {
                AUTO.store(req[1] != 0, Relaxed);
            }
            COMMIT.signal(());
        }
        _ => return Err(RynkError::Invalid),
    }
    Ok(report())
}

// Volatile, per-link GAP names. Never retain a former peer's name after disconnect.
type Names = [[u8; 24]; 5];
static NAMES: embassy_sync::blocking_mutex::Mutex<RawMutex, core::cell::RefCell<Names>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::RefCell::new([[0; 24]; 5]));
pub(crate) fn name(id: u8, data: &[u8]) {
    let mut out = [0; 24];
    let bytes = &data[..data.len().min(out.len())];
    let n = core::str::from_utf8(bytes).map_or_else(|e| e.valid_up_to(), |s| s.len());
    out[..n].copy_from_slice(&bytes[..n]);
    super::host_os::hint(id, &out);
    NAMES.lock(|v| v.borrow_mut()[id as usize] = out);
    if out[0] != 0 {
        update_names(|rows| rows[id as usize][6..].copy_from_slice(&out));
    }
}
pub(crate) fn snapshot() -> ([u8; 16], Names) {
    (report(), NAMES.lock(|v| *v.borrow()))
}

// Only expose slot relationships, never addresses or key material.
static PEERS: [AtomicU8; 5] = [const { AtomicU8::new(0) }; 5];
static PENDING: AtomicU8 = AtomicU8::new(0);
static FAILED: AtomicU8 = AtomicU8::new(0);
static VERSION: AtomicU8 = AtomicU8::new(0);
#[path = "pairing_attempt.rs"]
mod pairing_attempt;
use pairing_attempt::Attempts;
static ATTEMPTS: embassy_sync::blocking_mutex::Mutex<RawMutex, core::cell::RefCell<Attempts>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::RefCell::new(Attempts::new()));
pub static PAIRING_CHANGED: Signal<RawMutex, ()> = Signal::new();

pub(crate) fn blocked_by(slot: u8) {
    let now = embassy_time::Instant::now().as_millis();
    if ATTEMPTS.lock(|v| v.borrow_mut().update(slot, now)) {
        PAIRING_CHANGED.signal(());
    }
}

pub fn pairing_notice() -> Option<(u8, u8, [u8; 24], u32)> {
    let (slot, sequence) = ATTEMPTS.lock(|v| {
        let a = v.borrow();
        (a.slot, a.sequence)
    });
    let bound = slot.checked_sub(1)?;
    let selected = state::current_connection_status().selected;
    let name = *links_page().1.get(bound as usize)?;
    Some((selected, bound, name, sequence))
}
pub(crate) fn refresh<const N: usize>(manager: &crate::ble_stack::profile::ProfileManager<N>) {
    update_names(|rows| {
        for (i,row) in rows.iter_mut().enumerate() {
            if manager.is_pairing(i as u8) { continue; }
            if let Some(bond) = manager.bond_info(i as u8) {
                let addr = bond.info.identity.addr.addr.raw();
                if row[..6] != addr[..] {
                    row.fill(0);
                    row[..6].copy_from_slice(addr);
                    let name = NAMES.lock(|v| v.borrow()[i]);
                    row[6..].copy_from_slice(&name);
                }
            } else {
                row.fill(0);
            }
        }
    });
    let mut groups = [0u8; 5];
    for i in 0..N.min(5) {
        if let Some(a) = manager.bond_info(i as u8) {
            for j in 0..i {
                if let Some(b) = manager.bond_info(j as u8)
                    && a.info.identity.match_identity(&b.info.identity)
                {
                    groups[i] |= 1 << j;
                    groups[j] |= 1 << i;
                }
            }
        }
    }
    let mut changed = false;
    for (slot, group) in PEERS.iter().zip(groups) {
        changed |= slot.swap(group, Relaxed) != group;
    }
    VERSION.fetch_add(1, Relaxed);
    if changed { super::CHANGED.signal(()); }
}
pub(crate) fn peers() -> [u8; 5] {
    core::array::from_fn(|i| PEERS[i].load(Relaxed))
}
pub(crate) fn deleting(i: u8) {
    if i < 5 {
        FAILED.fetch_and(!(1 << i), Relaxed);
        PENDING.fetch_or(1 << i, Relaxed);
    }
}
pub(crate) fn deleted(i: u8, ok: bool) {
    if i < 5 {
        if ok {
            super::host_os::clear(i);
            if report()[9] & (1 << i) == 0 {
                update_names(|rows| rows[i as usize].fill(0));
            }
        }
        if !ok {
            FAILED.fetch_or(1 << i, Relaxed);
        }
        PENDING.fetch_and(!(1 << i), Relaxed);
    }
}
pub(crate) fn managed() -> ([u8; 16], Names, [u8; 9]) {
    let (b, names) = snapshot();
    let mut meta = [0; 9];
    meta[..5].copy_from_slice(&peers());
    meta[5] = PENDING.load(Relaxed);
    meta[6] = FAILED.load(Relaxed);
    meta[7] = VERSION.load(Relaxed);
    meta[8] = ATTEMPTS.lock(|v| v.borrow().slot);
    (b, names, meta)
}

// Persist separately from bonds. The first six bytes identify the peer locally;
// only display names ever enter the LINKS report.
pub type NameRows = [[u8; 30]; 5];
static REMEMBERED: embassy_sync::blocking_mutex::Mutex<RawMutex, core::cell::RefCell<NameRows>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::RefCell::new([[0;30];5]));
pub static NAMES_CHANGED: Signal<RawMutex, ()> = Signal::new();
pub fn restore_names(rows: NameRows) {
    REMEMBERED.lock(|v| *v.borrow_mut() = rows);
}
pub fn remembered() -> NameRows {
    REMEMBERED.lock(|v| *v.borrow())
}
fn update_names(f: impl FnOnce(&mut NameRows)) {
    let mut rows = remembered();
    let before = rows;
    f(&mut rows);
    if before != rows {
        restore_names(rows);
        NAMES_CHANGED.signal(());
    }
}

pub fn links_page() -> ([u8;16], Names, [u8;8]) {
    let (b,mut names) = snapshot();
    let rows = remembered();
    for i in 0..5 {
        if b[9] & (1<<i) != 0 && names[i][0] == 0 {
            names[i].copy_from_slice(&rows[i][6..]);
        }
    }
    let mut notice = [0;8];
    ATTEMPTS.lock(|v| {
        let a = v.borrow();
        let age = embassy_time::Instant::now().as_millis().saturating_sub(a.started);
        if a.slot != 0 && age < 5000 {
            notice[0] = a.slot;
            notice[1..5].copy_from_slice(&a.sequence.to_le_bytes());
            notice[5..7].copy_from_slice(&(age as u16).to_le_bytes());
        }
    });
    (b,names,notice)
}
