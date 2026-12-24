// rustc --edition 2024 --test tools/storage-test.rs -o /tmp/nxtkb-schema && /tmp/nxtkb-schema
#[path = "../vendor/rmk/src/storage/nxtkb_v1.rs"]
mod schema;

#[test]
fn deployed_headers_remain_valid_without_rewriting_flash() {
    for (right, expected) in [(false, 0x98fd_9a69), (true, 0x793d_cc27)] {
        assert_eq!(schema::identity(right,256,4,8), (expected,expected));
        let expanded = schema::identity(right,1024,4,8);
        assert_eq!(expanded.1, expected);
        assert_ne!(expanded.0, expected);
    }
}

#[test]
fn unreviewed_slot_formats_cannot_ship() {
    for args in [(128,4,8),(256,3,8),(256,4,9),(257,4,8)] {
        assert!(std::panic::catch_unwind(||schema::identity(false,args.0,args.1,args.2)).is_err());
    }
}
