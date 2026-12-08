# Taskbar Lyrics {{TAG}}

纯 Rust + 原生 Win32 / Direct2D / DirectWrite / WinRT 打造的通用 **Windows 10 / Windows 11 任务栏歌词**，单文件免安装，开箱即用。

## 核心亮点

### 1. Lyricon（词幕）分层渲染管线
- **封面双主色 HSL 聚类提取**：自动从 SMTC 缩略图或 Folia 封面提取主色 1 与主色 2（过滤黑/白/低饱和灰像素，强制色相角差 `≥ 30°`），按深浅任务栏自动钳位亮度（深色 `65%~80%` / 浅色 `35%~50%`），切歌平滑缓动 `300ms`。
- **15% 宽羽化逐字扫光与边缘渐隐**：底层 `主色 1 → 主色 2` 横向渐变 + 顶层双层互补 `OpacityMask` 实现柔和羽化推进；单句超宽平滑滚动时自动叠加左 `12px` / 右 `24px` 透明渐隐遮罩。
- **副行翻译完全独立配色**：双语模式下副行拥有与主歌词平权的独立配色菜单（封面双色 / 经典原生 / 莫奈动态流光 / 极光彩虹流光 / 跟随系统色 / 多款 MD3 预设 / 自定义 Hex），支持独立开启流光流动与同步羽化扫光。

### 2. 开始菜单专辑封面覆盖（独立拖拽 & 滚轮缩放 & 独立穿透）
- 通过 Windows UI Automation 精准定位 Win10 / Win11（靠左或居中）开始按钮，将高清圆角专辑封面覆盖在开始图标上。
- 默认启用 **独立鼠标穿透**（点击封面仍可正常打开 Windows 开始菜单）。
- 取消勾选「封面鼠标穿透」即可解锁：**左键拖拽微调位置、滚轮缩放大小（±2px）**，调完重新锁定即可；也支持切换为「歌词左侧微缩图标」或「隐藏封面」。

### 3. 高自由度排版与系统集成
- **对齐与定位**：支持文字居中（默认）/ 靠左 / 靠右；支持自动避让 / 靠左 / 居中 / 靠右 / 自定义位置，提供「悬浮贴附（推荐 Win10/11）」与「嵌入任务栏（经典 Win10）」双挂载模式。
- **系统细节**：歌词条与封面独立控制鼠标穿透、空闲隐藏/常驻切换、全屏应用自动隐藏、Explorer 重启自动恢复、`config.json` 热重载、开机自启。

### 4. 三模式媒体与歌词引擎
- **宿主直连 IPC 模式（`--folia-ipc`）**：作为 sidecar 由 [`nuclearmilk/folia-mod`](https://github.com/nuclearmilk/folia-mod) 直接启动，通过 stdin/stdout NDJSON 零延迟同步歌名、封面、逐字/双语歌词与实时播放进度。
- **Folia Stage API 模式**：独立运行时自动读取 `%APPDATA%\Folia\stage\connection.json` 连接 WebSocket，支持毫秒级时钟、反向播控与 HiFi WASAPI 独占模式。
- **Windows SMTC 通用模式**：兼容网易云音乐、QQ 音乐、Spotify、Apple Music、foobar2000、落雪音乐、Edge/Chrome 等播放器，内置多源歌词聚合（网易云 YRC 逐字 / Enhanced LRC / 标准 LRC + LRCLIB）与本地缓存。

## 下载说明

| 文件 | 说明 |
| --- | --- |
| `taskbar-lyrics.exe` | Windows x64 单文件可执行程序，下载后双击即可直接运行 |
| `{{ZIP_NAME}}` | 压缩归档包（含 `taskbar-lyrics.exe`、`README.md`、`LICENSE`） |
| `SHA256SUMS.txt` | 各发布文件的 SHA-256 校验值 |

> 配置文件路径：`%APPDATA%\TaskbarLyrics\config.json`  
> 运行日志路径：`%LOCALAPPDATA%\TaskbarLyrics\taskbar-lyrics.log`  
> 源码仓库：`https://github.com/{{REPO}}`
