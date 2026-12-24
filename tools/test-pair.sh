#!/bin/sh
# Host tests need no USB connection. Build in target/ so no binaries are tracked.
set -eu
cd "$(dirname "$0")/.."
python3 tools/pack-display.py --check
mkdir -p target/pair-tests
for test in battery_tiles epd_timing epd_health ink_links ink_clock ink_typing ink_book ink_zh ink_trackpad pad_health; do
    rustc --edition 2024 --test "src/$test.rs" -o "target/pair-tests/$test"
    "target/pair-tests/$test"
done
rustc --edition 2024 --test vendor/rmk/src/split/health.rs -o target/pair-tests/pad_link
target/pair-tests/pad_link
rustc --edition 2024 --test nxtkb-gestures/src/lib.rs -o target/pair-tests/gestures
target/pair-tests/gestures
rustc --edition 2024 --crate-name nxtkb_gestures --crate-type rlib nxtkb-gestures/src/lib.rs -o target/pair-tests/libnxtkb_gestures.rlib
rustc --edition 2024 --test tools/trace-test.rs --extern nxtkb_gestures=target/pair-tests/libnxtkb_gestures.rlib -o target/pair-tests/trace
target/pair-tests/trace
rustc --edition 2024 --test tools/ink-wire-tests.rs -o target/pair-tests/ink_wire
target/pair-tests/ink_wire
rustc --edition 2024 --test tools/profile-tests.rs -o target/pair-tests/profiles
target/pair-tests/profiles
rustc --edition 2024 --test vendor/rmk/src/ble/pairing_attempt.rs -o target/pair-tests/pairing_attempt
target/pair-tests/pairing_attempt
