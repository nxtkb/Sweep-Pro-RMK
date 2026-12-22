// One TPD1 binding table per desktop OS. The original table stays available
// for mobile hosts, older clients and migration from pre-R53 flash records.
pub type Profiles = [[u8; 30]; 3];
pub fn migrate(c: &[u8; 48]) -> Profiles {
    [c[16..46].try_into().unwrap(); 3]
}
pub fn valid(table: &[u8]) -> bool {
    table.len() == 30
        && table.chunks_exact(3).all(|b| match b[0] {
            0..=17 => b[1..] == [0, 0],
            18 => b[1] < 16 && matches!(b[2],4..=44|58..=69|76|79..=82),
            _ => false,
        })
}
pub fn select(mut c: [u8; 48], profiles: &Profiles, os: u8) -> [u8; 48] {
    if let Some(table) = profiles.get(os as usize) {
        c[16..46].copy_from_slice(table);
    }
    c
}

#[test]
fn independent_desktops_and_unchanged_mobile() {
    let mut old = [0; 48];
    old[37..40].copy_from_slice(&[18, 8, 6]);
    let mut p = migrate(&old);
    for os in 0..5 {
        assert_eq!(select(old, &p, os), old);
    }
    p[1][37 - 16..40 - 16].copy_from_slice(&[10, 0, 0]);
    p[2][37 - 16..40 - 16].copy_from_slice(&[18, 3, 7]);
    for os in [2, 1, 0, 3, 4, 1] {
        let c = select(old, &p, os);
        assert_eq!(&c[..16], &old[..16]);
        assert_eq!(
            &c[37..40],
            match os {
                1 => &[10, 0, 0],
                2 => &[18, 3, 7],
                _ => &[18, 8, 6],
            }
        );
    }
    assert!(p.iter().all(|b| valid(b)));
    p[2][21] = 19;
    assert!(!valid(&p[2]));
}
