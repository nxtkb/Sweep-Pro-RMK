#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
sh tools/test-pair.sh
sh tools/build-pair.sh u3b
pkg=dist/package
mkdir -p "$pkg"
cp dist/unified/Left-U3B/Sweep-Pro-Left-U3B.uf2 "$pkg/Sweep-Pro-RMK-U3B-Left.uf2"
cp dist/unified/Left-U3B/Sweep-Pro-Right.uf2 "$pkg/Sweep-Pro-RMK-U3B-Right.uf2"
cd "$pkg"
sha256sum Sweep-Pro-RMK-U3B-Left.uf2 Sweep-Pro-RMK-U3B-Right.uf2 > SHA256SUMS
sha256sum -c SHA256SUMS
