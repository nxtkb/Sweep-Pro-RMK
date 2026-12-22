use embassy_time::Duration;
use rmk::config::BehaviorConfig;
use rmk::keyboard::combo::{Combo, ComboConfig};
use rmk::types::action::{Action, EncoderAction, KeyAction, TouchAction, TouchGesture};
use rmk::types::keycode::{HidKeyCode as H, KeyCode};
use rmk::types::modifier::ModifierCombination;
use rmk::types::morse::{MorseMode, MorseProfile};

pub const ROWS: usize = 4;
pub const COLS: usize = 5;
// Keep all deployed indices (especially the automatic mouse layer at 6).
const BUILTIN_LAYERS: usize = 7;
pub const LAYERS: usize = BUILTIN_LAYERS + 3;
pub const REPORT_ID: u8 = 31;
const REPORT: KeyAction = KeyAction::Single(Action::User(REPORT_ID));
const N: KeyAction = KeyAction::No;
const T: KeyAction = KeyAction::Transparent;

const fn key(code: H) -> KeyAction {
    KeyAction::Single(Action::Key(KeyCode::Hid(code)))
}

const fn dual(tap: H, hold: Action, profile: u8) -> KeyAction {
    KeyAction::TapHold(Action::Key(KeyCode::Hid(tap)), hold, profile)
}

const fn hrm(tap: H, hold: H) -> KeyAction {
    dual(tap, Action::Key(KeyCode::Hid(hold)), 0)
}

const fn layer_tab() -> KeyAction {
    dual(H::Tab, Action::LayerOn(3), 2)
}

const fn shifted(code: H) -> KeyAction {
    KeyAction::Single(Action::KeyWithModifier(
        code,
        ModifierCombination::new_from(false, false, false, true, false),
    ))
}

const fn user(id: u8) -> KeyAction {
    KeyAction::Single(Action::User(id))
}

#[cfg(target_os = "none")]
use rmk::ble::host_os::TOGGLE_BASE;
// The desktop keyboard simulation has no BLE transport.
#[cfg(not(target_os = "none"))]
const TOGGLE_BASE: u8 = 30;
const MUTE: KeyAction = key(H::AudioMute);
const D_MAC: KeyAction = hrm(H::D, H::LCtrl);
const F_MAC: KeyAction = hrm(H::F, H::LGui);
const D_WIN: KeyAction = hrm(H::D, H::LGui);
const F_WIN: KeyAction = hrm(H::F, H::LCtrl);

// The left matrix has two unused positions before the three thumb-row switches.
#[rustfmt::skip]
const LEFT_KEYS: [[[KeyAction; COLS]; ROWS]; BUILTIN_LAYERS] = [
    [
        [key(H::Q), key(H::W), key(H::E), key(H::R), key(H::T)],
        [key(H::A), hrm(H::S, H::LAlt), D_MAC, F_MAC, key(H::G)],
        [key(H::Z), key(H::X), key(H::C), key(H::V), key(H::B)],
        [N, N, MUTE, layer_tab(), key(H::LShift)],
    ],
    [
        [key(H::Q), key(H::W), key(H::E), key(H::R), key(H::T)],
        [key(H::A), hrm(H::S, H::LAlt), D_WIN, F_WIN, key(H::G)],
        [key(H::Z), key(H::X), key(H::C), key(H::V), key(H::B)],
        [N, N, MUTE, layer_tab(), key(H::LShift)],
    ],
    [
        [key(H::Kc1), key(H::Kc2), key(H::Kc3), key(H::Kc4), key(H::Kc5)],
        [key(H::Delete), key(H::CapsLock), key(H::PrintScreen), key(H::Insert), T],
        [T, T, T, T, T],
        [N, N, MUTE, T, key(H::Escape)],
    ],
    [
        [shifted(H::Kc1), shifted(H::Kc2), shifted(H::Kc3), shifted(H::Kc4), shifted(H::Kc5)],
        [shifted(H::Quote), key(H::LeftBracket), shifted(H::LeftBracket), shifted(H::Kc9), REPORT],
        [key(H::Quote), key(H::RightBracket), shifted(H::RightBracket), shifted(H::Kc0), T],
        [N, N, MUTE, T, T],
    ],
    [
        [key(H::F1), key(H::F2), key(H::F3), key(H::F4), user(0)],
        [key(H::F5), key(H::F6), key(H::F7), key(H::F8), user(1)],
        [key(H::F9), key(H::F10), key(H::F11), key(H::F12), user(rmk::types::constants::NUM_BLE_PROFILES as u8 + 2)],
        [N, N, MUTE, T, T],
    ],
    [
        [KeyAction::Single(Action::LayerToggle(5)), key(H::MouseBtn4), key(H::MouseBtn3), key(H::MouseBtn5), T],
        [T, T, T, T, T],
        [T, T, T, T, T],
        [N, N, MUTE, key(H::Space), key(H::LShift)],
    ],
    [
        [T; COLS],
        [key(H::MouseBtn4), key(H::MouseBtn3), key(H::MouseBtn2),
         dual(H::MouseBtn1, Action::Key(KeyCode::Hid(H::LGui)), 2), key(H::MouseBtn5)],
        [T; COLS],
        [T; COLS],
    ],
];

const J_MAC: KeyAction = hrm(H::J, H::RGui);
const K_MAC: KeyAction = hrm(H::K, H::RCtrl);
const J_WIN: KeyAction = hrm(H::J, H::RCtrl);
const K_WIN: KeyAction = hrm(H::K, H::RGui);
const NUM_TAB: KeyAction = dual(H::Tab, Action::LayerOn(2), 2);
const MOUSE: KeyAction = KeyAction::Single(Action::LayerToggle(5));
const TOGGLE_OUTPUT: KeyAction = user(rmk::types::constants::NUM_BLE_PROFILES as u8 + 3);

#[rustfmt::skip]
const RIGHT_KEYS: [[[KeyAction; COLS]; ROWS]; BUILTIN_LAYERS] = [
    [
        [key(H::Y), key(H::U), key(H::I), key(H::O), key(H::P)],
        [key(H::H), J_MAC, K_MAC, hrm(H::L, H::RAlt), key(H::Backspace)],
        [key(H::N), key(H::M), key(H::Comma), key(H::Dot), key(H::Enter)],
        [key(H::Space), NUM_TAB, N, N, N],
    ],
    [
        [key(H::Y), key(H::U), key(H::I), key(H::O), key(H::P)],
        [key(H::H), J_WIN, K_WIN, hrm(H::L, H::RAlt), key(H::Backspace)],
        [key(H::N), key(H::M), key(H::Comma), key(H::Dot), key(H::Enter)],
        [key(H::Space), NUM_TAB, N, N, N],
    ],
    [
        [key(H::Kc6), key(H::Kc7), key(H::Kc8), key(H::Kc9), key(H::Kc0)],
        [key(H::Left), key(H::Down), key(H::Up), key(H::Right), T],
        [key(H::Home), key(H::PageDown), key(H::PageUp), key(H::End), T],
        [T, T, N, N, N],
    ],
    [
        [shifted(H::Kc6), shifted(H::Kc7), shifted(H::Kc8), key(H::Grave), shifted(H::Grave)],
        [key(H::Slash), key(H::Minus), key(H::Equal), shifted(H::Semicolon), key(H::Semicolon)],
        [key(H::Backslash), shifted(H::Minus), shifted(H::Equal), shifted(H::Backslash), shifted(H::Slash)],
        [MOUSE, T, N, N, N],
    ],
    [
        // Both Tabs + I toggles the base layout for this input session.
        [user(2), TOGGLE_OUTPUT, user(TOGGLE_BASE), MUTE, key(H::MediaPrevTrack)],
        [user(3), key(H::BrightnessUp), N, key(H::AudioVolUp), key(H::MediaPlayPause)],
        [user(4), key(H::BrightnessDown), N, key(H::AudioVolDown), key(H::MediaNextTrack)],
        [T, T, N, N, N],
    ],
    [
        [key(H::MouseWheelLeft), key(H::MouseWheelDown), key(H::MouseWheelUp), key(H::MouseWheelRight), MOUSE],
        [key(H::MouseLeft), key(H::MouseDown), key(H::MouseUp), key(H::MouseRight), T],
        [T, key(H::MouseBtn4), key(H::MouseBtn3), key(H::MouseBtn5), T],
        [key(H::MouseBtn1), key(H::MouseBtn2), N, N, N],
    ],
    [[T; COLS]; ROWS],
];

const fn combined_keys() -> [[[KeyAction; COLS * 2]; ROWS]; LAYERS] {
    let mut keys = [[[T; COLS * 2]; ROWS]; LAYERS];
    let mut layer = 0;
    while layer < BUILTIN_LAYERS {
        let mut row = 0;
        while row < ROWS {
            let mut col = 0;
            while col < COLS {
                keys[layer][row][col] = LEFT_KEYS[layer][row][col];
                keys[layer][row][COLS + col] = RIGHT_KEYS[layer][row][col];
                col += 1;
            }
            row += 1;
        }
        layer += 1;
    }
    keys
}

pub const KEYS: [[[KeyAction; COLS * 2]; ROWS]; LAYERS] = combined_keys();
pub const ENCODERS: [[EncoderAction; 2]; LAYERS] = [[
    rmk::encoder!(key(H::AudioVolDown), key(H::AudioVolUp)),
    rmk::encoder!(key(H::BrightnessDown), key(H::BrightnessUp)),
]; LAYERS];
const fn gesture_key(a: nxtkb_gestures::Action) -> KeyAction {
    use nxtkb_gestures::Action as G;
    let code = match a {
        G::Left => return key(H::MouseBtn1),
        G::Right => return key(H::MouseBtn2),
        G::ThreeHold => return key(H::F18),
        G::Edge => return key(H::F19),
        G::Up => H::Up,
        G::Down => H::Down,
        G::SwipeLeft => H::Right,
        G::SwipeRight => H::Left,
        G::Lookup => H::D,
    };
    KeyAction::Single(Action::KeyWithModifier(
        code,
        ModifierCombination::new_from(false, matches!(a, G::Lookup), false, false, true),
    ))
}

const fn touch_bank(i: usize) -> TouchAction {
    let [a, b, c] = crate::gesture_map::BANKS[i];
    TouchAction::new()
        .with(TouchGesture::Tap, gesture_key(a))
        .with(TouchGesture::TwoFingerTap, gesture_key(b))
        .with(TouchGesture::ThreeFingerTap, gesture_key(c))
}
pub const TOUCH: [[TouchAction; 5]; LAYERS] = [[
    touch_bank(0),
    touch_bank(1),
    touch_bank(2),
    TouchAction::new(),
    TouchAction::new(),
]; LAYERS];

pub fn behavior() -> BehaviorConfig {
    let mut cfg = BehaviorConfig {
        tri_layer: Some([2, 3, 4]),
        ..Default::default()
    };
    assert!(
        cfg.auto_mouse_layer
            .push(rmk::config::AutoMouseLayerConfig::new(
                Some(0),
                6,
                Duration::from_millis(600),
                2,
            ))
            .is_ok()
    );
    cfg.morse.enable_flow_tap = true;
    cfg.morse.prior_idle_time = Duration::from_millis(125);
    for profile in [
        MorseProfile::new(None, Some(MorseMode::PermissiveHold), Some(200), Some(200))
            .with_quick_tap_timeout_ms(Some(150)),
        MorseProfile::new(None, Some(MorseMode::Normal), Some(200), Some(200))
            .with_quick_tap_timeout_ms(Some(150)),
        MorseProfile::new(
            None,
            Some(MorseMode::HoldOnOtherPress),
            Some(200),
            Some(200),
        )
        .with_enable_flow_tap(Some(false)),
    ] {
        assert!(cfg.morse.profiles.push(profile).is_ok());
    }
    cfg.combo.timeout = Duration::from_millis(25);
    cfg.combo.prior_idle_time = Some(Duration::from_millis(125));
    for (i, (layer, keys)) in [
        (0, [D_MAC, F_MAC]),
        (1, [D_WIN, F_WIN]),
        (5, [D_MAC, F_MAC]),
    ]
    .into_iter()
    .enumerate()
    {
        cfg.combo.combos[i] = Some(Combo::new(ComboConfig::new(
            keys,
            key(H::MouseBtn1),
            Some(layer),
        )));
    }
    cfg
}
