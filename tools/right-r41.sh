#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p dist
export LC_ALL=C LANG=C LC_CTYPE=C
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH" RUSTUP_TOOLCHAIN=stable
export CC_thumbv7em_none_eabihf=$HOME/zephyr-sdk-0.17.0/arm-zephyr-eabi/bin/arm-zephyr-eabi-gcc AR_thumbv7em_none_eabihf=$HOME/zephyr-sdk-0.17.0/arm-zephyr-eabi/bin/arm-zephyr-eabi-ar LIBCLANG_PATH=/opt/homebrew/opt/llvm/lib
cargo build --locked --release --offline --features sweep-pro-classic,rmk/usb_log --bin sweep-pro-right-rmk-split
python3 tools/uf2.py target/thumbv7em-none-eabihf/release/sweep-pro-right-rmk-split dist/Sweep-Pro-Touch-R41-Swipe-right.uf2
