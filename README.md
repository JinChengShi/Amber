# Amber（琥珀）本地音乐播放器

Rust workspace:
- `crates/amber-core` — 与 UI 无关的核心引擎（曲库 / 扫描 / 播放 / 歌词 / 封面）
- `src-tauri`       — Tauri 2 桌面应用外壳（Windows + macOS），只做命令转发与窗口
- `ui`              — 零构建的静态前端（HTML + CSS + ES Modules），Tauri 直接内嵌

## 环境要求

- Rust stable（MSVC 工具链，`x86_64-pc-windows-msvc`）
- Visual Studio 2019/2022 的 C++ 生成工具 + Windows 10 SDK（Tauri 在 Windows 上需要）
- Windows 10/11 自带 WebView2 运行时（Win11 默认已装）

## 常用命令（Windows）

> 在 Git Bash 里直接运行 `cargo` 会失败或卡住：Git 自带的 `/usr/bin/link.exe` 会遮蔽 MSVC 的 `link.exe`。
> 请用 `scripts\cargo.bat` 代替 `cargo`（它会自动定位 MSVC 与 Windows SDK 并设置好 PATH / LIB / INCLUDE）。

```powershell
scripts\cargo.bat test -p amber-core        # 核心单元测试
scripts\cargo.bat build -p amber            # 编译桌面应用（debug，产物 target\debug\amber.exe）
scripts\cargo.bat run -p amber              # 以 debug 模式启动应用（不打包）
scripts\cargo.bat build -p amber --release  # 发布构建；打包安装包需安装 tauri-cli 后执行 `cargo tauri build`
```

macOS / Linux（cargo 可直接用，且需要系统 WebKitGTK 等依赖）：

```bash
cargo test -p amber-core
cargo run -p amber
```

## 测试曲库

`scripts/make_samples.py` 用 ffmpeg 生成一小套带标签的测试音频（mp3 / flac / 内嵌与文件夹封面 / 同名 .lrc / 无标签文件），输出到 `scripts/samples/library`（已 git-ignore）：

```bash
python scripts/make_samples.py
```

启动应用后在「设置 → 曲库文件夹」添加 `scripts/samples/library` 并扫描即可。

## 端到端验收（开发用）

`scripts/e2e.js` 通过 WebView2 远程调试端口驱动真实桌面界面，覆盖：首次引导 → 添加目录 → 扫描 → 专辑墙/详情 → 播放（进度推进、WASAPI 输出）→ 在线歌词 → 本地 .lrc 歌词 → 喜欢 → 队列 → 循环/随机 → 搜索 → 歌单新建/添加/重命名/移除 → 最近/最常播放 → 曲库医生 → 设置 → 专业模式/减弱动效 → 手动粘贴歌词。截图输出到 `target/e2e/`。

```bash
# 1) 以全新数据启动应用并开启远程调试端口（PowerShell）
Remove-Item "$env:APPDATA\app.amber.player\amber.db*" -ErrorAction SilentlyContinue
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222"
.\target\debug\amber.exe

# 2) 另开终端运行（需要 Node 18+，用全局 WebSocket）
node scripts/e2e.js
```

- 在受限/沙箱会话（如某些 AI 终端）里 WebView2 渲染进程可能无法启动、窗口纯白，此时给环境变量加上 `--no-sandbox`：`--remote-debugging-port=9222 --no-sandbox`。普通桌面启动不需要它。
- `scripts/cdp.js` 是调试小工具：`node scripts/cdp.js eval "<js>"`、`node scripts/cdp.js shot out.png`、`node scripts/cdp.js targets`。
- 在线歌词链路可单独探测（不依赖界面与代理环境）：`scripts\cargo.bat run -p amber-core --example lyrics_probe -- "标题" "艺人" "专辑" 时长毫秒`。

## 数据位置

- Windows: `%APPDATA%\app.amber.player\`（`amber.db` 曲库索引 + `covers\` 封面缓存）
- macOS: `~/Library/Application Support/app.amber.player/`
- 删除这两个目录即可完全重置；不会动你的音频文件。

## 设计约束
- 源文件只读；永不删除用户音频；写回必须事务化。
- 离线优先、零遥测；联网只由用户动作或显式开启的开关触发（在线歌词默认关，首次开启需确认）。
- 视觉：暖黑 #1A1412 / 琥珀橙 #E8A33D / 米白 #F2E9DE。
