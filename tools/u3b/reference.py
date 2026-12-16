"""Generate native LVGL references from the pinned U3B widget sources, no firmware edits."""
from pathlib import Path
import os, subprocess as sp, re
root=Path(__file__).resolve().parents[2]
os.chdir(root)
o=Path('target/u3b')
lv=Path(os.environ['LVGL'])
z=Path(os.environ['ZMK_DISPLAY'])
w=z/'widgets'
def fn(file,symbol):
    src=file.read_text()
    p=src.index(symbol+'(')
    start=src.rfind('\n',0,p)+1
    return src[start:src.index('\n}',p)+2]+'\n'
def widget(name,fun):
    return fn(w/(name+'.c'),fun)
cs=z/'custom_status_screen.c'
src='''
#include "lvgl.h"
#include <stdio.h>
#include <string.h>
#include <stdarg.h>
#include <stdlib.h>
#include <assert.h>
LV_FONT_DECLARE(font_18_big_john);
LV_FONT_DECLARE(lv_mac_modifier_symbol);
LV_FONT_DECLARE(lv_custom_symbol);
#define sys_slist_append(a,b) ((void)0)
#define BIT(n) (1u<<(n))
#define MIN(a,b) ((a)<(b)?(a):(b))
#define CONFIG_ZMK_KEYBOARD_NAME "Sweep Pro"
#define LV_SYMBOL_KEYBOARD_1 "\\xEF\\x84\\x9C"
#define CODEX_STATUS_WIDTH 152
#define CODEX_STATUS_HEIGHT 12
#define BATTERY_STATUS_ITEM_COUNT 2
#define IS_ENABLED(x) 1
#define ZMK_TRANSPORT_USB 1
#define HID_INDICATOR_CAPS 4
#define HID_INDICATOR_COUNT 5
static int profile;
#define zmk_ble_active_profile_index() profile
struct output_status_state { bool usb_present,active_profile_bonded,active_profile_connected; struct {int transport;} selected_endpoint;};
struct battery_status_item {unsigned level;bool valid,usb_present;};
struct battery_status_state {struct battery_status_item items[2];};
typedef struct {lv_obj_t *obj,*label;} simple_t;
'''
for name in ['logo','output_status','hid_indicators_status','codex_status']:
    s=(w/(name+'.h')).read_text()
    tag='struct zmk_widget_'+name+' {'
    src+=s[s.index(tag):s.index('};',s.index(tag))+2].replace('sys_snode_t','int')+'\n'
src+=fn(cs,'set_epaper_screen_style')+fn(cs,'is_epaper_fill_bar')+fn(cs,'set_epaper_widget_style')
for name in ['output_status','logo','hid_indicators_status','codex_status']:
    method=widget(name,'zmk_widget_'+name+'_init')
    method=re.sub(r'^\s*(?:widget_\w+_init|codex_status_update_cb)\(.*?;','',method,flags=re.M)
    src+=method
src+=widget('output_status','set_status_symbol')
src+=widget('peripheral_status','set_status_symbol').replace('set_status_symbol','set_right')
for f in ['get_battery_symbol','append_battery_text','set_battery_symbol']:
    src+=widget('battery_status',f)
s=(w/'hid_indicators_status.c').read_text()
src+=s[s.index('#define LV_SYMBOL_MOD_ALT'):s.index('enum hid_indicator_cell')]
src+=Path('tools/u3b/reference.c').read_text()
(o/'host.c').write_text(src)
sp.run(['clang','-std=c11','-O2','-DLV_CONF_INCLUDE_SIMPLE','-I'+str(o/'lv'),'-I'+str(lv),str(o/'host.c'),*map(str,(z/'images').glob('*.c')),str(z/'fonts/font_18_big_john.c'),str(o/'lv/lib/liblvgl.a'),'-o',str(o/'host')],check=True)
