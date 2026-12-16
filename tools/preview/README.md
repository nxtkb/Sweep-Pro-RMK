# Sweep Pro 左手墨水屏预览

双击 `dist/Sweep-Pro-Preview.html`。可以单独复制这份 HTML 到其他电脑，全程离线，状态由右侧面板模拟。

- “RMK · U3B”直接编译固件的 `src/render.rs` 和 `src/u3b/` 黑白图块。旧版对照使用 `legacy.rs` 和原来的 `src/screen_assets.rs`，只参与预览编译。
- 切换输出、蓝牙通道、右手连接、键盘层和修饰键。右手电量示例需要打开右手连接。当前右手固件不发送电量。电量为零或未知时按 ZMK 规则隐藏。DEF、WIN 下的 Codex 栏只显示空闲状态。
- 导出 PNG 为 152 × 152 黑白像素，不带网格和纸张底色。残影、延迟和对比度以实物为准。

## 重新生成

修改绘图代码后双击本目录的 `更新预览.command`。也可在项目根目录运行 `python3 tools/preview/build.py`。需要 Python 3、Node、Rust 和 wasm32-unknown-unknown 目标。脚本比对 Mac 和浏览器的 600 组帧数据，成功后写入 HTML，不覆盖 UF2。

## 从 ZMK U3B 重新生成图块

日常构建直接使用仓库中的图块。原控件改版时，在仓库根目录设置 LVGL 为对应的 LVGL 9.3 源码目录，ZMK_DISPLAY 为含 custom_status_screen.c 的 sweep_display 目录。使用 CMake、Ninja 和 clang 执行以下命令。

```sh
sh tools/u3b/lvgl.sh
python3 tools/u3b/reference.py
python3 tools/u3b/assets.py
python3 tools/preview/build.py
```

本地存在 `target/u3b/host` 时，最后一步额外对比 LVGL 控件参照帧。参照程序用模拟事件、六个 RMK 层名及空闲 Codex 状态，验证图形和排版。它不模拟主控、真实通信或屏幕波形。
