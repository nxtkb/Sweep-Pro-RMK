#!/bin/sh
set -eu
: "${LVGL:?Set LVGL to the pinned ZMK lvgl checkout}"
cd "$(dirname "$0")/../.."
o="$PWD/target/u3b/lv"
mkdir -p "$o"
sed -E 's/^#if 0 .*Set this.*/#if 1/; s/^#define LV_COLOR_DEPTH 16/#define LV_COLOR_DEPTH 1/;s/^#define LV_DPI_DEF .*/#define LV_DPI_DEF 130/;s/^#define LV_MEM_SIZE .*/#define LV_MEM_SIZE (256 * 1024U)/;s/^(#define LV_FONT_(MONTSERRAT_(10|12|16)|UNSCII_8)) +0/\1 1/;s/^#define LV_FONT_DEFAULT .*/#define LV_FONT_DEFAULT \&lv_font_unscii_8/;s/^#define LV_USE_THEME_DEFAULT 1/#define LV_USE_THEME_DEFAULT 0/;s/^#define LV_USE_THEME_SIMPLE 1/#define LV_USE_THEME_SIMPLE 0/' "$LVGL/lv_conf_template.h" > "$o/lv_conf.h"
cmake -GNinja -S "$LVGL" -B "$o" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DLV_CONF_PATH= -DLV_CONF_INCLUDE_SIMPLE=ON -DCMAKE_C_FLAGS="-I$o" -DLV_CONF_BUILD_DISABLE_THORVG_INTERNAL=ON -DCMAKE_BUILD_TYPE=Release
cmake --build "$o" --target lvgl -j8
