// Seven pairs of scanlines per tile. See tools/pack-battery.py.
pub fn unpack(index: usize) -> [u8; 112] {
    let (indices, blocks) = include_bytes!("u3b/battery.packed").split_at(200 * 14);
    let mut tile = [0; 112];
    for (n, pair) in tile.chunks_exact_mut(16).enumerate() {
        let offset = 14 * index + 2 * n;
        let block = u16::from_le_bytes([indices[offset], indices[offset+1]]) as usize;
        pair.copy_from_slice(&blocks[block * 16..block * 16 + 16]);
    }
    tile
}

#[test]
fn all_battery_levels_and_charging_states_match() {
    let original = include_bytes!("u3b/battery.bin");
    for index in 0..200 {
        assert_eq!(unpack(index), original[112 * index..112 * index + 112]);
    }
}
