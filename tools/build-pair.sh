#!/bin/sh
# Build the two roles separately. Enabling usb_log on the central changes its USB and storage profile.
set -eu
cd "$(dirname "$0")/.."
case "${1:-classic}" in
    classic) set -- --features sweep-pro-classic; left=Left-Classic; right_features=sweep-pro-classic,rmk/usb_log ;;
    u3b) set --; left=Left-U3B; right_features=rmk/usb_log ;;
    *) echo "Usage: $0 [classic|u3b]" >&2; exit 2 ;;
esac
arm="$HOME/zephyr-sdk-0.17.0/arm-zephyr-eabi/bin/arm-zephyr-eabi"
if [ -x "$arm-gcc" ]; then
    export CC_thumbv7em_none_eabihf="${CC_thumbv7em_none_eabihf:-$arm-gcc}"
    export AR_thumbv7em_none_eabihf="${AR_thumbv7em_none_eabihf:-$arm-ar}"
fi
if [ -d /opt/homebrew/opt/llvm/lib ]; then
    export LIBCLANG_PATH="${LIBCLANG_PATH:-/opt/homebrew/opt/llvm/lib}"
fi
target=thumbv7em-none-eabihf
bin="target/$target/release"
out="dist/unified/$left"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked --target "$target" "$@" --bin sweep-pro-left-rmk-split
cargo build --release --locked --target "$target" --features "$right_features" --bin sweep-pro-right-rmk-split
python3 tools/uf2.py "$bin/sweep-pro-left-rmk-split" "$out/Sweep-Pro-$left.uf2"
python3 tools/uf2.py "$bin/sweep-pro-right-rmk-split" "$out/Sweep-Pro-Right.uf2"
python3 tools/verify-pair.py "$out/Sweep-Pro-$left.uf2" "$out/Sweep-Pro-Right.uf2"
