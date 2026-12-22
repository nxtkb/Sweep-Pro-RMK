// NXTKB split extension. Only the first 16 bytes are needed by the sensor half.
use crate::RawMutex;
use core::cell::RefCell;
use embassy_sync::{blocking_mutex::Mutex, signal::Signal};
use rmk_types::{
    action::{Action, KeyAction},
    keycode::{HidKeyCode as H, KeyCode},
    modifier::ModifierCombination,
};
#[path="desktop.rs"]
mod desktop;
#[path="gesture_profiles.rs"]
pub mod gesture_profiles;
use gesture_profiles::Profiles;
pub type Config = [u8; 48];
// Byte 1, bits 3..4: legacy, hold only, tap only, both. Byte 0 keeps enable and lock.
pub const DRAG_METHOD: u8 = 0x18;
pub const HOLD_ONLY: u8 = 0x08;
pub const DEFAULT: Config = [
    245, HOLD_ONLY, 50, 50, 50, 50, 2, 0, 40, 250, 0, 12, 60, 0, 50, 1, 1, 0, 0, 2, 0, 0, 4, 0, 0, 5, 0, 0,
    6, 0, 0, 7, 0, 0, 8, 0, 0, 9, 0, 0, 10, 0, 0, 11, 0, 0, 0, 0,
];
pub fn valid(c: &Config) -> bool {
    let interval = u16::from_le_bytes([c[9], c[10]]);
    c[1] <= 31
        && c[2..5].iter().all(|n| (1..=100).contains(n))
        && c[5] <= 100
        && c[6] <= 5
        && c[7] <= 3
        && (5..=100).contains(&c[8])
        && (80..=500).contains(&interval)
        && (5..=30).contains(&c[11])
        && matches!(u16::from_le_bytes([c[12], c[13]]), 15 | 30 | 60 | 120 | 300)
        && c[14] <= 100
        && c[15] == 1
        && (c[46] & 0x7f) <= 2 && c[47] <= 240
        && gesture_profiles::valid(&c[16..46])

}
struct State {
    conf: Config,
    profiles: Profiles,
    held: [KeyAction; 14],
    suppress_until: u64,
    ack: Option<[u8; 16]>,
    remote: health::Remote,
}
static STATE: Mutex<RawMutex, RefCell<State>> = Mutex::new(RefCell::new(State {
    conf: DEFAULT,
    profiles: [[0; 30]; 3],
    held: [KeyAction::No; 14],
    suppress_until: 0,
    ack: None,
    remote: health::Remote { linked: false, report: None },
}));
pub static SEND: Signal<RawMutex, ()> = Signal::new();
pub fn get() -> Config {
    STATE.lock(|s| s.borrow().conf)
}
pub fn snapshot() -> (Config, Profiles) {
    STATE.lock(|s| {
        let s = s.borrow();
        (s.conf, s.profiles)
    })
}
fn active_os(c: &Config) -> u8 {
    #[cfg(feature="nxtkb-knobs")]
    { let _ = c; crate::ble::host_os::os() - 1 }
    #[cfg(not(feature="nxtkb-knobs"))]
    { c[46] & 127 }
}
pub fn active_config() -> Config {
    STATE.lock(|s| {
        let s = s.borrow();
        gesture_profiles::select(s.conf, &s.profiles, active_os(&s.conf))
    })
}
pub fn params() -> [u8; 16] {
    STATE.lock(|s| s.borrow().conf[..16].try_into().unwrap())
}
pub fn synced() -> bool {
    STATE.lock(|s| {
        let s = s.borrow();
        s.ack.is_some_and(|a| a == s.conf[..16])
    })
}
pub fn apply(c: Config, profiles: Profiles) {
    if !valid(&c) || !profiles.iter().all(|p| gesture_profiles::valid(p)) {
        return;
    }
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        if s.conf[..16] != c[..16] {
            s.ack = None;
        }
        s.conf = c;
        s.profiles = profiles;
    });
    #[cfg(feature="nxtkb-knobs")]
    crate::ble::host_os::refresh();
    DISPLAY.signal(());
    SEND.signal(());
}
pub static CHANGED: Signal<RawMutex, ()> = Signal::new();
pub(super) fn receive(p: [u8; 16]) -> bool {
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        let mut next = s.conf;
        next[..16].copy_from_slice(&p);
        if !valid(&next) {
            return false;
        }
        if s.conf != next {
            s.conf = next;
            CHANGED.signal(());
        }
        true
    })
}
pub(super) fn confirm(p: Option<[u8; 16]>) {
    STATE.lock(|s| s.borrow_mut().ack = p);
    DISPLAY.signal(());
}
pub(super) struct Link;
impl Drop for Link {
    fn drop(&mut self) {
        STATE.lock(|s| s.borrow_mut().remote = health::Remote::default());
        confirm(None)
    }
}
fn now() -> u64 {
    embassy_time::Instant::now().as_millis()
}
pub(crate) fn mouse(action: KeyAction) -> bool {
    matches!(action, KeyAction::Single(Action::Key(KeyCode::Hid(k))) |
        KeyAction::TapHold(Action::Key(KeyCode::Hid(k)), _, _) |
        KeyAction::Tap(Action::Key(KeyCode::Hid(k))) if k.is_mouse_key())
}
pub(crate) fn typed(action: KeyAction) {
    if mouse(action) { return; }
    use KeyAction::*;
    let modifier = matches!(
        action,
        Single(Action::Modifier(_)) | Single(Action::OneShotModifier(_))
    ) || matches!(action,Single(Action::Key(KeyCode::Hid(k))) if k.is_modifier());
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        if !(modifier && s.conf[0] & 16 != 0) {
            s.suppress_until = now() + s.conf[6] as u64 * 100;
        }
    });
}
pub(crate) fn allow_motion() -> bool {
    STATE.lock(|s| {
        let s = s.borrow();
        s.conf[0] & 1 != 0 && now() >= s.suppress_until
    })
}
pub(crate) fn touch(i: usize, pressed: bool) -> KeyAction {
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        if i >= s.held.len() {
            return KeyAction::No;
        }
        if !pressed {
            // RMK may resolve the same release twice after resolving a held key.
            return s.held[i];
        }
        let a = if s.conf[0] & 1 == 0 || now() < s.suppress_until {
            KeyAction::No
        } else {
            binding(&s, i)
        };
        s.held[i] = a;
        a
    })
}
fn binding(state: &State, i: usize) -> KeyAction {
    // Read the output OS once so routing and shortcut translation agree.
    let os = active_os(&state.conf);
    let c = gesture_profiles::select(state.conf, &state.profiles, os);
    use KeyAction::Single;
    let key = |h| Single(Action::Key(KeyCode::Hid(h)));
    let combo = |h, m: u8| {
        Single(Action::KeyWithModifier(
            h,
            ModifierCombination::new_from(false, m & 8 != 0, m & 2 != 0, m & 4 != 0, m & 1 != 0),
        ))
    };
    match i {
        10 => return key(H::MouseBtn1),
        11 => return combo(H::from(46), desktop::zoom_modifier(os)),
        12 => return combo(H::from(45), desktop::zoom_modifier(os)),
        13 => return combo(H::from(39), desktop::zoom_modifier(os)),
        _ => {}
    }
    // Firmware bank 2 ends with Edge. The fourth bank starts with Spread.
    let n = 16
        + 3 * match i {
            8 => 9,
            9 => 8,
            n => n,
        };
    if let Some((usage, mods)) = desktop::chord(os, c[n]) {
        return if mods == 0 { key(H::from(usage)) } else { combo(H::from(usage), mods) };
    }
    if os >= 3 && (4..=11).contains(&c[n]) { return KeyAction::No; }
    match c[n] {
        1 => key(H::MouseBtn1),
        2 => key(H::MouseBtn2),
        3 => key(H::MouseBtn3),
        4 => combo(H::D, 9),
        5 => combo(H::Up, 1),
        6 => combo(H::Down, 1),
        7 => combo(H::Right, 1),
        8 => combo(H::Left, 1),
        9 => key(H::F18),
        10 => key(H::F11),
        11 => key(H::F19),
        12 => key(H::MediaPlayPause),
        13 => key(H::AudioVolUp),
        14 => key(H::AudioVolDown),
        v @ 15..=17 => Single(Action::LayerToggleOnly(v - 15)),
        18 if c[n + 1] == 0 => key(H::from(c[n + 2])),
        18 => combo(H::from(c[n + 2]), c[n + 1]),
        _ => KeyAction::No,
    }
}

pub static TX_MOTION:core::sync::atomic::AtomicU32=core::sync::atomic::AtomicU32::new(0);

#[path = "health.rs"]
mod health;

use core::sync::atomic::{AtomicU8, Ordering};
static SENSOR: AtomicU8 = AtomicU8::new(0);
pub(super) static REPORT: Signal<RawMutex, ()> = Signal::new();
pub static DISPLAY: Signal<RawMutex, ()> = Signal::new();

pub fn report_sensor(status: u8) {
    SENSOR.store(status, Ordering::Relaxed);
    REPORT.signal(());
}
pub(super) fn sensor() -> u8 {
    SENSOR.load(Ordering::Relaxed)
}
pub(super) fn start_link() {
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        s.remote = health::Remote { linked: true, report: None };
        s.ack = None;
    });
    DISPLAY.signal(());
}
pub(super) fn receive_health(status: u8) {
    if !matches!(status, 0 | 1 | 3) { return; }
    let at = now();
    let changed = STATE.lock(|s| {
        let mut s = s.borrow_mut();
        let previous = s.remote.report.replace((status, at));
        previous.is_none_or(|(old, then)| old != status || at >= then + health::EXPIRE_MS)
    });
    if changed { DISPLAY.signal(()); }
}
pub fn display() -> (Config, u8, Option<u64>) {
    let at = now();
    STATE.lock(|s| {
        let s = s.borrow();
        let synced = s.ack.is_some_and(|a| a == s.conf[..16]);
        let (code, expiry) = s.remote.status(s.conf[0] & 1 != 0, synced, at);
        (gesture_profiles::select(s.conf, &s.profiles, active_os(&s.conf)), code, expiry)
    })
}

// Evaluate the same central policy without pressing a key or changing held bindings.
pub(super) fn test_block(code:u8)->u8 {
    let at=now();
    STATE.lock(|s| {
        let s=s.borrow();
        if s.conf[0]&1==0 {return 64}
        if at<s.suppress_until {return 128}
        if (5..=13).contains(&code) && binding(&s,(code-5) as usize)==KeyAction::No {return 64}
        0
    })
}
