# Sweep Pro RMK

RMK source for the split Sweep Pro on nice!nano-compatible nRF52840 boards.
Both use RMK development commit `6c44ea32eafb1774caa389846b1a4d64b6c32c87`.
The repository does not track generated firmware or build products.

| Board | Image | Role |
| --- | --- | --- |
| Left | `dist/sweep-pro-left-rmk-split-ble-fix.uf2` | SSD1680, left key matrix and encoder, USB/BLE host and split central |
| Right | `dist/sweep-pro-right-rmk-split.uf2` | TPS43/TPS65, right key matrix and encoder, BLE split peripheral; USB CDC for logs only |

Use these images together. Neither one pairs with a ZMK half or the previous
standalone RMK tests. The left USB/BLE device is named `Sweep Pro RMK`.
The right is not paired in the Mac's Bluetooth panel.
The fixed left image shortens the name to fit legacy HID advertising. It
retains the same split peer address and storage; the previous right image
works unchanged and no settings reset is required.

## Hardware test

1. Flash each controller with the matching image. Power the right half and
   plug the left half into the Mac with a USB data cable. Only power the
   intended RMK split right during the first automatic link.
2. On the left screen, the right-side cross changes to a check when linked.
   With the left CDC serial open, the corresponding line is
   `SWEEP RIGHT link=up`. Check typing on both halves, then the two encoders.
3. Move one finger slowly and quickly, then try left and right clicks. The
   left output divides the X/Y motion by two with carry, before host mouse
   acceleration. Raw coordinates and all gesture thresholds are unchanged.
4. To test wireless host input, keep both sides powered, unplug the left USB,
   and pair `Sweep Pro RMK` on the Mac. The right stays linked to the left.
5. The right USB port is optional diagnostics (`Sweep Pro RMK Right Debug`).
   Open its new `/dev/cu.usbmodem...` port at 115200. `TPS READY` confirms a
   raw touch frame. `3F OPEN` and `3F CLOSE` are log-only; no shortcut is sent.

This build does not add scrolling gestures, Mac bridge support, or a
Vial/Rynk host interface. The normal left/right modifier and symbol layers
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
cargo build --release --locked --bins
python3 tools/uf2.py target/thumbv7em-none-eabihf/release/sweep-pro-left-rmk-split dist/sweep-pro-left-rmk-split-ble-fix.uf2
python3 tools/uf2.py target/thumbv7em-none-eabihf/release/sweep-pro-right-rmk-split dist/sweep-pro-right-rmk-split.uf2
```
