# Sweep Pro RMK

RMK source for the split Sweep Pro on nice!nano-compatible nRF52840 boards.
Both use RMK development commit `6c44ea32eafb1774caa389846b1a4d64b6c32c87`.
The repository does not track generated firmware or build products.

| Board | Image | Role |
| --- | --- | --- |
| Left | `dist/sweep-pro-rmk-hybrid-v1/sweep-pro-left-rmk-hybrid-v1.uf2` | SSD1680, left key matrix and encoder, USB/BLE host and split central |
| Right | `dist/sweep-pro-rmk-hybrid-v1/sweep-pro-right-rmk-hybrid-v1.uf2` | TPS43/TPS65, right key matrix and encoder, BLE split peripheral; USB CDC for logs only |

Use these images together. Neither one pairs with a ZMK half or the previous
standalone RMK tests. The left USB/BLE device is named `Sweep Pro RMK`.
The right is not paired in the Mac's Bluetooth panel.
Flash both hybrid images together. The right applies ordinary cursor gain
and scroll scaling, while the left maps gestures and handles disconnects.
See [gesture testing and rollback](GESTURES.md).

## Standard Sweep Pro left

For the original ZMK `sweep_left_display` pinout, use
`dist/sweep-pro-left-rmk-hybrid-v1-classic-CS17-DC20.uf2` on the left with
the same hybrid v1 right image listed above. Only CS and DC change.
The U3B row below and the default build apply to the newer U3 wiring.

| Left build | CS | DC | CLK | DIN | RST | BUSY |
| --- | --- | --- | --- | --- | --- | --- |
| Standard Sweep Pro (`sweep-pro-classic`) | P0.17 | P0.20 | P0.24 | P0.22 | P1.04 | P0.06 |
| U3B (default) | P0.20 | P0.17 | P0.24 | P0.22 | P1.04 | P0.06 |

```sh
cargo build --release --locked --features sweep-pro-classic --bin sweep-pro-left-rmk-split --target-dir target/classic
python3 tools/uf2.py target/classic/thumbv7em-none-eabihf/release/sweep-pro-left-rmk-split dist/sweep-pro-left-rmk-hybrid-v1-classic-CS17-DC20.uf2
```

## Left U3B display

The left U3B build uses the same RMK keyboard and radio configuration as
`sweep-pro-left-rmk-split-ble-fix.uf2`. Keep that older file for rollback.
For a display-only test, power the left over USB and allow about 5–10 seconds
for the first refresh. Try holding Shift and toggling Caps Lock. The 152×152
Mac preview and firmware use the same renderer. See [preview](tools/preview/README.md).

| Supply enable | CLK | DIN | CS | DC | RST | BUSY |
| --- | --- | --- | --- | --- | --- | --- |
| P0.13 high | P0.24 | P0.22 | P0.20 | P0.17 | P1.04 | P0.06 pull-down |

The display worker coalesces events and uses GPIO SPI mode 0. It performs a full
refresh at startup, then 40 V3A partial updates followed by a full refresh on
the next display change. Counts refer to completed updates, not keystrokes.
Partial updates write the previous frame to 0x26 before rendering the new frame
for 0x24. The normal status screen and Q key remain active. To roll back to
the earlier U3B display firmware, use `dist/sweep-pro-left-rmk-u3b.uf2`.
USB logs include U3B BUSY times
and missing-pulse warnings. A rendered frame does not prove that the panel
updated. The peripheral supply stays enabled while this firmware runs.
The Codex strip shows idle markers on DEF and WIN. There is no live Codex link.
Right battery is conditional on a peripheral battery report, absent from the
current right image.

## Hardware test

1. Flash each controller with the matching image. Power the right half and
   plug the left half into the Mac with a USB data cable. Only power the
   intended RMK split right during the first automatic link.
2. On the left screen, the cross between the keyboard icons changes to a line when linked.
   With the left CDC serial open, the corresponding line is
   `SWEEP RIGHT link=up`. Check typing on both halves, then the two encoders.
3. Move one finger slowly and quickly, then try left and right clicks. The
   right divides ordinary X/Y motion by two with carry, before host mouse
   acceleration. Raw coordinates and all gesture thresholds are unchanged.
4. To test wireless host input, keep both sides powered, unplug the left USB,
   and pair `Sweep Pro RMK` on the Mac. The right stays linked to the left.
5. The right USB port is optional diagnostics (`Sweep Pro RMK Right Debug`).
   Open its new `/dev/cu.usbmodem...` port at 115200. Look for
   `TPS hybrid` and discrete gesture logs. Three-finger close emits F18,
   right-edge swipe emits F19, and three-finger open only logs.

This build includes hybrid TPS gestures. Mac bridge support and the
Vial/Rynk host interface remain out of scope. The normal left/right modifier and symbol layers
are included; ZMK Studio, Codex, and soft-off are not migrated. EEPROM-like
RMK data uses `0xe8000..0xec000` on each controller, separate from the ZMK
settings partition and the prior standalone RMK test regions. There is no
automatic reset on flashing. To roll back, use the previously matching pair.

## Build

Use Rust 1.100.1 or newer, the `thumbv7em-none-eabihf` target, and
`arm-none-eabi-gcc` on PATH. Python 3 is only needed to package local UF2
files. The packer checks the application vector table and flash range before
writing the UF2 and its checksum.

```sh
cargo build --release --locked --bins --target-dir target/hybrid
python3 tools/uf2.py target/hybrid/thumbv7em-none-eabihf/release/sweep-pro-left-rmk-split dist/sweep-pro-rmk-hybrid-v1/sweep-pro-left-rmk-hybrid-v1.uf2
python3 tools/uf2.py target/hybrid/thumbv7em-none-eabihf/release/sweep-pro-right-rmk-split dist/sweep-pro-rmk-hybrid-v1/sweep-pro-right-rmk-hybrid-v1.uf2
```
