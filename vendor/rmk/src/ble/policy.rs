// Slots refer to host profiles only. Never put the split link in this list.
pub fn victims(online: u8, selected: u8, limit: u8) -> u8 {
    let mut candidates = online & !(1 << selected);
    let mut drop = 0;
    while candidates.count_ones() >= u32::from(limit.max(1)) {
        let bit = 1 << candidates.trailing_zeros();
        candidates &= !bit;
        drop |= bit;
    }
    drop
}
pub fn params(active: bool, fast: bool) -> (u64, u64, u16) {
    if !active {
        (30000, 60000, 4)
    } else if fast {
        (7500, 7500, 30)
    } else {
        (15000, 15000, 30)
    }
}
#[test]
fn limits() {
    for mask in 0u8..32 {
        for selected in 0..5 {
            for limit in 1..=3 {
                let v = victims(mask, selected, limit);
                assert_eq!(v & !mask, 0);
                assert_eq!(v & (1 << selected), 0);
                assert_eq!(
                    v.count_ones(),
                    (mask | (1 << selected))
                        .count_ones()
                        .saturating_sub(limit.into())
                );
            }
        }
    }
}
#[test]
fn intervals() {
    for (a, f) in [(true, false), (true, true), (false, false)] {
        let (min, max, l) = params(a, f);
        assert!(min <= max && 2 * max * (l as u64 + 1) < 6000000);
        assert_eq!(max <= 15000, a);
    }
}

// Prefer the selected profile, then the lowest online slot for each other peer.
pub fn duplicate_links(online: u8, selected: u8, peers: [u8; 5]) -> u8 {
    let mut drop = 0;
    for i in core::iter::once(selected).chain(0..5) {
        if i < 5 && online & !drop & (1 << i) != 0 {
            drop |= online & peers[i as usize] & !(1 << i);
        }
    }
    drop
}
#[test]
fn duplicates() {
    let groups = [2, 1, 8, 4, 0];
    for mask in 0..32 {
        for selected in 0..5 {
            let removed = duplicate_links(mask, selected, groups);
            assert_eq!(removed & (1 << selected), 0);
            assert_eq!(removed & !mask, 0);
            for group in [3, 12, 16] {
                assert_eq!(
                    (mask & !removed & group).count_ones(),
                    u32::from(mask & group != 0)
                );
            }
            assert_eq!(duplicate_links(mask, selected, [0; 5]), 0);
        }
    }
    assert_eq!(duplicate_links(31, 2, [30, 29, 27, 23, 15]), 27);
}
