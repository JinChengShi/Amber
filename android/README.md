# 琥珀 · Amber 车机版（Android）

面向车载横屏的轻量播放器：**只做歌单播放**。曲库扫描、M3U/M3U8 歌单导入、自建歌单、后台播放与熄火恢复会话；不包含桌面版的标签编辑、转码导出、歌词、音效 / EQ、可视化和加密格式解锁。

- 应用 ID：`app.amber.car`
- 最低系统：Android 8.0（API 26），目标 API 35
- 技术栈：Kotlin + Jetpack Compose（Material 3）+ AndroidX Media3（ExoPlayer + MediaSession）

## 功能范围

| 模块 | 说明 |
| --- | --- |
| 曲库扫描 | 扫描本机存储与 U 盘 / SD 卡（所有存储卷），识别 `mp3 / flac / wav / m4a / aac / ogg / opus`；用 MediaStore 补全标题、艺人、专辑、时长，无标签时回退文件名 |
| U 盘歌单 | 自动发现存储中的 `.m3u` / `.m3u8`，兼容桌面版琥珀导出的歌单（`#EXTM3U`、`#PLAYLIST`、`#EXTINF`、相对路径）；找不到文件的条目自动跳过并显示「缺失 N 首」 |
| 自建歌单 | 新建 / 改名 / 删除 / 选曲（多选弹层）；存于应用私有 SQLite，只记录路径，不移动或删除音频文件 |
| 播放 | 播放全部、随机播放、点播列表任意一首；随机开关、循环模式（列表循环 / 单曲循环 / 顺序播放）；上一首 / 下一首、播放暂停、拖动进度条；单曲出错自动跳下一首 |
| 后台播放 | 前台服务 + MediaSession，切到后台继续播放，系统媒体通知 / 车机按键可控 |
| 会话恢复 | 持久化上次歌单、曲目、进度、随机与循环设置；重新打开（或车机重启）后停留在上次曲目并暂停等待，侧栏自动定位到对应歌单 |
| 权限引导 | Android 11+ 引导授予「所有文件访问权限」（读 U 盘歌单与音频必需）；Android 13+ 请求通知权限用于媒体通知 |

不包含：标签编辑、转码 / 导出、歌词、音效 / EQ、频谱可视化、NCM / KGM / QMC 等加密格式解锁、在线功能。

## 目录结构

```
android/
├── app/src/main/java/app/amber/car/
│   ├── MainActivity.kt          Compose 入口
│   ├── StorageAccess.kt         存储权限检查与跳转
│   ├── data/
│   │   ├── Models.kt            Track / Playlist / LibraryState
│   │   ├── StorageScanner.kt    多存储卷遍历 + MediaStore 标签补全
│   │   ├── M3u.kt               M3U/M3U8 解析与路径解析
│   │   ├── TrackIndex.kt        曲目索引与后缀 / 文件名匹配
│   │   ├── PlaylistStore.kt     SQLite 自建歌单存储
│   │   └── LibraryRepository.kt 扫描结果与歌单列表组装
│   ├── playback/
│   │   ├── PlaybackService.kt   MediaSessionService + ExoPlayer
│   │   └── PlayerViewModel.kt   播放控制、进度、会话持久化与恢复
│   └── ui/
│       ├── CarApp.kt            权限流、双栏 / 窄屏自适应布局
│       ├── Screens.kt           侧栏、歌单详情、选曲页、弹窗
│       ├── PlayerBar.kt         底部常驻播放条
│       ├── AppIcons.kt          播放控制图标
│       └── Theme.kt             琥珀深色主题
└── app/src/test/java/app/amber/car/M3uTest.kt    M3U 解析单元测试
```

## 构建

需要 JDK 17+ 与 Android SDK（Platform 35、Build-Tools 35）。在 `android/local.properties` 写入 SDK 路径（该文件不入库）：

```properties
sdk.dir=C\:\\Users\\<you>\\AppData\\Local\\Android\\Sdk
```

```bash
cd android

# 单元测试（M3U 解析与路径匹配）
./gradlew testDebugUnitTest
# 调试包
./gradlew assembleDebug     # -> app/build/outputs/apk/debug/app-debug.apk
# 发布包
./gradlew assembleRelease   # -> app/build/outputs/apk/release/app-release.apk
```

Windows 下把 `./gradlew` 换成 `gradlew.bat`。

> 当前 release 包沿用 debug keystore 签名，方便直接侧载到车机 / 模拟器内测；正式分发前请在 `app/build.gradle.kts` 中替换为正式 release 签名配置。

## 安装与权限

- 车机允许「安装未知来源应用」后，把 `app-release.apk` 拷到 U 盘安装；或 `adb install -r app-release.apk`。
- 首次启动按引导授予「所有文件访问权限」。不授权只能看到空曲库。
- 模拟器快速调试：

```bash
adb shell appops set app.amber.car MANAGE_EXTERNAL_STORAGE allow
adb shell pm grant app.amber.car android.permission.POST_NOTIFICATIONS
```

## 歌单格式

- 歌单文件放在任意目录（例如 U 盘根目录或 `Music/` 下），与音频一起被扫描到；插拔 U 盘或添加歌曲后点「重新扫描」。
- 解析规则：
  - 编码 UTF-8（失败回退 GBK），忽略 BOM；支持 `#PLAYLIST:名称` 作为歌单名，未提供时用文件名。
  - `#EXTINF:秒数, 艺人 - 标题` 用于在歌曲没有可读标签时回退标题 / 艺人和时长；曲库有标签时以曲库标签为准。
  - 相对路径相对歌单文件所在目录解析；绝对路径（含桌面版在 Windows 上导出的 `Z:\old\...` 旧路径）在找不到时按路径后缀 / 同名文件匹配曲库。
  - 形如 `http://` 的流媒体地址与找不到的文件计入「缺失」，播放时自动跳过。
- 自建歌单保存在应用私有数据库 `amber_car.db`，选曲时只保存当前曲库中曲目的路径。

## 已知限制

- 不做后台自动扫描；更换 U 盘或新增文件后手动点「重新扫描」。
- 曲库扫描限制深度 12 层、最多 25 万个条目，跳过隐藏目录、`Android`、`lost.dir`、`$RECYCLE.BIN`、`System Volume Information` 等系统目录。
- 车机按键 / 通知栏控制依赖系统对 MediaSession 的支持。
