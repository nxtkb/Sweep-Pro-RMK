// R48–R53 used the same postcard tags and dimensions. The feature list
// changed when nx_update, adafruit_bl and the PCB selector were added.
// Never share a role's storage with its counterpart. Keep the header intact.
pub(super) const fn compatible(right: bool, current: u32, found: u32) -> bool {
    matches!((right, current, found),
        (false, 0x9abd_8bf9, 0x3403_af24 | 0xf70e_54b8) |
        (true,  0x89e1_56a3, 0x8d35_9c42 | 0x4935_da8a))
}
