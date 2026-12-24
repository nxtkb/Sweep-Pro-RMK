use std::io::{self, Write};
fn main() {
    let frame = sweep_screen_preview::pairing_frame(&std::env::args().nth(1).unwrap_or_default());
    let mut out = io::stdout().lock();
    out.write_all(b"P4\n152 152\n").unwrap();
    out.write_all(&frame.map(|b| !b)).unwrap();
}
