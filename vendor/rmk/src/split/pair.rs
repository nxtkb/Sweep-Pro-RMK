// Fixed mate for a single NXTKB split, independent of host Bluetooth bonds.
// The device ID prevents accidental cross-pairing, not deliberate impersonation.
pub type Id = [u8; 8];
pub const SLOT: u8 = 0x50;
pub fn valid(id: Id) -> bool {
    id != [0; 8] && id != [255; 8]
}
pub fn identity(product: u8, pcb: u8, side: u8, id: Id) -> [u8; 12] {
    let mut p = [1, product, pcb, side, 0, 0, 0, 0, 0, 0, 0, 0];
    p[4..].copy_from_slice(&id);
    p
}
pub fn mate(data: &[u8], own: [u8; 12]) -> Option<Id> {
    let id: Id = data.get(4..)?.try_into().ok()?;
    (valid(id) && own[4..] != id && data == identity(own[1], own[2], own[3] ^ 1, id)).then_some(id)
}
pub fn address(peer: Id, product: u8, side: u8) -> [u8; 6] {
    let mut addr: [u8; 6] = peer[..6].try_into().unwrap();
    addr[5] |= 0xc0;
    if product == 2 {
        addr[4] ^= if side == 0 { 0x6c } else { 0x72 }
    }
    addr
}
// Only the opcode and the mate ID may differ from the fresh USB challenge.
pub fn request(challenge: &[u8; 32], data: &[u8], own: [u8; 12]) -> Option<[u8; 12]> {
    let mut expected = *challenge;
    expected[5] = 0x50;
    expected[18..26].copy_from_slice(data.get(18..26)?);
    if data != expected || data[6..18] != own {
        return None;
    }
    let peer = identity(own[1], own[2], own[3] ^ 1, data[18..26].try_into().ok()?);
    mate(&peer, own)?;
    Some(peer)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_stale_foreign_or_bootloader_writes() {
        let own = identity(1, 1, 0, [3; 8]);
        let mut c = [0; 32];
        c[..6].copy_from_slice(b"\x02NXP1\0");
        c[6..18].copy_from_slice(&own);
        let mut d = c;
        d[5] = 0x50;
        d[18..26].fill(4);
        assert_eq!(request(&c, &d, own), Some(identity(1, 1, 1, [4; 8])));
        for i in (0..18).chain(26..32) {
            let mut bad = d;
            bad[i] ^= 1;
            assert!(request(&c, &bad, own).is_none());
        }
        for l in 0..32 {
            assert!(request(&c, &d[..l], own).is_none());
        }
        for id in [0, 3, 255] {
            d[18..26].fill(id);
            assert!(request(&c, &d, own).is_none())
        }
    }
    #[test]
    fn full_id_even_with_matching_ble_address() {
        let a = [7; 8];
        let mut b = a;
        b[7] ^= 1;
        assert_eq!(address(a, 1, 1), address(b, 1, 1));
        assert_ne!(identity(1, 1, 1, a), identity(1, 1, 1, b));
    }
    #[test]
    fn accept_only_matching_product_revision_and_role() {
        for (model, pcb) in [(1, 1), (2, 1), (2, 2)] {
            for side in 0..=1 {
                let own = identity(model, pcb, side, [3; 8]);
                let ok = identity(model, pcb, side ^ 1, [4; 8]);
                assert_eq!(mate(&ok, own), Some([4; 8]));
                for i in 0..4 {
                    let mut bad = ok;
                    bad[i] ^= 1;
                    assert_eq!(mate(&bad, own), None)
                }
                for id in [[0; 8], [255; 8], [3; 8]] {
                    assert!(mate(&identity(model, pcb, side ^ 1, id), own).is_none())
                }
                for len in 0..12 {
                    assert!(mate(&ok[..len], own).is_none())
                }
            }
        }
    }
    #[test]
    fn role_salt() {
        assert_eq!(address([1; 8], 1, 1), [1, 1, 1, 1, 1, 193]);
        assert_eq!(address([1; 8], 2, 1), [1, 1, 1, 1, 115, 193]);
        assert_eq!(address([1; 8], 2, 0), [1, 1, 1, 1, 109, 193]);
    }
}
