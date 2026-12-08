# Taskbar Lyrics (Rust)

[![GitHub Release](https://img.shields.io/github/v/release/nuclearmilk/taskbar-lyrics?display_name=tag)](https://github.com/nuclearmilk/taskbar-lyrics/releases/latest)
[![Build Release](https://github.com/nuclearmilk/taskbar-lyrics/actions/workflows/release.yml/badge.svg)](https://github.com/nuclearmilk/taskbar-lyrics/actions/workflows/release.yml)

极简轻量的通用 **Windows 10 / Windows 11 任务栏歌词**，纯 Rust + 原生 Win32 / Direct2D / DirectWrite / WinRT 实现，单文件 ~2.6 MB 免安装运行。深度适配 [`nuclearmilk/folia-mod`](https://github.com/nuclearmilk/folia-mod)（支持 `--folia-ipc` 宿主直连管道与 Folia Stage API），同时通过 Windows SMTC 兼容网易云音乐、QQ 音乐、Spotify、Apple Music、foobar2000、Edge/Chrome 等几乎所有播放器。

## 下载使用

- **独立版下载**：前往 [GitHub Releases](https://github.com/nuclearmilk/taskbar-lyrics/releases/latest) 直接下载 `taskbar-lyrics.exe`（免安装双击即用）或 `taskbar-lyrics-*-win-x64.zip`。
- **Folia 一体集成版**：[`nuclearmilk/folia-mod`](https://github.com/nuclearmilk/folia-mod/releases/latest) 的 Windows 安装包已内置本组件作为任务栏歌词引擎，安装后可在 `设置 → 桌面 → 任务栏歌词` 一键开启。

## 核心特性

1. **Lyricon（词幕）分层渲染管线**
   - **封面双主色 HSL 聚类提取**：自动从 SMTC 缩略图或 Folia Stage API `coverUrl` 提取封面主色 1 与主色 2（过滤黑/白/低饱和灰像素，强制色相角差 `≥ 30°`），按深浅任务栏自动钳位 HSL 亮度（深色 `65%~80%` / 浅色 `35%~50%`），切歌平滑缓动 `300ms`。
   - **15% 宽羽化逐字扫光 + 边缘渐隐**：底层 `主色 1 → 主色 2` 横向线性渐变 + 顶层双层互补 `OpacityMask` 实现柔和羽化推进；单句超宽平滑滚动时自动叠加左 `12px` / 右 `24px` 边缘透明渐隐遮罩。
   - **副行翻译完全独立配色**：双语模式下副行拥有与主歌词完全平权的配色子菜单（封面双色 / 经典原生 / 莫奈动态流光 / 极光彩虹流光 / 跟随系统色 / 多款 MD3 预设 / 自定义 Hex），支持独立开启流光流动与同步羽化扫光。
2. **开始菜单专辑封面覆盖（独立拖动 & 独立穿透）**
   - 自动通过 Windows UI Automation 精准定位 Win10 / Win11（靠左或居中）开始菜单按钮，将 `64×64` 高清圆角封面覆盖在开始图标上；
   - 默认启用 **独立鼠标穿透**（点击专辑封面依然正常打开 Windows 开始菜单）；
   - 取消勾选「封面鼠标穿透」即可解锁，**左键直接拖动封面精调偏移、滚轮直接缩放封面大小（±2px）**，调完再锁定穿透即可；也可切换为「歌词左侧 16×16 微缩图标」或「隐藏封面」。
3. **高自由度开关与排版**
   - 文字对齐支持 **居中（默认）/ 靠左 / 靠右**；
   - 任务栏位置支持 **自动避让 / 靠左 / 居中 / 靠右 / 自定义位置**，挂载模式支持 **悬浮贴附（推荐 Win10/11）** 与 **嵌入任务栏（经典 Win10）**；
   - 歌词条与封面分别独立控制鼠标穿透；支持空闲常驻/隐藏切换、全屏应用自动隐藏、Explorer 重启自动恢复、`config.json` 热重载与开机自启。
4. **三模式智能媒体采集 & 多源歌词引擎**
   - **宿主直连 IPC 模式（`--folia-ipc`）**：作为 sidecar 由 [`nuclearmilk/folia-mod`](https://github.com/nuclearmilk/folia-mod) 直接启动，通过 stdin/stdout NDJSON 管道零延迟接收歌名、封面、逐字/双语歌词与播放进度，关闭主程序自动退出；
   - **Folia Stage API 优先**：独立运行时自动读取 `%APPDATA%\Folia\stage\connection.json` 连接 `WS /stage/player/ws`，支持毫秒级时钟、反向播控、网易云歌曲 ID 直连拉词，以及 **HiFi WASAPI 独占模式**；
   - **Windows SMTC 通用回退**：内置 Folia / 网易云 / QQ / Spotify / Apple Music / 落雪等白名单，支持 `InfLink-rs` 双会话自动优选带进度会话；
   - 支持 **网易云 YRC 逐字**、**Enhanced LRC**、**标准 LRC** 与双语翻译对齐，多源聚合（网易云 + LRCLIB）+ 本地磁盘缓存。

## 构建与运行

项目内置免 MSVC 依赖的自动构建脚本 `build.ps1`（基于 `x86_64-pc-windows-gnullvm` + `rust-lld`）：

```powershell
# 运行全量单元测试
.\build.ps1 -Test

# 编译优化后的单文件 Release 可执行程序（输出到 dist\taskbar-lyrics.exe）
.\build.ps1 -Release

# 测试并打包
.\build.ps1 -Test -Release
```

生成的单文件程序位于 `dist\taskbar-lyrics.exe`，配置文件位于 `%APPDATA%\TaskbarLyrics\config.json`，运行日志位于 `%LOCALAPPDATA%\TaskbarLyrics\taskbar-lyrics.log`。
