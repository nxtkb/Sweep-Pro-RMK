set -eu
export RUSTUP_TOOLCHAIN=stable
if [ -f regression/five-groups.log ]; then python3 regression/extract.py >regression/frames.txt; fi
mkdir -p target/replay
rustc --edition 2024 --crate-name nxtkb_gestures --crate-type rlib nxtkb-gestures/src/lib.rs -o target/replay/libnxtkb_gestures.rlib
rustc --edition 2024 regression/replay.rs --extern nxtkb_gestures=target/replay/libnxtkb_gestures.rlib -o target/replay/check
target/replay/check "$1"
