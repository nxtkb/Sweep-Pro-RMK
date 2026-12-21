#![allow(dead_code)]
#[path = "../src/ink_book.rs"]
mod ink_book;
#[path = "../src/ink_wire.rs"]
mod ink_wire;

use ink_book::{Book, FRAME, PAGE, crc};
use ink_wire::Receiver;

fn sample() -> (Book, Vec<Vec<u8>>, Vec<u8>) {
    let mut bytes = [0; 4 + PAGE];
    bytes[..4].copy_from_slice(&[1, 0, 1, 1]);
    bytes[7] = 0xa1;
    assert!(ink_book::valid(&bytes));
    let mut book = Book::new();
    book.load(&bytes);
    let mut frame = vec![0xab; FRAME + 4];
    frame[..4].copy_from_slice(&book.settings());
    let checksum = crc(&frame).to_le_bytes();
    let packets = frame
        .chunks(224)
        .enumerate()
        .map(|(index, part)| [&checksum[..], &((index * 224) as u16).to_le_bytes(), part].concat())
        .collect();
    (book, packets, frame)
}

#[test]
fn wireless_only_updates_provisioned_page_on_final_ack() {
    let mut rx = Receiver::new();
    let (mut book, packets, frame) = sample();
    assert_eq!(rx.accept(&mut Book::new(), &packets[0]), None);
    assert_eq!(rx.accept(&mut book, &[]), Some(([1, 1, 0, 0], false)));
    let old = book.bytes;
    for p in &packets[..12] {
        assert_eq!(rx.accept(&mut book, p), Some(([1, 1, 0, 0], false)));
        assert_eq!(book.bytes, old);
        assert!(!book.live);
    }
    assert_eq!(
        rx.accept(&mut book, &packets[12]),
        Some((crc(&frame).to_le_bytes(), true))
    );
    assert!(book.live);
    assert_eq!(book.bytes[20..20 + FRAME], frame[4..]);
}

#[test]
fn interrupted_corrupt_and_stale_frames_leave_display_intact() {
    let mut rx = Receiver::new();
    let (mut book, mut packets, _) = sample();
    let old = book.bytes;
    assert!(rx.accept(&mut book, &packets[1]).is_none());
    assert!(rx.accept(&mut book, &packets[0]).is_some());
    assert!(rx.accept(&mut book, &packets[2]).is_none());
    packets[1][0] ^= 1;
    assert!(rx.accept(&mut book, &packets[1]).is_none());
    packets[1][0] ^= 1;
    packets[1][6] ^= 1;
    for p in &packets[..12] {
        rx.accept(&mut book, p).unwrap();
    }
    assert!(rx.accept(&mut book, &packets[12]).is_none());
    assert_eq!(book.bytes, old);
    packets[1][6] ^= 1;
    for p in &packets[..12] {
        rx.accept(&mut book, p).unwrap();
    }
    book.bytes[2] = 2;
    assert!(rx.accept(&mut book, &packets[12]).is_none());
    assert!(rx.accept(&mut book, &packets[0]).is_none());
    assert!(!book.live);
    book.bytes[2] = 1;
    assert_eq!(book.bytes, old);
    for p in packets {
        rx.accept(&mut book, &p).unwrap();
    }
    assert!(book.live);
}
