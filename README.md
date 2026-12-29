# Sweep Pro

**NXTKB · Split keyboard · E-ink display · Dual encoders · Trackpad**

[固件下载 / Releases](https://github.com/nxtkb/Sweep-Pro-RMK/releases) · [反馈 / Issues](https://github.com/nxtkb/Sweep-Pro-RMK/issues) · [产品配置 / Product](product.json)

左右手分体，支持墨水屏、双旋钮和触控板。用 NXTKB App 调整键位、触控板与墨水屏。

## 如何选择固件

| 硬件版本 | 文件名前缀 |
|---|---|
| Sweep Pro · Cirque | Sweep-Pro-RMK-Classic-Cirque |
| Sweep Pro · TPS（TPS43 / TPS65） | Sweep-Pro-RMK-U3B |

文件前缀沿用原有硬件标识，方便已安装的 APP 识别更新。早期 2/1 设备已停止提供新固件，请勿混刷。

TPS43 and TPS65 use the same TPS firmware. Legacy 2/1 devices cannot use either package.

在 NXTKB App 的「设备与备份」中先备份键位，再检查更新。手动刷写时，选择同一版本、相同前缀的 `-Left.uf2` 和 `-Right.uf2`，分别用于左手与右手。若下载页没有对应文件，请继续使用当前固件。旧版本仅适用于该版本说明中列出的硬件。

Back up your settings before updating. Use matching Left and Right files from the same release. Keep your current firmware if no matching pair is available.

## 反馈问题与建议

请在 Issues 中填写键盘版本、固件版本、连接方式、问题现象和复现步骤。新功能由 NXTKB 团队统一维护。

## Maintainers

产品配置在 `product.json`。在本仓库运行 `sh build.sh` 可以单独构建本产品。需要有 NXTKB 私有固件仓库访问权限的 GitHub CLI 账号。构建产物留在私有 Actions，编译不会发布版本。配置文件的版本号代表构建目标，已发布版本以 Releases 为准。

Run `sh build.sh` from a clean checkout of main to request a private build. Set `NXTKB_RMK` to a local private checkout for an offline build with an installed toolchain and dependency cache.
