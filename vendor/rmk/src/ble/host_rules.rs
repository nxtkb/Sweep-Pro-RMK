pub fn valid(bits: u32) -> bool {
    bits >> 24 == 0 && (0..6).all(|i| matches!((bits>>(4*i))&15,0..=5|9..=13))
}
pub fn effective(n: u8, default: u8) -> u8 {
    if n == 0 { default } else { n & 7 }
}
pub fn layer(os: u8) -> u8 {
    u8::from(matches!(os, 2 | 3 | 5))
}
// Re-apply the default only on a new input session or a changed OS.
// Repeated detection must leave the user's keyboard shortcut in effect.
pub fn session(slot: u8, os: u8) -> u8 {
    if slot < 6 { slot * 8 + os } else { u8::MAX }
}
pub fn toggled_base(default: u8, win_overlay: bool) -> u8 {
    u8::from(default != 1 && !win_overlay)
}
// An app connected over BLE can only identify its own peer unambiguously
// when there is a single live BLE connection. Never guess from the output.
pub fn only_peer(mask: u8) -> Option<u8> {
    (mask < 32 && mask.is_power_of_two()).then(|| mask.trailing_zeros() as u8 + 1)
}
#[test]
fn unique_peer() {
    for n in 0..5 { assert_eq!(only_peer(1<<n), Some(n+1)); }
    for mask in [0, 3, 5, 12, 31, 32] { assert_eq!(only_peer(mask), None); }
}
pub fn detect(name: &[u8]) -> Option<u8> {
    for word in name.split(|c| !c.is_ascii_alphanumeric()) {
        for (token, v) in [
            (b"MacBook" as &[u8], 1),
            (b"MacBookPro", 1),
            (b"MacBookAir", 1),
            (b"iMac", 1),
            (b"MacMini", 1),
            (b"macOS", 1),
            (b"Mac", 1),
            (b"Windows", 2),
            (b"Linux", 3),
            (b"Ubuntu", 3),
            (b"iPad", 4),
            (b"iPhone", 4),
            (b"Android", 5),
        ] {
            if word.eq_ignore_ascii_case(token) {
                return Some(v);
            }
        }
    }
    None
}
#[test]
fn input_session_and_shortcut() {
    let windows = session(1, 2);
    assert_eq!(session(1, 2), windows);
    assert_ne!(session(1, 1), windows);
    assert_ne!(session(2, 2), windows);
    assert_ne!(session(255, 2), windows);
    assert_eq!(toggled_base(layer(2), false), 0);
    assert_eq!(toggled_base(layer(1), false), 1);
    assert_eq!(toggled_base(0, true), 0);
    assert_eq!(detect(b"Windows-PC").map(layer), Some(1));
    assert_eq!(detect(b"Mac mini").map(layer), Some(0));
    assert_eq!(detect(b"Ubuntu").map(layer), Some(1));
}
#[test]
fn slots() {
    for n in 0..6 {
        for v in 0..16 {
            assert_eq!(valid(v << (n * 4)), matches!(v,0..=5|9..=13))
        }
    }
    for os in 1..=5 {
        assert_eq!(effective(os | 8, 1), os);
        assert_eq!(layer(os), [0, 1, 1, 0, 1][os as usize - 1]);
    }
    assert_eq!(effective(0, 3), 3);
    assert_eq!(detect(b"Sky's Mac mini"), Some(1));
    assert_eq!(detect(b"Sam-iPad"), Some(4));
    assert_eq!(detect(b"office-PC"), None);
    assert_eq!(detect(b"Machine"), None);
}
