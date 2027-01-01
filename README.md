# 琥珀 · Amber

本地优先的桌面音乐播放器：曲库、播放、歌词、音效、均衡器、无损独占输出与高级可视化，一台电脑就能听完整个曲库。不登录、不联网也能用，源文件只读，零遥测。

![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB)
![Rust](https://img.shields.io/badge/Rust-2021-DEA584)
![SQLite](https://img.shields.io/badge/SQLite-3-003B57)
![License](https://img.shields.io/badge/License-MIT-blue)

[![下载最新版](https://img.shields.io/badge/%E2%AC%87%20%E4%B8%8B%E8%BD%BD%E6%9C%80%E6%96%B0%E7%89%88-Windows%20%C2%B7%20macOS-2ea44f?style=for-the-badge&logo=windows)](https://github.com/JinChengShi/Amber/releases/latest)

> 💾 Windows 10 / 11 x64，或 macOS 11+（Intel 与 Apple Silicon 通用）。Release 里提供四种包：**Windows 安装版**（推荐）、**Windows 便携版**（绿色免安装，单个 exe）、**MSI**（批量部署）、**macOS 通用 dmg**。
>
> ⚠️ macOS 首次打开会提示「Apple 无法验证 Amber.app」——因为当前使用 ad-hoc 签名（无开发者证书）而非公证签名。放行方法：系统设置 → 隐私与安全性 → 「仍要打开」，或执行 `xattr -dr com.apple.quarantine /Applications/Amber.app`。详见 [docs/USAGE.md](docs/USAGE.md) 安装章节。
> 📖 **使用说明（操作手顺）**：[docs/USAGE.md](docs/USAGE.md) —— 从安装、导入曲库，到播放、歌词、音效、EQ、独占输出、可视化、解锁与标签编辑，逐项说明。第一次用建议先读这份。
>
> 🚗 **Android 车机 / 电视版**：`android/` 下是面向车机横屏与 Android TV（海信电视、投影等）的独立轻量实现（Kotlin + Compose + Media3），保留曲库扫描（含车机 U 盘挂载点探测）、M3U/M3U8 歌单发现与导入导出、自建歌单、后台播放、熄火恢复会话、四种播放模式、15 种音效与 6 套皮肤；**免费版 / 专业版 / 7 天试用与桌面版对齐**，使用同一套 `AMBER-` 离线激活码（免费版可永久使用本地功能，专业版解锁歌单导入 / 导出），侧栏「授权激活」可查看机器码与激活状态。不含标签编辑与转码。电视 / 投影支持遥控器方向键操作、正在播放页「息屏播放」（倒计时 5 秒后让设备真休眠、关闭投影光源而音乐继续播放，任意键唤醒；首次在引导弹层点「激活并息屏」确认一次设备管理授权即可（只申请强制锁屏权限，不依赖系统无障碍入口，也可改用无障碍「Amber 息屏服务」），未授权可降级为仅黑屏播放）与电视桌面入口；没有「所有文件访问」开关时进入受限模式（仍会直接遍历存储卷并合并系统媒体库，还可在「存储与扫描」里用系统文件夹选择器授权 U 盘目录、复制扫描诊断信息）。构建与使用见 [android/README.md](android/README.md)。

## 为什么是「琥珀」

本地音乐播放器很多，但大多停在「能响就行」。琥珀想补齐另外三件事：

1. **曲库归自己** —— 任意文件夹直接扫描，加密下载的 `.ncm` / `.kgm` / `.qmc` 也能直接入库、播放、导出；
2. **声音不将就** —— 15 种实时音效、10 段图形 EQ、Windows WASAPI 独占输出（bit-perfect）、采样率跟随，以及实时频谱 / 示波器 / VU 表；
3. **像常用软件一样顺手** —— 桌面歌词、任务栏歌词、精简模式、系统托盘、全局快捷键、皮肤与分区设置。

## 功能

| 模块 | 说明 |
| --- | --- |
| 曲库与扫描 | 多文件夹添加，自动扫描音频与内嵌标签 / 封面；专辑、艺人、歌曲、流派、最近播放、最常播放、已喜欢、歌单；增量重扫与曲库医生（5 类体检、修复预览与按批次回滚） |
| 播放 | 顺序 / 列表循环 / 单曲循环 / 随机；播放队列；拖动进度条；上一首 / 下一首；音量与静音；启动后恢复上次队列、曲目与播放位置（暂停等待） |
| 歌词 | 本地内嵌与同目录 `.lrc` / `.krc` 优先；按需在线查找（QQ 音乐、酷狗、网易云音乐、LRCLIB，默认关闭）；手动粘贴 / 导入歌词；桌面歌词独立透明悬浮窗，卡拉OK 逐字进度，可拖动、锁定鼠标穿透；Windows 任务栏歌词（酷狗式位置：任务栏应用图标左侧，卡拉OK单行同步，配色跟随任务栏深浅；宽度有上限，长歌词条内滚动，可按住拖动调整位置并记忆；悬停变上一首 / 播放暂停 / 下一首 / 喜欢按钮，右键菜单可开关桌面歌词、重置位置或关闭任务栏歌词） |
| 歌单 | 新建 / 重命名 / 删除；歌曲列表一键加入；导入导出 M3U8 / JSON / CSV；歌单只是索引，不移动文件 |
| 音效 | 15 种实时音效（3D 丽音、黑钻蝰蛇、HiFi 现场、演唱会、超重低音、黑胶唱片…），纯 Rust DSP，切换不重启曲目 |
| 均衡器 | 10 段图形 EQ（31 Hz – 16 kHz，±12 dB），8 个内置预设与自定义预设，与音效独立可叠加 |
| 输出后端 | 共享（rodio / 系统混音器）与 Windows WASAPI 独占（bit-perfect）；位深 16 / 24 / 32 自动匹配设备 |
| 采样率跟随 | 按曲目原始采样率重开输出流，不重采样；设备不支持时自动回退，并在界面如实标注是否重采样 |
| 高级可视化 | 64 段对数频谱（2048 点 FFT）+ 256 点过零触发示波器 + 立体声 RMS / 峰值 VU 表 |
| 加密音乐 | NCM / KGM / KWM / KGG / QMC / musicex 解密播放与解锁导出，自动补全标签与封面，不改源文件 |
| 标签编辑 | MusicTag 风格批量编辑器：标题 / 艺人 / 专辑 / 年份 / 曲目号 / 碟号 / 流派 / 歌词 / 封面，事务化写回 |
| 导出与转码 | 原样导出或转 MP3 / AAC(M4A) / FLAC / Opus / WAV；采样率、声道、音量倍数、EBU R128 响度归一化；Windows 与 macOS 均内置 FFmpeg |
| 界面与外观 | 无边框自绘标题栏、6 套皮肤、精简模式迷你播放条、系统托盘、全局快捷键、专业模式、减少动态效果 |
| 系统集成 | 单实例、打开方式注册（Windows）、文件关联、托盘控制、关闭到托盘、命令行打开音频文件 |

### 音质：独占输出与采样率跟随

- **独占输出**（Windows）：自实现 WASAPI Exclusive + 事件驱动，绕过系统混音器，按曲目原始采样率和位深直接送到默认设备。位深依次尝试 I16、I24（32 位容器左对齐）、F32、I32，取设备接受的第一个；缓冲按 100 → 150 → 200 → 80 → 50 → 40 → 20 → 10 → 5 ms 探测。
- **采样率跟随**：切歌或切换偏好时按曲目采样率重开输出流（44.1 / 48 / 88.2 / 96 / 176.4 / 192 kHz…），不重采样。独占被占用、设备不支持该格式或采样率时自动回退共享，再回退设备默认采样率，并在聆听页徽标、设置页与专业页如实标注（含「未重采样但设备位深不足」的说明）。
- **macOS / 其他平台**：使用 CoreAudio / 系统混音器共享输出；独占输出仅 Windows 有效。

### 高级可视化

聆听页操作栏的波形按钮打开面板：上半部 64 段 30 Hz – 16 kHz 对数频谱（Hann 窗 + radix-2 FFT，−72 – 0 dB，峰值保持回落），左下示波器（按上升沿过零触发对齐，稳定音符不逐帧跳动），右下 L / R 声道 VU 表（−60 – 0 dBFS，峰值保持线 + dB 读数）。数据由播放链路最前端的 `VisSource` 采样抽头，共享与独占输出均生效；跟随显示刷新率，约 60 fps。

## 授权与激活

桌面版支持离线授权，适合独立分发与离线激活：

- **免费版**永久可用：曲库、播放、本地歌词（内嵌 / 同目录 `.lrc` / `.krc` / 手动导入）与桌面歌词、音效、均衡器、可视化、歌单新建与管理、曲库医生（体检、明细与修复记录）、加密音频解码缓存与导入曲库。**不含**在线歌词、在线搜索专辑 / 艺人图片、音乐导出、歌单导入导出、曲库医生自动修复。
- **专业版**在激活后（或 7 天试用期内）解锁：**在线歌词**、**在线搜索专辑 / 艺人图片**（歌手照片）、**音乐导出**（音频转码与批量导出、加密音乐解锁导出）、**歌单导入与导出**、**批量标签编辑**、**曲库医生自动修复**（标签 / 封面 / 歌词先预览后写回，可按批次回滚）。
- 激活入口在「设置 → 授权激活」：显示本机机器码、试用剩余天数与激活状态，粘贴 `AMBER-…` 激活码即可离线校验
  （Ed25519 签名 + 有效期 + 可选设备绑定），不联网、不建服务器，激活码只保存在本机数据库；也支持点「从文件导入」选择
  LicenseStudio 生成的 `.lic` 许可文件（整份文件内容直接粘贴到输入框同样有效）。
- 7 天试用自首次启动起算，起始时间与最近使用时间除数据库外还在本机多处冗余保存（Windows：`%APPDATA%\Amber`、`%LOCALAPPDATA%\Amber`、用户目录隐藏文件与注册表 `HKCU\Software\Amber`，HMAC 签名），**删除数据库或数据目录不会重置试用**，系统时钟往回调也不会。
- 激活码由仓库外的私钥通过 `tools/amber-keygen` 签发，私钥不进仓库、不进安装包。

## 技术栈

| 层 | 选型 | 说明 |
| --- | --- | --- |
| 桌面壳 | Tauri 2 | Windows 用 WebView2，macOS 用 WKWebView，安装包小 |
| 核心引擎 | Rust（`crates/amber-core`） | 曲库扫描 / SQLite 索引、解码、播放、DSP、歌词、解锁、导出 |
| 音频输出 | rodio + cpal；自写 WASAPI 独占 | 共享走系统混音器，独占绕过混音器直通 |
| 解码 / 标签 | symphonia（rodio 后端）+ lofty | MP3 / FLAC / WAV / OGG / M4A / AAC / AIFF 等 |
| 数据库 | SQLite（`rusqlite`，bundled） | 单文件，WAL 模式，易备份 |
| 前端 | 零构建静态 HTML + CSS + ES Modules | Tauri 直接内嵌 `ui/`，无需 Node 构建 |
| 音效 / EQ | 纯 Rust 逐样本 `f64` 运算 | 双二阶滤波、混响、压缩、限幅、FMA 等 |
| 转码 | 内置 FFmpeg（Windows / macOS） | 无需用户另装 ffmpeg |
| 网络 | `reqwest`（rustls） | 仅在线歌词与歌手照片，默认关闭 |

## 环境要求

- **Rust stable**
- **Windows**：`x86_64-pc-windows-msvc` + Visual Studio Build Tools（含 C++ 桌面开发组件）+ Windows 10 SDK；Windows 10/11 的 WebView2 运行时（Win11 自带，Win10 多数已随 Edge 安装）
- **macOS**：Xcode Command Line Tools（`xcode-select --install`），系统自带 WKWebView
- 开发用的 E2E 脚本需要 Node 18+（仅调试用，构建不需要 Node）

## 开发

```powershell
# Windows（推荐用 scripts\cargo.bat，避免 Git Bash 自带的 link.exe 遮蔽 MSVC 链接器）
scripts\cargo.bat build -p amber          # 编译桌面应用（debug，产物 target\debug\amber.exe）
scripts\cargo.bat run -p amber            # 以 debug 模式启动应用
scripts\cargo.bat test -p amber-core      # 核心单元测试
```

```bash
# macOS（cargo 可直接使用）
cargo build -p amber
cargo run -p amber
cargo test -p amber-core
```

前端是 `ui/` 下的静态文件，由 Tauri 内嵌；修改前端后重启应用即可，不需要打包工具。调试脚本 `scripts/e2e.js` 与 `scripts/cdp.js` 需要以远程调试端口启动应用（见 `README` 历史说明或 `scripts/e2e.js` 头部）。

## 构建

```powershell
# Windows：生成 exe 与安装包（NSIS / MSI），需要先安装 Tauri CLI
cargo install tauri-cli --version "^2"
cargo tauri build
```

```bash
# macOS：通用二进制 + dmg
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo tauri build --target universal-apple-darwin
```

仓库内的 `.github/workflows/release.yml` 会在 push `v*` tag 或手动触发时，用 GitHub 的 Windows / macOS runner 并行构建：
**Windows**（NSIS 安装包、MSI、便携 exe）与 **macOS Universal dmg**（Intel + Apple Silicon 通用，ad-hoc 重签名并重新打包 dmg），并自动上传到对应 Release；Release 不存在时会自动创建。也可以在 GitHub Actions 页面选择「发布构建」→ Run workflow，填写要上传的 tag。

产物位置（仓库根目录 target，因为 Amber 是 Cargo workspace）：

- Windows 可执行文件：`target/release/amber.exe`
- Windows 安装包：`target/release/bundle/nsis/`、`target/release/bundle/msi/`
- macOS 通用包：`target/universal-apple-darwin/release/bundle/dmg/Amber_<版本>_universal.dmg`
- 开发模式产物 `target/debug/amber.exe` 需要调试环境，**不能直接双击**；独立运行请用 release 产物或安装包。

## 数据位置

应用数据目录：

```
Windows  %APPDATA%\app.amber.player\
macOS    ~/Library/Application Support/app.amber.player/
```

| 路径 | 用途 |
| --- | --- |
| `amber.db` | 曲库索引、歌单、播放历史、设置（WAL 模式，运行中有 `.db-wal` / `.db-shm` 伴生文件） |
| `covers/` | 封面缓存 |
| `decoded/` | 加密音频解密后的明文缓存（可清空，源文件不动） |
| `unlock_ekeys.json` | QQ 音乐 eKey 短期缓存（约 22 小时过期） |
| `bin/ffmpeg` / `bin/ffmpeg.exe` | 内置 FFmpeg 释放位置（Windows 为 `ffmpeg.exe`，macOS 为 `ffmpeg`） |
| `startup.log` | 启动诊断日志（超过 256 KB 自动重建） |

备份时请先退出应用，再整体拷走 `amber.db` 与需要的缓存目录。删除整个数据目录即可完全重置，不会影响你的音频文件。

主要数据表：`scan_roots`（音乐文件夹）、`tracks`（曲目）、`favorites`、`playlists` / `playlist_items` / `playlist_pending`、`play_history`、`track_stats`、`settings`、`lyrics_cache`、`artist_images`。

## 目录结构

```
Amber/
├── crates/amber-core/            与界面无关的核心引擎
│   ├── src/player.rs             播放线程、共享 / 独占输出调度、队列、会话恢复
│   ├── src/exclusive.rs          WASAPI 独占输出（仅 Windows）
│   ├── src/vis.rs                VisSource 采样抽头、FFT 与可视化帧
│   ├── src/effects.rs / eq.rs    15 种音效与 10 段均衡器 DSP
│   ├── src/audio_export.rs       导出与转码、内置 FFmpeg 释放
│   ├── src/unlock/               加密音频解密（NCM / KGM / KGG / KWM / QMC / musicex）
│   ├── src/license.rs            离线授权：激活码校验、试用期、机器码与功能门禁
│   └── examples/                 开发探针（含独占输出设备探针 excl_probe）
├── src-tauri/                    桌面壳
│   ├── src/lib.rs                Tauri 命令、托盘、窗口、会话持久化
│   ├── src/shell_integration.rs  打开方式注册（Windows）
│   ├── vendor/ffmpeg/            内置 FFmpeg（Windows exe + macOS 双架构）及许可证说明
│   ├── icons/                    应用图标与 macOS icns
│   └── tauri.conf.json           窗口、权限与打包配置
├── ui/                           零构建静态前端（HTML / CSS / ES Modules）
├── android/                      Android 车机 / 电视版（Kotlin + Compose + Media3，仅歌单播放）
├── tools/amber-keygen/           签发激活码的 CLI（私钥放仓库外，勿随安装包分发）
├── scripts/                      图标生成、测试样本、E2E 与调试脚本
├── docs/USAGE.md                 使用说明（面向使用者）
└── .github/workflows/release.yml Windows / macOS 发布构建与 Release 上传
```

## 内置 FFmpeg（Windows / macOS 转码）

导出 MP3 / AAC(M4A) / FLAC / Opus / WAV 时 Windows 与 macOS 版**都不需要自己安装 ffmpeg**：

- Windows 版 `amber.exe` 内嵌仅音频的精简 FFmpeg 7.1（约 3.6 MB，静态链接、无 GPL 组件），首次启动释放到 `%APPDATA%\app.amber.player\bin\ffmpeg.exe`，按 SHA-256 标记更新。
- macOS 版按架构各内嵌一份同一配置的 FFmpeg（`vendor/ffmpeg/macos/arm64/ffmpeg` 与 `x86_64/ffmpeg`；通用包两个架构切片各带自己的一份），首次启动释放到 `~/Library/Application Support/app.amber.player/bin/ffmpeg` 并赋予可执行权限；源码见 `scripts/build_bundled_ffmpeg_macos.sh`，CI 工作流 `.github/workflows/ffmpeg-macos.yml` 可重建。
- 查找顺序：自定义路径 → 环境变量 `AMBER_FFMPEG` → 程序旁 `ffmpeg(.exe)` / `ffmpeg\bin` / `bin` → 内置版本 → `PATH`。
- 内置版可读 MP3 / FLAC / WAV / Ogg / M4A·MP4 / AAC / AIFF / APE / WavPack / DSF / MKA / WMA，输出 MP3（CBR/VBR）、AAC、FLAC、Opus、WAV，并支持 `volume`、`loudnorm` 滤镜。
- 来源与许可证：FFmpeg 7.1（LGPL-2.1-or-later）+ LAME 3.100（LGPL）+ Opus 1.5.2（BSD）+ zlib；说明见 `src-tauri/vendor/ffmpeg/README.md`。

## 加密音频（NCM / KGM / KWM / KGG / QMC / musicex）

可以直接把常见音乐客户端下载的加密音频放进曲库扫描、播放、读标签 / 封面、导出，**源文件只读、永不修改、不上传**：

| 容器 | 扩展名（示例） | 说明 |
| --- | --- | --- |
| 网易云 NCM | `.ncm` | 容器内含标题 / 艺人 / 专辑 / 封面与密钥；明文标签缺失时用容器信息回填 |
| 酷狗 KGM v3 | `.kgm` `.kgma` `.vpr` | 密钥内嵌在文件头，无需安装酷狗 |
| 酷狗 KGG v5 | `.kgg` | 读取酷狗数据库 `KGMusicV3.db` 的 `ShareFileItems`（只在内存中解密；Windows 自动查找 `%APPDATA%\KuGou8\KGMusicV3.db`，macOS 或其他位置在解锁页点「选择 KGMusicV3.db…」指定，也可用 `AMBER_KUGOU_DB` 指定路径） |
| 酷我 KWM | `.kwm` | 文件头内嵌 128 位密钥 |
| QQ 音乐 QMC | `.qmc*` `.qflac` `.tkm` `.bkc*` `.mmp4` `.mflac*` `.mgg*` 等 | QMC v1 静态表；QMC v2 支持 QTag / STag / 文件尾 eKey 与 TEA 派生 |
| QQ 音乐 musicex | `.mflac*` `.mgg*` `.mmp4` 等新版 | 自动从本机已登录的 QQ 音乐客户端获取 eKey（仅 Windows；macOS 在解锁页手动填写该文件的 eKey） |

工作方式：

- **自动识别**：扫描时把加密文件当作音频候选，流式解码到 `decoded\<key>.<ext>`（临时文件写完后原子改名），再读取标签、时长、封面与内嵌歌词；无法解码的文件不建条目并给出原因。
- **自动补全**：解码时补全缺失的标题 / 艺人 / 专辑 / 曲目号并嵌入封面（NCM 内置元数据、酷狗数据库自定义标签与本地封面缓存、QQ 音乐按 `media_mid` 查封面与曲序等）；缓存键随标注规则升级，旧缓存自动重建。
- **按需解析**：播放、队列、歌词、导出都按需解析明文路径；清空缓存后再次使用自动重新解码；同目录 `.lrc` / `.krc` 仍从源文件旁查找。
- **解锁 / 导出页**：侧栏「工具 → 加密音乐解锁」可添加文件或文件夹（递归，最多 3000 个）或拖入窗口，逐个 / 批量「解锁并导出」（原样保留 / 转 MP3 320 kbps / FLAC / WAV，重名自动追加序号）或「导入曲库」。页面顶部显示缓存占用、QQ 音乐密钥与酷狗数据库状态；酷狗数据库可直接点「选择 KGMusicV3.db…」指定（macOS 必需），QQ 音乐密钥卡片在 macOS 会显示「手动」并提示在「手动 eKey（可选）」填写该文件的 eKey。

### musicex 的 eKey 自动获取（QQ 音乐，仅 Windows）

1. 从 `%APPDATA%\Tencent\QQMusic\QQMusicServiceConfig.ini` 读取已登录账号 UIN；
2. 从正在运行的 `QQMusic.exe` 进程内存（或本地 Cookie 文件）读取短期登录票据 `authst`；
3. 调用 QQ 音乐的 `GetEVkey` 按资源换 eKey，再按 QMC v2 派生解密；
4. eKey 缓存在 `%APPDATA%\app.amber.player\unlock_ekeys.json`（约 22 小时过期自动清理）。

前提：Windows 上安装并登录 QQ 音乐桌面版，解锁时保持 `QQMusic.exe` 运行且与琥珀相同权限级别。登录票据只在内存中、仅发给 QQ 音乐自己的接口，不写日志、不写数据库，音频不上传。eKey 来源优先级：环境变量 `AMBER_QQ_EKEY` → 本地缓存 → 自动获取；也可在解锁页手动填写。

macOS 上无法自动读取：解锁页的「QQ 音乐密钥」卡片会显示「手动」并提示在「手动 eKey（可选）」填写要解密那个文件的 eKey（每首歌的 eKey 不同，一次解密一首；留空时只能解密文件内自带 eKey 的 QMC / QTag 文件）。

## 设计约束

- 源文件只读（例外：用户在「标签编辑」中确认保存的标签写回，以及「曲库医生」中确认应用的修复写回；医生修复还会在音频同目录新建同名 `.lrc` 歌词文件，可随批次回滚删除）；永不删除用户音频；写回事务化、按批次记录回滚点。加密音频只在本机解密到应用数据目录缓存，不修改源文件，不把密钥或音频发送到任何地方。
- 离线优先、零遥测；联网只由用户动作或显式开启的开关触发（在线歌词默认关，首次开启需确认；歌手照片可关闭）。
- 视觉：默认皮肤暖黑 `#1A1412` / 琥珀橙 `#E8A33D` / 米白 `#F2E9DE`，其余 5 套皮肤只覆盖同一组 CSS 变量；新增配色不得在样式表里写死颜色。

## 路线图

- [x] WASAPI 独占输出（bit-perfect）
- [x] 采样率跟随与重采样如实标注
- [x] 实时频谱 / 示波器 / VU 表
- [x] 10 段图形均衡器与自定义预设
- [x] 恢复上次播放会话
- [ ] ASIO 输出
- [ ] 卷积 / 房间校正
- [ ] DSD / DoP 直通
- [ ] macOS 系统级输出控制（独占 / 采样率切换）
