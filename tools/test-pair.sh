#!/bin/sh
# Host tests need no USB connection. Build in target/ so no binaries are tracked.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target/pair-tests
for test in ink_clock ink_typing ink_book ink_zh; do
    rustc --edition 2024 --test "src/$test.rs" -o "target/pair-tests/$test"
    "target/pair-tests/$test"
done
rustc --edition 2024 --test nxtkb-gestures/src/lib.rs -o target/pair-tests/gestures
target/pair-tests/gestures
