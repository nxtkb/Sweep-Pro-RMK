// Active host profile selects the host shortcuts. Modifier bits: Ctrl, Alt, Shift, GUI.
// The sensor only receives bytes 0..16. Resolution happens on the central.
pub(super) fn chord(os: u8, action: u8) -> Option<(u8, u8)> {
    Some(match (os, action) {
        (1, 4) => (22, 8),  // Win+S
        (2, 4) => (44, 8),  // Super+Space (switch input source)
        (1, 5) => (43, 8),  // Win+Tab
        (2, 5) => (227, 0), // Super alone
        (1, 6) => (43, 2),  // Alt+Tab
        (2, 6) => (43, 8),  // Super+Tab
        (1, 7) => (80, 9),
        (1, 8) => (79, 9),
        (2, 7) => (75, 8),
        (2, 8) => (78, 8),
        (1, 9) => (41, 1), // Start
        (2, 9) => (4, 8),  // Super+A
        (1, 10) => (7, 8),
        (2, 10) => (7, 9),
        (1, 11) => (17, 8),
        (2, 11) => (25, 8),
        (3, 4) => (44, 8), // Spotlight
        (3, 5 | 6 | 8) => (43, 8),
        (3, 7) => (43, 12),
        (3, 9 | 10) => (11, 8), // Home
        (4, 5 | 6 | 8) => (43, 2),
        (4, 7) => (43, 6),
        (4, 9 | 10) => (40, 8), // Home
        (4, 11) => (17, 8),
        _ => return None,
    })
}
pub(super) fn zoom_modifier(os: u8) -> u8 {
    if matches!(os, 0 | 3) { 8 } else { 1 }
}

#[test]
fn platform_chords() {
    assert_eq!(zoom_modifier(0), 8);
    for os in [1, 2] {
        assert_eq!(zoom_modifier(os), 1);
        assert_eq!(chord(os, 7), Some(if os == 1 { (80, 9) } else { (75, 8) }));
        assert_eq!(chord(os, 8), Some(if os == 1 { (79, 9) } else { (78, 8) }));
        for action in 0..=18 {
            assert_eq!(chord(os, action).is_some(), (4..=11).contains(&action));
            assert_eq!(chord(0, action), None);
        }
    }
}
#[test]
fn mobile() {
    assert_eq!(zoom_modifier(3), 8);
    assert_eq!(zoom_modifier(4), 1);
    assert_eq!(chord(3, 9), Some((11, 8)));
    assert_eq!(chord(4, 6), Some((43, 2)));
    assert_eq!(chord(4, 4), None);
    assert_eq!(chord(3, 11), None);
}
