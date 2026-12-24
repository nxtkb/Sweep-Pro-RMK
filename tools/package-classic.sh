#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
sh tools/test-pair.sh
sh tools/build-pair.sh classic
src=dist/unified/Left-Classic
pkg=dist/classic
mkdir -p "$pkg"
cp "$src/Sweep-Pro-Left-Classic.uf2" "$pkg/Sweep-Pro-RMK-Classic-Left.uf2"
cp "$src/Sweep-Pro-Right.uf2" "$pkg/Sweep-Pro-RMK-Classic-Right.uf2"
cd "$pkg"
shasum -a 256 Sweep-Pro-RMK-Classic-Left.uf2 Sweep-Pro-RMK-Classic-Right.uf2 > SHA256SUMS
shasum -a 256 -c SHA256SUMS
