#![allow(dead_code)]
#[path = "../src/ink_book.rs"]
mod ink_book;
use ink_book::crc;
#[path = "../vendor/rmk/src/split/desktop.rs"]
mod desktop;
#[path = "../vendor/rmk/src/split/gesture_profiles.rs"]
mod gesture_profiles;
#[path = "../src/profile_record.rs"]
mod profile_record;
#[path = "../vendor/rmk/src/ble/host_rules.rs"]
mod rules;

#[test]
fn route_changes_select_saved_gestures() {
    let mut old = [0; 48];
    old[37] = 9;
    let mut profiles = gesture_profiles::migrate(&old);
    profiles[1][21] = 10;
    profiles[2][21] = 5;
    let mut flash = [0xff; profile_record::RECORD];
    profile_record::seal(&mut flash, profiles);
    let restored = profile_record::load(&flash, &old).unwrap();
    for (name, expected, output) in [
        ("Mac Mini", 9, None),
        ("Windows-PC", 10, Some((7, 8))),
        ("Ubuntu", 5, Some((227, 0))),
        ("Sam-iPad", 9, Some((11, 8))),
        ("Android", 9, Some((40, 8))),
        ("MacBook", 9, None),
    ] {
        let os = rules::effective(8 | rules::detect(name.as_bytes()).unwrap(), 1) - 1;
        let action = gesture_profiles::select(old, &restored, os)[37];
        assert_eq!(action, expected);
        assert_eq!(desktop::chord(os, action), output);
    }
}
