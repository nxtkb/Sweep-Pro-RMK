pub fn valid(bits: u32) -> bool {
    bits >> 24 == 0 && (0..6).all(|i| matches!((bits>>(4*i))&15,0..=5|9..=13))
}
pub fn effective(n: u8, default: u8) -> u8 {
    if n == 0 { default } else { n & 7 }
}
pub fn layer(os: u8) -> u8 {
    u8::from(matches!(os, 2 | 3 | 5))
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
