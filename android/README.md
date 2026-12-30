# 琥珀 · Amber 车机 / 电视版（Android）

面向车载横屏、智能电视与投影的轻量播放器：**只做歌单播放**。曲库扫描、歌单导入导出、自建歌单、后台播放、熄火恢复会话、音效与皮肤；**免费版 / 专业版 / 7 天试用与 Windows 桌面版对齐**，使用同一套 `AMBER-…` 激活码。不包含桌面版的标签编辑、转码导出、歌词、10 段图形均衡器、可视化和加密格式解锁。

- 应用 ID：`app.amber.car`
- 最低系统：Android 8.0（API 26），目标 API 35（当前版本 0.2.3）
- 技术栈：Kotlin + Jetpack Compose（Material 3）+ AndroidX Media3（ExoPlayer + MediaSession）
- 适配设备：安卓车机、手机 / 平板、Android TV（海信电视、投影仪、Google TV 等）

## 功能范围

| 模块 | 说明 |
| --- | --- |
| 曲库扫描 | 扫描本机存储与 U 盘 / SD 卡（所有存储卷）：StorageManager 卷列表 + `/proc/mounts` 挂载表 + 常见车机挂载点（`/mnt/usb_storage`、`/mnt/usbhost*`、`/mnt/udisk*`、`/storage/XXXX-XXXX` 等）+ `/storage`、`/mnt` 子目录探测；再用 MediaStore 音乐库兜底合并，识别 `mp3 / flac / wav / m4a / aac / ogg / opus`；空曲库时在页面显示本次实际检查过的存储位置，便于排查 U 盘挂载 |
| U 盘歌单 | 自动发现存储中的 `.m3u` / `.m3u8`，兼容桌面版琥珀导出的歌单（`#EXTM3U`、`#PLAYLIST`、`#EXTINF`、相对路径）；找不到文件的条目自动跳过并显示「缺失 N 首」 |
| 歌单导入（专业版） | 侧栏「导入歌单」通过系统文件选择器选 `.m3u` / `.m3u8`，复制到应用私有目录并解析；免费版入口显示「专业版」并跳转授权页 |
| 歌单导出（专业版） | 歌单详情「导出歌单」保存为 `.m3u8`（与桌面版互通，绝对路径 + `#EXTINF`）；免费版入口显示「专业版」并跳转授权页 |
| 授权 / 版本 | 与 Windows 桌面版同一套离线激活码（`AMBER-` 前缀、同公钥同签名上下文，Ed25519 验签在端内完成，不联网）；免费版永久可用本地功能；专业版（歌单导入导出）激活后可用，另有 7 天全功能试用；侧栏「授权激活」查看状态、复制本机机器码、输入 / 粘贴激活码、**从文件导入 `.lic` 许可文件**、移除本机激活；试用起点在应用私有文件与外部应用目录双锚点 + HMAC 保护，删数据库/清偏好不重置 |
| 自建歌单 | 新建 / 改名 / 删除 / 选曲（多选弹层）；存于应用私有 SQLite，只记录路径，不移动或删除音频文件 |
| 播放 | 播放全部、随机播放、点播列表任意一首；播放模式按钮在四种模式间循环：顺序播放 → 列表循环 → 单曲循环 → 随机播放；上一首 / 下一首、播放暂停、拖动进度条；单曲出错自动跳下一首 |
| 音效 | 侧栏「音效 · 皮肤」进入设置：原声 + 15 种音效预设（与桌面版同名同描述：3D丽音Plus、黑钻蝰蛇、3D丽音、环绕丽音、HiFi现场、演唱会、声乐古风、纯净人声、5.1全景、3D旋转、3D环绕、空间音效、超重低音、黑胶唱片、虚拟环境），通过系统 AudioEffect（5 段均衡器 / BassBoost / Virtualizer / PresetReverb / LoudnessEnhancer）挂到 ExoPlayer 音频会话实时生效，切换不中断播放 |
| 皮肤 | 6 套皮肤（琥珀暖金、午夜靛蓝、松林晨雾、极夜翡翠、夜樱玫瑰、石墨银灰，与桌面版一致），选中立即换色并记住 |
| 授权激活 | 侧栏「授权激活 · 状态」进入授权页：显示专业版已激活 / 免费试用剩余天数 / 免费版试用已结束；列出授权类型、有效期、授权备注、设备绑定；展示并复制本机机器码；输入或粘贴激活码、**「从文件导入」用系统文件选择器选 `.lic` 许可文件**（`License.extractKey` 忽略 `#` 注释行，整份文件内容也可直接粘贴）激活 / 更换 / 移除；附免费版与专业版功能说明。激活页的机器码由 `ANDROID_ID` 经 `amber-machine-v1:` 加盐 SHA-256 取前 5 字节（`XXXXX-XXXXX`，与桌面版同一派生规则） |
| 后台播放 | 前台服务 + MediaSession，切到后台继续播放，系统媒体通知 / 车机按键 / 电视首页「正在播放」卡片可控 |
| 会话恢复 | 持久化上次歌单、曲目、进度、随机与循环设置；重新打开（或车机 / 电视重启）后停留在上次曲目并暂停等待，侧栏自动定位到对应歌单 |
| 车机 / 手机权限 | Android 11+ 引导授予「所有文件访问权限」（读 U 盘歌单与音频必需）；Android 13+ 请求通知权限用于媒体通知 |
| 电视 / 投影模式 | 自动识别 Android TV（Leanback / 无触摸屏 / 电视 UI）：提供桌面入口与 320×180 电视 Banner、大屏视距字号（1.25 倍）、遥控器方向键焦点高亮与自动定位；弹窗输入框自动聚焦并在收起键盘后可用方向键移到按钮 |
| 受限模式 | 电视 / 投影没有「所有文件访问」开关时，改用系统媒体库（`READ_MEDIA_AUDIO` / `READ_EXTERNAL_STORAGE`）读取歌曲，歌单通过系统文件选择器导入 `.m3u8` 并复制到应用私有目录解析 |

不包含：标签编辑、转码 / 导出、歌词、10 段图形均衡器（音效为预设）、频谱可视化、NCM / KGM / QMC 等加密格式解锁、在线功能。

## 激活与版本（与桌面版对齐）

- **免费版（永久可用）**：本地曲库扫描、本地播放、后台播放与会话恢复、自建歌单、音效与皮肤；U 盘上自带的 `.m3u8` 仍会随本地扫描自动列出。
- **专业版（激活后 / 7 天试用期内）**：歌单导入（文件选择器）与歌单导出（`.m3u8`）。
- **7 天免费试用**：首次启动即开始，入口与桌面一致；移除本机激活不会重置试用。
- **同一套激活码**：`AMBER-` 前缀、共用公钥与签名上下文，由 LicenseStudio 签发；私钥不在 APK 内。未绑定设备的激活码可同时用于 Windows 桌面版与安卓版；绑定设备的激活码只认签发时填写的机器码（Windows 用电脑机器码，安卓用侧栏「授权激活」里显示的本机机器码）。
- **许可文件（`.lic`）**：LicenseStudio 签发后可「生成许可文件」，文件是 `#` 开头的可读说明 + 最后一行激活码。安卓端在授权页点「从文件导入」选该文件即可激活（也可把文件内容整段粘贴到输入框）；文件本身没有私钥，仍是激活码的载体。
- 校验全部离线完成，应用不声明网络权限；授权代码集中在 `license/` 与 `ui/LicenseScreen.kt`。

## 目录结构

```
android/
├── app/src/main/java/app/amber/car/
│   ├── MainActivity.kt          Compose 入口
│   ├── StorageAccess.kt         存储权限检查、受限模式开关与跳转
│   ├── license/
│   │   ├── Ed25519.kt           纯 Kotlin Ed25519 验签（RFC 8032，兼容 API 26）
│   │   ├── License.kt           激活码解码、`AMBER-` 校验、机器码派生、试用判定
│   │   └── LicenseStore.kt      激活码与试用锚点持久化（SharedPreferences + 双文件 + HMAC）
│   ├── data/
│   │   ├── Models.kt            Track / Playlist / LibraryState
│   │   ├── StorageScanner.kt    多存储卷遍历 + MediaStore 标签补全 / 受限模式媒体库扫描
│   │   ├── M3u.kt               M3U/M3U8 解析、路径解析与歌单导出格式化
│   │   ├── TrackIndex.kt        曲目索引与后缀 / 文件名匹配（兼容 content:// 曲目）
│   │   ├── PlaylistStore.kt     SQLite 自建歌单存储
│   │   └── LibraryRepository.kt 扫描结果、导入 / 导出歌单与歌单列表组装
│   ├── playback/
│   │   ├── PlaybackService.kt   MediaSessionService + ExoPlayer + 音效会话监听
│   │   ├── PlayerViewModel.kt   播放控制、播放模式、进度、会话持久化与恢复
│   │   └── SoundEffects.kt      音效预设目录与系统 AudioEffect 控制器
│   └── ui/
│       ├── CarApp.kt            权限流、双栏 / 窄屏自适应布局、导入导出与授权门控
│       ├── Screens.kt           侧栏、歌单详情、选曲页、弹窗、权限引导页
│       ├── SettingsScreen.kt    音效与皮肤设置页
│       ├── LicenseScreen.kt     授权激活页（状态、机器码、激活码输入 / 粘贴 / 从文件导入、功能说明）
│       ├── PlayerBar.kt         底部常驻播放条
│       ├── Focus.kt             电视模式标记与焦点描边
│       ├── AppIcons.kt          播放控制图标
│       └── Theme.kt             6 套皮肤调色板与电视字号缩放
├── app/src/main/res/drawable-xhdpi/tv_banner.png   电视桌面 Banner（320×180）
└── app/src/test/java/app/amber/car/
    ├── M3uTest.kt               M3U 解析与曲库匹配单元测试
    ├── M3uFormatTest.kt         歌单导出格式测试
    └── license/LicenseTest.kt   激活码验签、许可文件解析、机器码、试用与过期规则测试
```

## 构建

需要 JDK 17+ 与 Android SDK（Platform 35、Build-Tools 35）。在 `android/local.properties` 写入 SDK 路径（该文件不入库）：

```properties
sdk.dir=C\:\\Users\\<you>\\AppData\\Local\\Android\\Sdk
```

```bash
cd android

# 单元测试（M3U 解析 / 导出、激活码验签与试用规则）
./gradlew testDebugUnitTest
# 调试包
./gradlew assembleDebug     # -> app/build/outputs/apk/debug/app-debug.apk
# 发布包
./gradlew assembleRelease   # -> app/build/outputs/apk/release/app-release.apk
```

Windows 下把 `./gradlew` 换成 `gradlew.bat`。图标与电视 Banner 由 `scripts/gen_android_icons.py` 生成。

> 当前 release 包沿用 debug keystore 签名，方便直接侧载到车机 / 电视 / 模拟器内测；正式分发前请在 `app/build.gradle.kts` 中替换为正式 release 签名配置。

## 安装与权限

### 车机 / 手机

- 车机允许「安装未知来源应用」后，把 `app-release.apk` 拷到 U 盘安装；或 `adb install -r app-release.apk`。
- 首次启动按引导授予「所有文件访问权限」。不授权只能看到空曲库。
- 模拟器快速调试：

```bash
adb shell appops set app.amber.car MANAGE_EXTERNAL_STORAGE allow
adb shell pm grant app.amber.car android.permission.POST_NOTIFICATIONS
```

### 电视 / 投影（Android TV）

- 海信电视 / 投影：打开「设置 → 通用 → 关于 / 安全 → 允许安装未知来源应用」，用 U 盘或电视助手把 `app-release.apk` 装到电视；也可 `adb connect <电视IP>:5555` 后 `adb install -r app-release.apk`。
- 应用会以电视应用形式出现在 Android TV 桌面（带 Banner）。首次启动若检测到电视模式，引导页优先显示「使用电视模式继续」。
- **电视模式（受限模式）**：多数电视系统没有「所有文件访问」开关，应用会改为申请音频读取权限（Android 13+ 为「音乐和音频」，Android 11/12 为存储权限）并读取**系统媒体库**；侧栏出现「导入歌单（专业版）」，激活或在 7 天试用期内可通过系统文件选择器选中 `.m3u` / `.m3u8`（例如 U 盘或下载目录里的歌单）导入。导入的歌单会复制到应用私有目录，可随时删除。
- 若电视系统没有内置文件选择器（部分 Android TV 镜像只带占位入口），点击「导入歌单」会提示「此电视系统没有文件选择器，无法导入 M3U 歌单」；歌曲仍可从系统媒体库正常播放。
- 部分电视系统需要在安装后手动授予「音乐和音频 / 存储」权限，可在系统设置的应用权限页中开启。
- 遥控器操作：

| 按键 | 作用 |
| --- | --- |
| 方向键 | 在侧栏、歌单列表、播放条控件之间移动焦点（当前焦点有琥珀色描边 / 高亮） |
| 确定 / OK | 选中歌单、播放、切换开关或确认弹窗按钮 |
| 返回 | 弹窗内先收起软键盘；选曲页先返回歌单；窄屏详情返回列表；首页退出 |
| 左 / 右（播放条） | 焦点在进度条上时调整播放进度 |

- 新建 / 改名歌单时输入框会自动聚焦并弹出电视软键盘；输入完成后按「返回」收起键盘，再按「下」即可跳到「创建 / 保存」或「取消」按钮。

## 歌单格式

- 车机 / 手机：歌单文件放在任意目录（例如 U 盘根目录或 `Music/` 下），与音频一起被扫描到；插拔 U 盘或添加歌曲后点「重新扫描」。
- 电视 / 投影（受限模式）：歌单通过侧栏「导入歌单」选择文件导入（专业版功能，试用期内可用）；歌曲须已在本机 / U 盘上并被系统媒体库收录，点「重新扫描」后刷新匹配。
- 导出（专业版）：任意有歌曲的歌单在详情页点「导出歌单」，用系统保存界面保存为 `.m3u8`（`#EXTM3U` / `#PLAYLIST` / `#EXTINF` / 绝对路径），可直接交给桌面版琥珀导入，或在带文件选择器的设备上再导入。
- 解析规则：
  - 编码 UTF-8（失败回退 GBK），忽略 BOM；支持 `#PLAYLIST:名称` 作为歌单名，未提供时用文件名。
  - `#EXTINF:秒数, 艺人 - 标题` 用于在歌曲没有可读标签时回退标题 / 艺人和时长；曲库有标签时以曲库标签为准。
  - 相对路径相对歌单文件所在目录解析；绝对路径（含桌面版在 Windows 上导出的 `Z:\old\...` 旧路径）在找不到时按路径后缀 / 同名文件匹配曲库；受限模式下按文件名匹配系统媒体库曲目。
  - 形如 `http://` 的流媒体地址与找不到的文件计入「缺失」，播放时自动跳过。
- 自建歌单保存在应用私有数据库 `amber_car.db`，选曲时只保存当前曲库中曲目的路径。

## 已知限制

- 不做后台自动扫描；更换 U 盘或新增文件后手动点「重新扫描」。
- 车机 / 手机全量扫描限制深度 12 层、最多 25 万个条目，跳过隐藏目录、`Android`、`lost.dir`、`$RECYCLE.BIN`、`System Volume Information` 等系统目录；支持 `mp3 / flac / wav / m4a / aac / ogg / opus`，不支持 `wma / ape` 等格式。
- 个别车机 U 盘挂载点不在上述路径且未写入 `/proc/mounts` 时仍可能扫不到；此时「全部歌曲」空列表下方会列出实际扫描过的位置，也可借助系统媒体库（MediaStore）索引兜底。
- 受限模式下只能看到系统媒体库已收录的音频；放在 U 盘深处或系统未扫描到的文件可能不出现。
- 受限模式下自建歌单保存的是媒体库条目 URI，媒体库重建后个别曲目可能失效；导入的 M3U 歌单每次扫描都会按文件名重新匹配。
- 电视系统没有文件选择器时无法导入 M3U 歌单（仅可播放系统媒体库歌曲）。
- 车机按键 / 通知栏 / 电视首页播放卡片控制依赖系统对 MediaSession 的支持。
