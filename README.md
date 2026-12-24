# Sweep Pro RMK

左右手、Rynk 改键、墨水屏和触控板在同一仓库维护。新功能从统一版本创建 Git 分支，两只手始终从同一个提交生成。旧版测试包只用于回退。

## 构建

使用 Rust 1.100.1、thumbv7em-none-eabihf、Arm GCC、libclang 和 Python 3。脚本支持 PATH 中的 arm-none-eabi-gcc 或本机 Zephyr SDK。首次构建需要 Cargo 依赖。

```sh
tools/test-pair.sh
tools/build-pair.sh classic
```

| 左手 PCB | 构建参数 | 屏幕 CS / DC | 输出目录 |
| --- | --- | --- | --- |
| Sweep Pro 原版 | classic（脚本默认） | P0.17 / P0.20 | dist/unified/Left-Classic |
| U3B | u3b | P0.20 / P0.17 | dist/unified/Left-U3B |

两种左手共用 CLK P0.24、DIN P0.22、RST P1.04、BUSY P0.06 和电源 P0.13。右手使用同一份 R9 配置，兼容 TPS43 / TPS65。脚本单独编译左右手，只有右手启用 rmk/usb_log。直接运行 cargo build 不带特性会选中 U3B 左手。

构建检查 UF2 块、芯片系列、应用地址和左手的五个服务标识。标识检查只能发现遗漏，实际连接和重启保存仍需用实体键盘验证。

## 配对与验证

1. 先备份当前键位并保留原 UF2。按硬件选择左手，右手已运行 R9 时可以只更新左手。需要更新两侧时请使用同一输出目录中的一对 UF2。正常升级无需清空设置。
2. 用 USB 数据线连接左手 Sweep Pro RMK。右手通电并通过分体无线连接加入，右手的 USB 是调试串口。确认两侧按键、编码器和右 Tab 快速切层。
3. 在 NXTKB 的触控板页读取当前配置，确认右手已同步。可小幅调节速度，等保存和同步完成，重启验证后恢复原值。检查指针、点击、滚动和多指手势。
4. 检查键盘主页、时钟跨分钟刷新及 AI Monitor。NXTKB 保存屏幕时会替换整组可写页面，请先核对内容。再次切回触控板确认仍可读取。离线预览见 [预览说明](tools/preview/README.md)。

## 开发与兼容性

- src/left.rs 同时注册 0xB5 墨水屏服务和 0xB6 触控板服务。墨水屏支持 INK1、AI01、CLK1、HOM1。src/pad_store.rs 负责 TPD1、CRC 和触控板配置持久化。src/gesture.rs 和 nxtkb-gestures 处理触摸数据。
- vendor/ 基于 rmk-rs/rmk 的 6c44ea32eafb1774caa389846b1a4d64b6c32c87，包含键位处理、分体触控板配置与确认逻辑。升级时需要一并检查 vendor/rmk/src/split 和 vendor/rmk/src/keymap。
- 下面的地址区间不含末端。应用为 0x26000–0xAD000（nice!nano 0.6.0 UF2 上限），左手墨水屏双区为 0xD0000–0xD8000 和 0xDE000–0xE6000（保留 0xD6000 旧区读取，首次迁移写高区），设备名双区为 0xE6000–0xE8000，左手触控板为 0xDC000–0xDE000，RMK 配对和键位为 0xE8000–0xEC000。
- vendor/rmk/build.rs 保留原有左手 Clock 和右手 R9 的存储格式标识。RMK 还会比较版本、特性和容量。改变序列化格式时需更新标识或提供迁移方案，避免以旧格式读取新数据。历史固件的配置不保证跨版保留。
- [早期混合手势记录](GESTURES.md) 供追溯设计和测试用例。现行构建和刷写步骤以本页为准。
