#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
rustc --edition 2024 --test vendor/rmk/src/keymap/sweep_policy.rs -o target/session
target/session
for os in 0 1; do
    cargo run --locked --manifest-path tools/host-r38/Cargo.toml --target "$(rustc -vV | sed -n 's/^host: //p')" -- "$os"
done
