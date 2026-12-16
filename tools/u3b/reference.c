// Desktop-only shim. The generator imports the widget constructors from ZMK.
// For event-backed widgets, substitute a stable snapshot of the event fields.
static uint8_t buf[2896] __attribute__((aligned(8)));
static uint8_t pixels[2888];
static void flush(lv_display_t *d, const lv_area_t *a, uint8_t *map) {
  assert(a->x1 == 0 && a->x2 == 151 && a->y1 == 0 && a->y2 == 151);
  memcpy(pixels, map + 8, 2888);
  lv_display_flush_ready(d);
}
static lv_obj_t *label(lv_obj_t *s, const lv_font_t *font, lv_align_t pos,
                       int y) {
  lv_obj_t *l = lv_label_create(s);
  lv_obj_set_style_text_font(l, font, 0);
  set_epaper_widget_style(l);
  lv_obj_align(l, pos, 0, y);
  return l;
}
static void place(lv_obj_t *obj, lv_align_t align, int y) {
  set_epaper_widget_style(obj);
  lv_obj_align(obj, align, 0, y);
}
int main(void) {
  lv_init();
  lv_display_t *d = lv_display_create(152, 152);
  lv_display_set_dpi(d, 130);
  lv_display_set_color_format(d, LV_COLOR_FORMAT_I1);
  lv_display_set_buffers(d, buf, NULL, sizeof(buf),
                         LV_DISPLAY_RENDER_MODE_FULL);
  lv_display_set_flush_cb(d, flush);
  lv_display_set_theme(d, lv_theme_mono_init(d, false, &lv_font_unscii_8,
                                             &lv_font_montserrat_12,
                                             &lv_font_unscii_8));
  lv_obj_t *s = lv_obj_create(NULL);
  set_epaper_screen_style(s);
  struct zmk_widget_output_status out = {0};
  zmk_widget_output_status_init(&out, s);
  place(out.obj, LV_ALIGN_TOP_LEFT, 0);
  lv_obj_set_style_text_font(out.obj, &lv_custom_symbol, 0);
  lv_obj_t *b = label(s, &lv_font_montserrat_12, LV_ALIGN_TOP_RIGHT, 0);
  lv_obj_set_style_text_line_space(b, -1, 0);
  struct zmk_widget_logo logo = {0};
  zmk_widget_logo_init(&logo, s);
  place(logo.obj, LV_ALIGN_TOP_MID, 34);
  lv_obj_t *r = label(s, &lv_custom_symbol, LV_ALIGN_TOP_MID, 70);
  lv_label_set_text(label(s, &lv_font_montserrat_14, LV_ALIGN_TOP_MID, 96),
                    CONFIG_ZMK_KEYBOARD_NAME);
  struct zmk_widget_codex_status codex = {0};
  zmk_widget_codex_status_init(&codex, s);
  lv_obj_align(codex.obj, LV_ALIGN_TOP_MID, 0, 116);
  lv_obj_t *l = label(s, &lv_font_montserrat_12, LV_ALIGN_BOTTOM_LEFT, 0);
  struct zmk_widget_hid_indicators_status hid = {0};
  zmk_widget_hid_indicators_status_init(&hid, s);
  const char *names[] = {LV_SYMBOL_MOD_ALT, LV_SYMBOL_MOD_CTRL,
                         LV_SYMBOL_MOD_CMD, LV_SYMBOL_MOD_SHIFT, "A"};
  for (int i = 0; i < 5; i++) {
    lv_label_set_text(hid.cells[i], names[i]);
    if (i < 4)
      lv_label_set_text(hid.cell_shadows[i], names[i]);
  }
  place(hid.obj, LV_ALIGN_BOTTOM_RIGHT, 0);
  lv_screen_load(s);
  const char *layers[] = {"DEF", "WIN", "NUM", "SYM", "FUN", "MOUSE"};
  unsigned flags, p, bat, layer, mods, rb;
  while (scanf("%u%u%u%u%u%u", &flags, &p, &bat, &layer, &mods, &rb) == 6) {
    profile = p;
    set_status_symbol(&out,
                      (struct output_status_state){
                          flags & 1, flags & 32, flags & 4, {!!(flags & 2)}});
    set_battery_symbol(
        b,
        (struct battery_status_state){
            .items = {{bat, bat > 0 && bat <= 100, flags & 1},
                      {rb, rb > 0 && rb <= 100 && (flags & 16), flags & 64}}});
    set_right(r, flags & 16);
    lv_label_set_text(l, layers[layer]);
    if (layer <= 1)
      lv_obj_clear_flag(codex.obj, LV_OBJ_FLAG_HIDDEN);
    else
      lv_obj_add_flag(codex.obj, LV_OBJ_FLAG_HIDDEN);
    unsigned masks[] = {0x44, 0x11, 0x88, 0x22};
    for (int i = 0; i < 5; i++) {
      if (i == 4 ? (flags & 8) : (mods & masks[i]))
        lv_obj_clear_flag(hid.active_lines[i], LV_OBJ_FLAG_HIDDEN);
      else
        lv_obj_add_flag(hid.active_lines[i], LV_OBJ_FLAG_HIDDEN);
    }
    lv_obj_invalidate(s);
    lv_refr_now(d);
    fwrite(pixels, 1, sizeof pixels, stdout);
  }
  return 0;
}
