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

启动应用后在「设置 → 常规设置 → 曲库与文件夹」添加 `scripts/samples/library` 并扫描即可。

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

## 内置 ffmpeg（音频导出转码）

导出 MP3 / AAC(M4A) / FLAC / Opus / WAV 时**不需要自己安装 ffmpeg**：

- Windows 版 `amber.exe` 内嵌了一个仅音频的精简 FFmpeg 7.1（约 3.6 MB，静态链接、无 GPL 组件、只依赖系统 DLL），首次启动时释放到 `%APPDATA%\app.amber.player\bin\ffmpeg.exe`，之后直接复用（按内嵌内容的 SHA-256 标记更新）。
- 探测顺序：设置里的自定义路径 → 环境变量 `AMBER_FFMPEG` → 程序目录旁的 `ffmpeg.exe` / `ffmpeg\bin` / `bin` → **内置版本** → `PATH`。在导出向导的“转码导出”面板里会显示“内置 ffmpeg 已就绪（无需安装）”，也可以点“自定义…”指定自己的 ffmpeg 覆盖内置版本。
- 内置版支持读取 MP3 / FLAC / WAV / Ogg(Vorbis·Opus·FLAC) / M4A·MP4(AAC·ALAC) / AAC / AIFF / APE / WavPack / DSF / MKA / WMA；输出 MP3（CBR/VBR）、AAC、FLAC、Opus、WAV（含标签与内嵌封面）；内置 `volume`、`loudnorm` 滤镜用于导出时的音量倍数与响度归一化。
- 导出向导「转码设置」还支持：采样率（保持源 / 44.1k / 48k / 88.2k / 96k / 176.4k / 192k）、声道数（与源一致 / 单声道 / 立体声）、音量倍数（1–400%）、自动统一音量（EBU R128 响度归一化，目标音量 50–100，90 ≈ −14 LUFS，近似值）；另有按曲目编辑的「音乐文件信息」（标题 / 艺术家 / 专辑 / 年份 / 流派，留空沿用原标签，可「应用到全部」，仅转码导出生效）。
- 来源与许可证：FFmpeg 7.1（LGPL-2.1-or-later）+ LAME 3.100（LGPL）+ Opus 1.5.2（BSD）+ zlib；文件与说明见 `src-tauri/vendor/ffmpeg/`，重新构建脚本见 `scripts/build_bundled_ffmpeg.sh`。
- macOS / Linux 构建未内嵌二进制，仍按上述顺序查找系统或自定义的 ffmpeg。

## 加密音频（NCM / KGM / KWM / KGG / QMC / musicex）

可以直接把常见音乐客户端下载的加密音频放进曲库扫描、播放、读标签/封面、导出，**源文件只读、永不修改、不上传**：

| 容器 | 扩展名（示例） | 说明 |
| --- | --- | --- |
| 网易云 NCM | `.ncm` | 容器内含标题 / 艺人 / 专辑 / 封面与密钥；明文标签缺失时用容器信息回填。 |
| 酷狗 KGM v3 | `.kgm` `.kgma` `.vpr` | 密钥内嵌在文件头，无需安装酷狗。 |
| 酷狗 KGG v5 | `.kgg` | 密钥不随文件分发：自动读取本机酷狗数据库 `%APPDATA%\KuGou8\KGMusicV3.db` 查 `ShareFileItems`（数据库只在内存中解密，不落盘；也可用环境变量 `AMBER_KUGOU_DB` 指定数据库路径）。未检测到会明确提示。 |
| 酷我 KWM | `.kwm` | 文件头内嵌 128 位密钥。 |
| QQ 音乐 QMC | `.qmc*` `.qflac` `.tkm` `.bkc*` `.mmp4` `.mflac*` `.mgg*` `.666c6163` 等 | QMC v1 静态表；QMC v2 支持 QTag 尾包、`STag` 头（内嵌 eKey）、文件尾部原始 eKey 与 `QQMusic EncV2` TEA 密钥派生。 |
| QQ 音乐 musicex | `.mflac*` `.mgg*` `.mmp4` 等新版下载 | 文件尾只有 192 字节 `musicex` 标签（歌名 ID、media mid、资源文件名），不含 eKey：解锁时自动从本机已登录的 QQ 音乐客户端获取 eKey（见下）。 |

工作方式：

- **加入音乐文件夹后自动识别**：扫描时把加密文件当作音频候选，自动解码出明文副本缓存，再从明文读取标签、时长、封面与内嵌歌词。`tracks.path` 仍是源文件路径，`tracks.play_path` 指向解码缓存，`tracks.src_kind` 记录容器类型；无法解码的文件不建条目，并在扫描 HUD / 提示中列出原因。
- 解密由 `crates/amber-core/src/unlock/` 流式完成，明文写入 `%APPDATA%\app.amber.player\decoded\<key>.<ext>`（临时文件写完后原子改名，失败不留半成品；key 由源路径 + 大小 + mtime + 类型 + 缓存版本哈希得到）。
- **自动补全标签与封面**：解码缓存时会补全缺失的标题 / 艺人 / 专辑 / 轨道号并嵌入封面——NCM 使用容器内置元数据与封面帧；KGG / KGM 从酷狗数据库（`ShareFileItems`、`LocalFile`、`PlayQueueAssistItem_0`、`CompletionSongInfos`）还原 `EXTEND`（`ALBUMID` / `AUTHORID` / `MIXSONGID` / `ehash` / `fhash`）、`KGHASH`、`TRACK`、`QUALITY` 等酷狗自定义 Vorbis 注释，封面优先用数据库封面地址或 `%APPDATA%\KuGou8\ImagesCache\AlbumImg` 本地缓存；QQ 音乐 musicex / MFLAC / MGG 按 `media_mid` 查专辑封面与 `index_album` / `index_cd` 曲目序号；酷我 KWM 等其余格式按标题 + 艺人搜索匹配封面与曲目序号。酷狗旧式 `TRACK` / `DISC` 会同时写成标准的 `TRACKNUMBER` / `DISCNUMBER`，封面统一规范为 Front Cover，并按 `STREAMINFO / SEEKTABLE / PICTURE / VORBIS_COMMENT / PADDING` 的标准顺序排布元数据块（封面紧跟在文件头前部，放在 `VORBIS_COMMENT` 与 8 KiB `PADDING` 之前），资源管理器、Windows 媒体播放器等可直接显示轨道号与封面。无网络或匹配失败时静默跳过，不影响解码；缓存键版本会随标注规则升级，旧缓存自动失效重建。
- 播放、队列、歌词、导出都按需解析明文路径：清空缓存后再次播放/扫描/导出会自动重新解码；内嵌歌词读明文，同目录 `.lrc` / `.krc` 仍从源文件旁边查找。
- 导出音频时，「原样导出」输出解码后的明文音频（例如 `.ncm` 导出为 `.mp3` / `.flac`，扩展名取自明文容器），「转码导出」同样基于解码结果；预览和曲目信息会标注加密来源（如 `网易云 NCM · 已解码`）。
- 设置页「加密音频解码」卡片显示缓存文件数 / 占用空间 / 目录，可打开缓存目录或一键清空（不删源文件，也不删曲库记录），并可跳转到独立的解锁页。
- 「打开方式」注册与命令行参数同样支持加密扩展名（见下节），无法解码时会把具体原因返回给界面提示。

### musicex 的 eKey 自动获取（QQ 音乐）

新版 QQ 音乐客户端下载的 `.mflac` / `.mgg` 等文件使用 `musicex` 尾包，密钥不在文件内，必须向 QQ 音乐的 `music.vkey.GetEVkey` 接口按资源换取 eKey。琥珀在**本机**完成以下步骤：

1. 从 `%APPDATA%\Tencent\QQMusic\QQMusicServiceConfig.ini` 读取已登录的账号 UIN；
2. 从正在运行的 `QQMusic.exe` 进程内存（或本地 Cookie 文件，若存在）读取短期登录票据 `authst`；
3. 以解析出的 media mid / 资源文件名调用 QQ 音乐的 `GetEVkey` 获取该文件的 eKey，再按 QMC v2 派生解密；
4. 成功获取的 eKey 缓存在 `%APPDATA%\app.amber.player\unlock_ekeys.json`（带过期时间，约 22 小时；过期自动清理）。

前提：Windows 上安装并登录 QQ 音乐桌面版，解锁时保持 `QQMusic.exe` 运行且与琥珀使用相同的权限级别。登录票据只保存在内存中，仅发送给 QQ 音乐自己的接口，不写日志、不写数据库；音频文件不会上传。eKey 来源优先级：环境变量 `AMBER_QQ_EKEY`（手动指定）→ 本地 eKey 缓存 → 自动获取；也可以在解锁页下方手动填写 eKey。

### 加密音乐解锁 / 导出页

侧栏「工具 → 加密音乐解锁」是独立的解锁导出页面（不依赖曲库）：

- 添加文件 / 文件夹（递归查找，最多 3000 个）或直接把文件、文件夹拖进窗口；列表显示每个文件的来源类型、大小与解码/导出/导入状态，可按「加密音乐 / 全部音频」筛选。
- 支持逐个或批量（勾选）操作：**解锁并导出**、**导入曲库**。
- 导出可选「原样保留」（输出解码后的明文，保留真实格式 FLAC / MP3 / OGG 等）、「转为 MP3」（内置 ffmpeg 320 kbps）、「转为 FLAC」（无损转码，保留封面与标签）或「转为 WAV」（无损未压缩 PCM，按源位深输出 16 / 24 bit，不含封面；本身已是目标格式时直接复制）；输出目录默认与源文件相同，也可另选目录；**同名文件不覆盖**，自动追加 ` (1)` 等序号。
- 页面顶部显示解码缓存（文件数 / 体积 / 目录，可打开或清空）、本机 QQ 音乐密钥状态（musicex / STag 是否可自动获取）和酷狗数据库状态（KGG 是否可解码）；下方可填写可选的手动 eKey。
- 导出与导入结果逐条列出成功/失败原因；导入成功后可直接播放刚导入的歌曲。

## 酷狗式顶栏与无边框窗口

- 主窗口使用无边框（`decorations: false`）与自绘标题栏，不再出现系统白色标题条：左侧是琥珀 Logo 与「琥珀音乐」品牌块（宽度与侧栏对齐，背景略亮）；中间依次是后退 / 前进 / 刷新与全局搜索框（回车跳转歌曲页并按关键字筛选，`Ctrl+F` 聚焦，`Esc` 清空或失焦）；右侧是精简模式、专业模式按钮，以及最小化 / 最大化（还原）/ 关闭按钮；关闭按钮悬停为红色，默认按下后最小化到系统托盘（可在设置中改为直接退出）。
- 标题栏空白处可按住拖动窗口，双击切换最大化 / 还原；最大化图标随窗口状态自动切换。窗口仍可从边缘拖拽调整大小，最小尺寸 1024×680。
- 标题栏下方是酷狗式横向频道标签：聆听、专辑、艺人、歌曲、流派、最近播放、最常播放、已喜欢、我的歌单，当前频道为琥珀色文字加底部高亮条；标签行右侧的小胶囊显示当前页面的统计或说明（工具页显示页面标题与说明）。侧栏继续保留完整曲库 / 歌单 / 工具入口与输出设备状态。

## 系统托盘（通知区域）

- 应用运行时在任务栏右侧通知区域显示琥珀图标（与应用图标一致）。**左键单击**托盘图标恢复并激活主窗口（从隐藏、最小化或精简模式恢复）。
- **右键单击**打开托盘菜单：显示主窗口 / 播放·暂停（标签随播放状态切换）/ 上一首 / 下一首 / 精简模式·退出精简模式（标签随模式切换）/ 桌面歌词·关闭桌面歌词 / 退出琥珀。「退出琥珀」会先停止播放、移除托盘图标再真正退出。
- 托盘悬停提示跟随当前曲目：播放时显示「琥珀音乐 - 歌名 - 歌手」，暂停时显示「琥珀音乐（已暂停）- 歌名 - 歌手」，停止时为「琥珀音乐 · 本地音乐播放器」。
- 默认「关闭窗口时最小化到托盘」（与酷狗一致）：点击标题栏关闭按钮只隐藏窗口，音乐继续播放；可在「设置 → 常规设置 → 播放与外观 → 系统托盘与关闭按钮」关闭，关闭后点关闭按钮直接退出应用。设置持久化为 `close_to_tray`（默认开启）。

## 底部工具坞与分区设置页

- 侧栏底部不再放设置入口：**设置 / 皮肤 / 桌面歌词 / 精简模式** 四个按钮放在左下角与播放栏同一行的「底部工具坞」里（酷狗式底部功能区），设置按钮当前页面高亮。
- 设置页改为分区标签页：**常规设置 / 皮肤 / 桌面歌词 / 快捷键 / 歌词与联网 / 关于**，切换分区不丢滚动位置。
- 整套图标（`ui/icons.js`）统一为 24px 网格、1.8 描边的圆角线条风格，品牌宝石 `GEM_SVG` 重绘为刻面宝石；播放控制保留实心符号。

## 皮肤

- 六套皮肤：**琥珀暖金**（默认）、**午夜蓝调**、**松林晨雾**、**极客荧光**、**夜樱绯红**、**石墨银灰**。全部通过 CSS 变量 token（`--amber-rgb` / `--text-rgb` / `--grad-a..c` / `--btn-a..b` / `--ink` / `--side-*` / `--card-*` / `--pop-*` / `--playbar-bg` 等）覆盖 `body[data-skin="…"]`，不再有硬编码配色。
- 入口：底部工具坞的调色盘按钮弹出皮肤面板（可连续点击预览，Esc / 关闭按钮收起）；或「设置 → 皮肤」。选择会持久化为 `skin`，重启后保留，并同步推送给桌面歌词的悬浮工具条。

## 桌面歌词

- 独立透明悬浮窗（`ui/lyrics.html` + `ui/dlyrics.js`，label `desktop-lyrics`）：无边框、置顶、不占任务栏、背景透明；**卡拉OK 逐字进度**（主窗口每 ~380ms 推进一次状态，歌词窗口用 rAF 本地插值时间轴，按行时间切分进度）、当前行 + 下一行双行显示。
- 鼠标悬浮到歌词条上会出现工具条：锁定（立即开启鼠标穿透并同步到设置）、上一首、播放 / 暂停、下一首、关闭（只隐藏窗口）。按住歌词条空白处即可拖动，位置按逻辑坐标持久化（`dlyrics_x` / `dlyrics_y`），重启后回到原处。
- 设置页「桌面歌词」：显示开关、锁定（鼠标穿透）、行数（双行 / 单行）、对齐（居中 / 左 / 右）、字体（8 种）与字号（24–64）、已播放 / 未播放字色、边框、粗体、文字透明度滑杆、实时预览、窗口位置回到屏幕底部居中、恢复默认。全部样式项持久化在 `dlyrics_*` 设置里。
- 窗口在应用启动时预先以隐藏状态创建好，显示 / 隐藏即时完成；托盘菜单与全局快捷键都可切换。窗口被外部销毁时会自动重建。

## 全局快捷键

- 基于 `tauri-plugin-global-shortcut`，原生侧处理动作，主窗口隐藏在托盘时也生效。可配置动作：播放 / 暂停、上一首、下一首、增大音量、减小音量、添加喜欢、显示 / 隐藏音乐界面、显示 / 隐藏桌面歌词。
- 默认组合（避开了常见输入法占用的 Ctrl+Alt+ 组合）：`Ctrl+Alt+Shift+Space` 播放 / 暂停、`Ctrl+Alt+Shift+← / →` 上一首 / 下一首、`Ctrl+Alt+Shift+↑ / ↓` 音量、`Ctrl+Alt+Shift+V` 喜欢、`Ctrl+Alt+Shift+Q` 显示 / 隐藏界面、`Ctrl+Alt+Shift+W` 桌面歌词。配置持久化为 `shortcuts_config`（JSON），总开关 `shortcuts_enabled`。
- 「设置 → 快捷键」：点击快捷键框后直接按下新组合（必须含 Ctrl / Alt / Super 之一，或 F1–F12 功能键；Esc 取消，录制期间临时释放已注册热键避免误触发），逐行显示「正常 / 冲突（与系统或其他程序占用）/ 未启用」，重复绑定会同时标记冲突；支持一键恢复默认。播放器窗口内的空格、方向键、`Ctrl+←/→` 等本地按键不受影响。

## 标签编辑（MusicTag 风格）

侧栏「工具 → 标签编辑」是批量读写音频文件内嵌标签的编辑器（参考 MusicTag 的布局）：

- 添加文件 / 文件夹（递归查找普通音频，也支持直接拖进窗口）；加密容器（NCM / KGM / KWW 等）不直接改写，需先在「加密音乐解锁」导出。列表列出文件名与目录、标签格式（ID3v2 / Vorbis Comment / MP4 ilst / APE …）、标题、艺术家、专辑、专辑艺术家、年份、音轨号、碟号、时长与保存状态，可按关键字筛选。
- 左侧是可编辑字段：标题、艺术家、专辑、年份、音轨号、碟号、风格、专辑艺术家、作曲家、作词家、注释、歌词（支持 LRC 时间轴，写入 ID3v2 USLT / Vorbis LYRICS / MP4 ©lyr 等对应字段）以及封面预览（更换 / 移除封面，支持 JPG / PNG / WebP / GIF / BMP）。
- 支持多选批量编辑：勾选多个文件或 Ctrl 点选后，左侧显示公共值；值不同的字段显示「多个值，输入以统一」，输入即应用到全部所选文件。封面改动同样作用于全部所选文件。
- 点击「保存更改」（或 Ctrl+S）才写回磁盘：逐文件独立写入并校验数字字段（年份需为 4 位数字、音轨号/碟号需为数字），失败的文件保留未保存状态并显示原因，不影响其他文件；写入成功后自动刷新曲库索引（专辑 / 艺人 / 搜索立即更新）以及封面缓存。
- 全程只在内存中保留待保存修改；「撤销更改」丢弃未保存内容，「移除所选 / 清空列表」只影响列表，不删除磁盘文件。

## 精简模式（酷狗式迷你播放条）

- 点顶栏的「精简模式」按钮，或按 `Ctrl+M`，主窗口会缩成一个 380×76 的置顶悬浮条：左侧封面，中间「歌名 - 歌手」与当前歌词，右侧喜欢 / 播放队列；底部细线显示进度。鼠标悬停时右侧会出现还原按钮，双击空白处或按 `Esc` 也可返回完整界面（再按 `Ctrl+M` 切换）。
- 点悬浮条上的队列按钮展开 380×552 的播放队列面板：列表显示序号、喜欢、歌名 - 歌手与时长（当前曲目高亮），底部是进度条与循环模式 / 静音 / 上一首 / 播放暂停 / 下一首 / 喜欢 / 收起队列；左上角箭头收起，右上角「全屏」直接回到完整界面。
- 悬浮条和队列面板均可按住空白区域拖动；退出精简模式会恢复原来的窗口大小、位置与最大化状态。

## 音效（播放实时渲染）

播放条右侧、聆听页操作栏的波形按钮都可以打开「音效」面板（与酷狗蝰蛇音效面板类似的 5 列卡片网格，点击卡片立即生效，Esc 或点遮罩关闭）：

- **原声**：关闭全部处理，输出与解码结果逐样本一致（零音染）。
- 支持 15 种音效：**3D丽音Plus、黑钻蝰蛇、3D丽音、环绕丽音、HiFi现场、演唱会、声乐古风、纯净人声、5.1全景、3D旋转、3D环绕、空间音效、超重低音、黑胶唱片、虚拟环境**（多声道类卡片带「多声道」角标；本地播放器不设会员锁，全部可用）。
- 每种音效由同一套 DSP 信号链按预设组合而成：多段双二阶均衡（低架 / 峰值 / 高架 / 高通 / 低通）、低频谐波激励、Mid/Side 立体声展宽、旋转声像与调制延迟、空间交叉延迟抽头、Freeverb 风格厅堂混响、压缩器、黑胶抖晃 / 饱和 / 爆豆与底噪、输出增益与峰值限幅。全部为纯 Rust 逐样本 `f64` 运算，按解码源采样率（44.1k–192k）缩放延迟与滤波参数。
- 在解码器与输出混音器之间插入 `rodio::Source` 适配器：始终输出立体声，切换音效只是改一个原子 id、下一帧就按新预设处理，**不会重启当前曲目**，进度与切歌不受影响；拖动进度条（seek）会清空延迟 / 混响状态避免旧尾音残留。
- 当前音效显示在播放条按钮（琥珀色圆点）、聆听页标签（「音效 · 名称」）；选择结果持久化到设置 `sound_effect`，重启后恢复。音效只作用于播放，不影响任何导出 / 转码结果。

## 打开方式与命令行（Windows）

- 启动 `amber.exe` 时会自动把琥珀注册到当前用户的“打开方式”列表（写入 `HKCU\Software\Classes\Applications\amber.exe`、`Amber.AudioFile` 以及 `RegisteredApplications\Amber`），**不会修改你现有的默认播放器**；换位置或更新版本后再次启动会自动更新注册的路径。
- 支持在资源管理器里右键音频文件（`.mp3 .flac .wav .wave .ogg .oga .m4a .mp4 .aac .aiff .aif`，以及 `.ncm .kgm .kgma .vpr .kwm .kgg .qmc* .qflac .mflac* .mgg*` 等加密格式）→“打开方式”→ **琥珀 Amber**；也可以在系统“默认应用”里把琥珀设为默认播放器。
- “设置 → 常规设置 → 打开方式”可以查看注册状态、重新注册、移除注册，或打开系统的默认应用设置页。
- 命令行 / 双击：`amber.exe <音频文件…>` 会直接播放该文件（不在曲库里的文件会即时入库）；琥珀已经在运行时，再次打开文件会交给已运行的窗口播放并激活窗口（单实例），不会再启动一个副本。
- 打包配置 `bundle.fileAssociations` 声明了同一组扩展名；macOS / Linux 由安装包负责注册，应用内自动注册目前仅支持 Windows。

## 数据位置

- Windows: `%APPDATA%\app.amber.player\`（`amber.db` 曲库索引 + `covers\` 封面缓存 + `decoded\` 加密音频明文缓存 + `unlock_ekeys.json` QQ 音乐 eKey 缓存 + `bin\ffmpeg.exe` 内置转码引擎）
- macOS: `~/Library/Application Support/app.amber.player/`
- 删除这两个目录即可完全重置（内置 ffmpeg 会在下次启动时自动重新释放）；不会动你的音频文件。

## 设计约束
- 源文件只读（唯一例外是用户在「标签编辑」中确认保存的标签写回）；永不删除用户音频；写回必须事务化。加密音频只在本机解密到应用数据目录的缓存，不修改源文件，不把密钥或音频发送到任何地方（KGG 的酷狗数据库也只在本机内存中读取）。
- 离线优先、零遥测；联网只由用户动作或显式开启的开关触发（在线歌词默认关，首次开启需确认）。
- 视觉：默认皮肤为暖黑 #1A1412 / 琥珀橙 #E8A33D / 米白 #F2E9DE，其余 5 套皮肤只覆盖同一组 CSS 变量；新增配色不得在样式表里写死颜色。
