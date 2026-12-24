#[path="../vendor/rmk/src/storage/classic.rs"]
mod classic;
#[test]
fn only_reviewed_pairs() {
    for right in [false,true] {
        let expected = if right {0x89e156a3} else {0x9abd8bf9};
        for found in [0,1,2,0xffffffff,0x3403af24,0xf70e54b8,0x8d359c42,0x4935da8a,0x98fd9a69,0x793dcc27] {
            let allowed = if right {[0x8d359c42,0x4935da8a]} else {[0x3403af24,0xf70e54b8]};
            assert_eq!(classic::compatible(right,expected,found),allowed.contains(&found));
            assert!(!classic::compatible(!right,expected,found));
            assert!(!classic::compatible(right,expected^1,found));
        }
    }
}
