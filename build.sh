#!/bin/sh
# Maintainer entry point. Only the product name and public revision cross repositories.
set -eu
cd "$(dirname "$0")"
product=Sweep-Pro-RMK
if [ -n "${NXTKB_RMK:-}" ]; then
    exec python3 "$NXTKB_RMK/tools/publish.py" "$product" "$PWD/product.json"
fi
test -z "$(git status --porcelain -- product.json)" || { echo 'Commit product.json first.' >&2; exit 1; }
revision=$(git rev-parse HEAD)
test "$revision" = "$(gh api "repos/nxtkb/$product/commits/main" --jq .sha)" || { echo 'Use the published main revision.' >&2; exit 1; }
exec gh workflow run product.yml --repo nxtkb/NXTKB-RMK --ref main -f product="$product" -f revision="$revision"
