//! RMK 6c44ea3 serializes just three TouchGesture variants per logical pad.
//! Three banks reuse its checked touch map without consuming matrix positions.
use nxtkb_gestures::Action;
use rmk::event::{KeyboardEventSource, TouchPos};
use rmk::types::action::TouchGesture::{Tap, ThreeFingerTap, TwoFingerTap};

pub const BANKS: [[Action; 3]; 3] = [
    [Action::Left, Action::Right, Action::Lookup],
    [Action::Up, Action::Down, Action::SwipeLeft],
    [Action::SwipeRight, Action::ThreeHold, Action::Edge],
];
#[allow(dead_code)]
pub fn source(action: Action) -> KeyboardEventSource {
    for (id, bank) in BANKS.iter().enumerate() {
        if let Some(i) = bank.iter().position(|a| *a == action) {
            return KeyboardEventSource::Touch(TouchPos {
                id: id as u8,
                gesture: [Tap, TwoFingerTap, ThreeFingerTap][i],
            });
        }
    }
    unreachable!()
}
