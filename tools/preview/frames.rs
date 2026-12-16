use std::io::{self, Write};
fn main() {
    let mut out = io::stdout().lock();
    for line in io::stdin().lines() {
        let [flags, profile, battery, layer, mods, right]: [u8; 6] = line
            .unwrap()
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        out.write_all(&sweep_screen_preview::snapshot(
            flags, profile, battery, layer, mods, right,
        ))
        .unwrap();
    }
}
