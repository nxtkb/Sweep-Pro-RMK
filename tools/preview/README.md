# Sweep Pro 左手墨水屏预览

双击 `dist/Sweep-Pro-Preview.html`。可以单独复制这份 HTML 到其他电脑，全程离线，状态由右侧面板模拟。

- “RMK · Pixel”直接编译固件的 `src/render.rs` 和 `src/u3b/` 黑白图块。旧版对照使用 `legacy.rs` 和原来的 `src/screen_assets.rs`，只参与预览编译。
- 切换输出、蓝牙通道、右手连接、键盘层和修饰键。右手电量示例需要打开右手连接。当前右手固件不发送电量。电量为零或未知时按 ZMK 规则隐藏。主页不再显示任务状态，AI Monitor 使用独立页面。
- 导出 PNG 为 152 × 152 黑白像素，不带网格和纸张底色。残影、延迟和对比度以实物为准。

## 重新生成

修改绘图代码后双击本目录的 `更新预览.command`。也可在项目根目录运行 `python3 tools/preview/build.py`。需要 Python 3、Node、Rust 和 wasm32-unknown-unknown 目标。脚本比对 Mac 和浏览器的 600 组帧数据，成功后写入 HTML，不覆盖 UF2。

## 同步主页图块

日常构建直接使用 src/u3b/ 中的黑白图块。更新图形时，请在 NXTKB 的 desktop 目录运行以下命令，将参数替换成固件项目根目录。需要支持 TypeScript 的 Node 版本。

```sh
node tools/ink-home.mjs /path/to/Sweep-Pro-RMK-Split-Test
```

这一步同时生成 App 的 src/inkSample.ts 与固件的状态图块。随后重新构建桌面端、固件和预览。旧 tools/u3b/assets.py 会覆盖这些图块，仅供在独立副本中复现旧版 ZMK 参照图。使用旧图块时可通过 CHECK_LEGACY_LVGL=1 启用旧参照比对。
