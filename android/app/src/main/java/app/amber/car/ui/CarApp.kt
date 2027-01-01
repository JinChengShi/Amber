package app.amber.car.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.amber.car.StorageAccess
import app.amber.car.data.AlbumGroup
import app.amber.car.data.ArtistGroup
import app.amber.car.data.DirectoryGroup
import app.amber.car.data.DirectoryGroups
import app.amber.car.data.LibraryGroups
import app.amber.car.data.MediaIndex
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.Track
import app.amber.car.license.LicenseStore
import app.amber.car.playback.PlayerViewModel
import app.amber.car.playback.SoundEffects
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun CarApp(vm: PlayerViewModel) {
    val context = LocalContext.current
    var granted by remember { mutableStateOf(StorageAccess.hasAccess(context)) }
    var notifAsked by rememberSaveable { mutableStateOf(false) }

    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                granted = StorageAccess.hasAccess(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val legacyPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { ok ->
        granted = ok || StorageAccess.hasAccess(context)
    }
    val mediaPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { ok ->
        if (ok) StorageAccess.setRestrictedMode(context, true)
        granted = StorageAccess.hasAccess(context)
    }
    val notificationLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { }

    LaunchedEffect(granted) {
        if (granted && vm.library.value.scannedAt == 0L) {
            // Uses the cached library when present (cache is parsed off the main thread).
            vm.ensureLibrary()
        }
        if (granted && !notifAsked && Build.VERSION.SDK_INT >= 33) {
            notifAsked = true
            val has = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!has) notificationLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    AmberCarTheme {
        if (!granted) {
            // Legacy storage (targetSdk 29 + requestLegacyExternalStorage) gives full raw read
            // access to internal storage and USB drives with just READ_EXTERNAL_STORAGE, so the
            // permission screen only needs the normal runtime permission dialog — no All-files
            // settings screen (missing on many TVs / projectors) and no restricted mode.
            val legacy = StorageAccess.usesLegacyStorage(context)
            PermissionScreen(
                supportsRestricted = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !legacy,
                onRequestAllFiles = {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !legacy) {
                        StorageAccess.openAllFilesSettings(context)
                    } else {
                        legacyPermissionLauncher.launch(StorageAccess.mediaPermission())
                    }
                },
                onRestricted = {
                    if (legacy) {
                        legacyPermissionLauncher.launch(StorageAccess.mediaPermission())
                    } else if (StorageAccess.hasMediaPermission(context)) {
                        StorageAccess.setRestrictedMode(context, true)
                        granted = true
                    } else {
                        mediaPermissionLauncher.launch(StorageAccess.mediaPermission())
                    }
                },
                onRecheck = { granted = StorageAccess.hasAccess(context) },
            )
        } else {
            LibraryContent(vm)
        }
    }
}

@Composable
private fun LibraryContent(vm: PlayerViewModel) {
    val lib by vm.library.collectAsStateWithLifecycle()
    val player by vm.player.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }

    var page by rememberSaveable { mutableStateOf(PAGE_HOME) }
    var detailPlaylistId by rememberSaveable { mutableStateOf<String?>(null) }
    var localTab by rememberSaveable { mutableStateOf(LOCAL_TAB_SONGS) }
    var groupKey by rememberSaveable { mutableStateOf<String?>(null) }
    var dirKey by rememberSaveable { mutableStateOf<String?>(null) }
    var artistQuery by rememberSaveable { mutableStateOf("") }
    var albumQuery by rememberSaveable { mutableStateOf("") }
    var playlistQuery by rememberSaveable { mutableStateOf("") }
    var dirQuery by rememberSaveable { mutableStateOf("") }
    var showPickerId by rememberSaveable { mutableStateOf<String?>(null) }
    var showCreate by remember { mutableStateOf(false) }
    var settingsPage by rememberSaveable { mutableStateOf<String?>(null) }
    var showLicense by rememberSaveable { mutableStateOf(false) }
    var showStorage by rememberSaveable { mutableStateOf(false) }
    var showFolderPicker by rememberSaveable { mutableStateOf(false) }
    var exportPlaylistId by rememberSaveable { mutableStateOf<String?>(null) }
    var exportAllRequested by rememberSaveable { mutableStateOf(false) }
    var showNowPlaying by rememberSaveable { mutableStateOf(false) }
    var licenseNotice by rememberSaveable { mutableStateOf<String?>(null) }
    var renameId by remember { mutableStateOf<String?>(null) }
    var deleteId by remember { mutableStateOf<String?>(null) }
    // Full-screen pages below return before the Scaffold, so its SnackbarHost is not composed.
    // Collect player messages only while the main screen (and its snackbar host) is visible;
    // otherwise a message emitted on a full-screen page would stay pending and pop up again
    // after the user leaves that page.
    val fullScreenPage = showLicense || showNowPlaying || showFolderPicker || showStorage ||
        settingsPage != null || showPickerId != null || exportPlaylistId != null || exportAllRequested
    LaunchedEffect(fullScreenPage) {
        if (!fullScreenPage) vm.messages.collect { snackbar.showSnackbar(it) }
    }
    val context = LocalContext.current
    val licenseStore = remember { LicenseStore(context) }
    var license by remember { mutableStateOf(licenseStore.status()) }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) license = licenseStore.status()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    val prefs = remember {
        context.getSharedPreferences(SoundEffects.PREFS, android.content.Context.MODE_PRIVATE)
    }
    var skinId by remember { mutableStateOf(prefs.getString(KEY_SKIN, "amber") ?: "amber") }
    var effectId by remember { mutableStateOf(prefs.getString(SoundEffects.PREF_KEY, "off") ?: "off") }
    // Single owner for the selected sound effect: both the settings page and the player page
    // route through here so Home's 「当前：…」 card, the settings list and the player stay in sync.
    val selectEffect: (String) -> Unit = { id ->
        effectId = id
        prefs.edit().putString(SoundEffects.PREF_KEY, id).apply()
    }
    val scope = rememberCoroutineScope()
    val focusReturn = LocalFocusReturn.current
    val focusManager = LocalFocusManager.current
    val inputModeManager = LocalInputModeManager.current
    // In-page overlays (create / rename / delete / add-to-playlist) and full-screen pages remember
    // the control that opened them and hand focus back to it when they close; touch taps simply
    // clear focus instead of showing a ring.
    val saveFocus: () -> Unit = { focusReturn.save(inputModeManager.inputMode) }
    val restoreFocus: () -> Unit = { focusReturn.restore(inputModeManager.inputMode, focusManager) }
    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) vm.importPlaylist(uri)
        restoreFocus()
    }
    var pendingExport by remember { mutableStateOf<PendingExport?>(null) }
    // Tracks waiting to be added to a user playlist (row ＋ button or 「全选」 batch selection).
    var addToPlaylistTracks by remember { mutableStateOf<List<Track>?>(null) }
    var createThenAddTracks by remember { mutableStateOf<List<Track>?>(null) }
    val writePermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { ok ->
        val target = pendingExport
        pendingExport = null
        if (target != null) {
            val grantedNow = ok || ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ) == PackageManager.PERMISSION_GRANTED
            if (grantedNow) {
                if (target.all) {
                    if (target.dirPath == null) {
                        vm.exportAllPlaylistsDirect(target.playlists)
                    } else {
                        vm.exportAllPlaylistsToDir(target.dirPath, target.playlists)
                    }
                } else if (target.dirPath == null) {
                    vm.exportPlaylistDirect(target.playlists.first())
                } else {
                    vm.exportPlaylistToDir(target.dirPath, target.playlists.first())
                }
            } else {
                scope.launch { snackbar.showSnackbar("未授予存储写入权限，无法导出歌单") }
            }
        }
    }
    val canPickTree = remember(context) { StorageAccess.hasDocumentTreePicker(context) }
    val treeLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) vm.addSafTree(uri)
    }
    val onPickUsbFolder: () -> Unit = onPick@{
        if (canPickTree) {
            runCatching { treeLauncher.launch(null) }.onFailure {
                saveFocus()
                showFolderPicker = true
            }
        } else {
            // Projector / TV without DocumentsUI: browse the storage roots in-app and pick a folder.
            saveFocus()
            showFolderPicker = true
        }
    }
    val openStorage: () -> Unit = {
        saveFocus()
        showStorage = true
        vm.scanLibrary()
    }
    // Some Android TV / projector images ship without a system file picker (DocumentsUI). Android
    // TV provides a stub "DocumentsStub" activity that only shows a "no app can do this" toast, so
    // it must not count as a usable picker.
    val canPickDocument = remember(context) {
        runCatching {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*")
            context.packageManager.queryIntentActivities(intent, 0).any {
                !it.activityInfo.packageName.contains("frameworkpackagestubs")
            }
        }.getOrDefault(false)
    }
    // 歌单导入 / 导出 is a Pro feature (or available during the 7-day trial), like on desktop.
    val lockFeature: (String) -> Unit = { feature ->
        license = licenseStore.status()
        licenseNotice = "「$feature」是专业版功能。当前 7 天免费试用已结束，输入激活码即可继续使用；" +
            "本地播放、自建歌单、音效与皮肤等免费功能不受影响。"
        saveFocus()
        showLicense = true
    }
    val onImport: () -> Unit = onImport@{
        if (!license.pro) {
            lockFeature("歌单导入")
            return@onImport
        }
        if (canPickDocument) {
            saveFocus()
            runCatching { importLauncher.launch(arrayOf("*/*")) }.onFailure { restoreFocus() }
        } else {
            scope.launch {
                snackbar.showSnackbar("此系统没有文件选择器，无法导入 M3U 歌单")
            }
        }
    }
    // dirPath == null exports into the default Download/Amber folder; otherwise into the folder
    // (internal storage or USB drive) picked in the in-app folder browser. [all] true writes every
    // playlist in [list] as its own .m3u8 file (used by 导出歌单 in the playlist hub).
    val startExportBatch: (List<Playlist>, String?, Boolean) -> Unit = { list, dirPath, all ->
        val runExport = {
            if (all) {
                if (dirPath == null) vm.exportAllPlaylistsDirect(list)
                else vm.exportAllPlaylistsToDir(dirPath, list)
            } else if (dirPath == null) {
                vm.exportPlaylistDirect(list.first())
            } else {
                vm.exportPlaylistToDir(dirPath, list.first())
            }
        }
        val hasWrite = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.WRITE_EXTERNAL_STORAGE,
        ) == PackageManager.PERMISSION_GRANTED
        if (hasWrite) {
            runExport()
        } else {
            pendingExport = PendingExport(list, dirPath, all)
            val asked = runCatching {
                writePermissionLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            }.isSuccess
            if (!asked) {
                pendingExport = null
                runExport()
            }
        }
    }
    val startExport: (Playlist, String?) -> Unit = { playlist, dirPath ->
        startExportBatch(listOf(playlist), dirPath, false)
    }
    val onExport: (Playlist) -> Unit = onExport@{ playlist ->
        if (!license.pro) {
            lockFeature("歌单导出")
            return@onExport
        }
        // Always let the user pick where to save: the in-app browser lists internal storage and
        // every mounted USB drive (TVs / projectors usually have no usable system save picker).
        saveFocus()
        exportPlaylistId = playlist.id
    }

    val playlists = lib.playlists
    val userPlaylists = playlists.filter { it.kind == PlaylistKind.USER }
    val allPlaylist = playlists.firstOrNull { it.id == Playlist.ID_ALL }
    val hubPlaylists = playlists.filter { it.id != Playlist.ID_ALL }
    // 全部歌单导出 = 我喜欢 first, followed by every self-created / imported / U-disk playlist.
    val allExportPlaylists = listOf(lib.liked) + hubPlaylists
    val onExportAll: () -> Unit = onExportAll@{
        if (!license.pro) {
            lockFeature("歌单导出")
            return@onExportAll
        }
        if (allExportPlaylists.none { it.tracks.isNotEmpty() }) {
            scope.launch { snackbar.showSnackbar("还没有可导出的歌单") }
            return@onExportAll
        }
        saveFocus()
        exportAllRequested = true
    }
    val detailPlaylist = detailPlaylistId?.let { id -> playlists.firstOrNull { it.id == id } }
    val likedPaths = remember(lib.liked) { lib.liked.tracks.mapTo(HashSet()) { it.path } }

    // 本地音乐 browse pages: 艺人 / 专辑 are derived from the live local library and refreshed
    // whenever a scan changes the track list.
    val libraryTracks = allPlaylist?.tracks.orEmpty()
    // Grouping a full library (artists / albums / directories) is done off the main thread so a
    // large cache restored while reopening from background never delays the first frame.
    val artistGroups by produceState(emptyList<ArtistGroup>(), libraryTracks) {
        value = withContext(Dispatchers.Default) { LibraryGroups.artists(libraryTracks) }
    }
    val albumGroups by produceState(emptyList<AlbumGroup>(), libraryTracks) {
        value = withContext(Dispatchers.Default) { LibraryGroups.albums(libraryTracks) }
    }
    val directoryGroups by produceState(emptyList<DirectoryGroup>(), libraryTracks) {
        value = withContext(Dispatchers.Default) { DirectoryGroups.directories(libraryTracks) }
    }
    val dirPlaylist: Playlist? = remember(dirKey, directoryGroups) {
        val key = dirKey ?: return@remember null
        directoryGroups.firstOrNull { it.path == key }?.let { DirectoryGroups.playlistFor(it) }
    }
    val groupPlaylist: Playlist? = remember(groupKey, artistGroups, albumGroups) {
        val key = groupKey ?: return@remember null
        if (key.startsWith(LibraryGroups.ARTIST_ID_PREFIX)) {
            val group = artistGroups.firstOrNull {
                it.key == key.removePrefix(LibraryGroups.ARTIST_ID_PREFIX)
            }
            group?.let {
                Playlist(
                    id = key,
                    name = it.name,
                    kind = PlaylistKind.GROUP,
                    subtitle = "本地音乐 · 艺人",
                    tracks = it.tracks,
                )
            }
        } else if (key.startsWith(LibraryGroups.ALBUM_ID_PREFIX)) {
            val group = albumGroups.firstOrNull {
                it.key == key.removePrefix(LibraryGroups.ALBUM_ID_PREFIX)
            }
            group?.let {
                Playlist(
                    id = key,
                    name = it.name,
                    kind = PlaylistKind.GROUP,
                    subtitle = if (it.artist.isNotBlank()) "专辑 · ${it.artist}" else "本地音乐 · 专辑",
                    tracks = it.tracks,
                )
            }
        } else {
            null
        }
    }
    val resetLocal: () -> Unit = {
        localTab = LOCAL_TAB_SONGS
        groupKey = null
        dirKey = null
        artistQuery = ""
        albumQuery = ""
        playlistQuery = ""
        dirQuery = ""
    }
    val openLocalTab: (String) -> Unit = { tab ->
        if (tab != localTab || groupKey != null || dirKey != null) {
            groupKey = null
            dirKey = null
            localTab = tab
            // The tab row belongs to each screen, so it is rebuilt: keep focus on the chosen tab.
            focusReturn.keepFocusAfterRebuild(inputModeManager.inputMode, focusManager)
        }
    }
    val localBack: () -> Unit = {
        page = PAGE_HOME
        resetLocal()
        restoreFocus()
    }
    val localPlaylists = remember(playlists) {
        playlists.filter { it.kind == PlaylistKind.USER || it.kind == PlaylistKind.M3U }
    }
    val localCounts = LocalTabCounts(
        songs = libraryTracks.size,
        playlists = localPlaylists.size,
        artists = artistGroups.size,
        albums = albumGroups.size,
        dirs = directoryGroups.size,
    )
    val localHeader: @Composable () -> Unit = {
        LocalPageHeader(
            subtitle = "${libraryTracks.size} 首 · " +
                (allPlaylist?.subtitle?.ifBlank { null } ?: "本机与 U 盘"),
            mode = localTab,
            counts = localCounts,
            onBack = localBack,
            onSelectTab = openLocalTab,
        )
    }

    val exportPlaylist = exportPlaylistId?.let { id -> playlists.firstOrNull { it.id == id } }
    if (exportPlaylistId != null && exportPlaylist != null) {
        BackHandler {
            exportPlaylistId = null
            restoreFocus()
        }
        FolderPickerScreen(
            onPick = { path ->
                exportPlaylistId = null
                startExport(exportPlaylist, path)
                restoreFocus()
            },
            onBack = {
                exportPlaylistId = null
                restoreFocus()
            },
            title = "选择导出位置",
            hint = "进入 U 盘或本机文件夹，点「导出到当前文件夹」把《${exportPlaylist.name}》保存为 .m3u8 歌单文件（桌面版、车机、电视都能导入）；也可以直接导出到默认目录。",
            actionLabel = "导出到当前文件夹",
            restrictedHint = "当前不是完整存储权限：可能无法写入 U 盘目录。请先点下面的「授予全部文件权限」，打开开关后返回即可。",
            showAudioSummary = false,
            extraActionLabel = "导出到默认目录（Download/Amber）",
            onExtraAction = {
                exportPlaylistId = null
                startExport(exportPlaylist, null)
                restoreFocus()
            },
        )
        return
    }

    if (exportAllRequested) {
        BackHandler {
            exportAllRequested = false
            restoreFocus()
        }
        val count = allExportPlaylists.count { it.tracks.isNotEmpty() }
        FolderPickerScreen(
            onPick = { path ->
                exportAllRequested = false
                startExportBatch(allExportPlaylists, path, true)
                restoreFocus()
            },
            onBack = {
                exportAllRequested = false
                restoreFocus()
            },
            title = "选择导出位置",
            hint = "进入 U 盘或本机文件夹，点「导出到当前文件夹」把全部 $count 个歌单（含「我喜欢」）各保存为一个 .m3u8 文件（桌面版、车机、电视都能导入）；也可以直接导出到默认目录。",
            actionLabel = "导出到当前文件夹",
            restrictedHint = "当前不是完整存储权限：可能无法写入 U 盘目录。请先点下面的「授予全部文件权限」，打开开关后返回即可。",
            showAudioSummary = false,
            extraActionLabel = "导出到默认目录（Download/Amber）",
            onExtraAction = {
                exportAllRequested = false
                startExportBatch(allExportPlaylists, null, true)
                restoreFocus()
            },
        )
        return
    }

    if (showLicense) {
        BackHandler {
            showLicense = false
            licenseNotice = null
            restoreFocus()
        }
        LicenseScreen(
            state = license,
            notice = licenseNotice,
            onActivate = { raw ->
                val err = licenseStore.activate(raw)
                license = licenseStore.status()
                if (err == null) licenseNotice = null
                err
            },
            onRemove = {
                licenseStore.remove()
                license = licenseStore.status()
            },
            onBack = {
                showLicense = false
                licenseNotice = null
                restoreFocus()
            },
        )
        return
    }

    if (showNowPlaying) {
        BackHandler {
            showNowPlaying = false
            restoreFocus()
        }
        NowPlayingScreen(
            player = player,
            vm = vm,
            effectId = effectId,
            onSelectEffect = selectEffect,
            onBack = {
                showNowPlaying = false
                restoreFocus()
            },
        )
        return
    }

    if (showFolderPicker) {
        FolderPickerScreen(
            onPick = { path ->
                showFolderPicker = false
                vm.addManualDir(path)
                restoreFocus()
            },
            onBack = {
                showFolderPicker = false
                restoreFocus()
            },
        )
        return
    }

    if (showStorage) {
        BackHandler {
            showStorage = false
            restoreFocus()
        }
        StorageScreen(
            state = lib,
            canPickTree = canPickTree,
            fullAccess = StorageAccess.hasFullAccess(context),
            restrictedMode = StorageAccess.isRestrictedMode(context),
            onRescan = { vm.scanLibrary() },
            onPickUsbFolder = onPickUsbFolder,
            onRemoveTree = { uri -> vm.removeSafTree(uri) },
            onRemoveManualDir = { path -> vm.removeManualDir(path) },
            onClearTrees = { vm.clearSafTrees() },
            onGrantAllFiles = { StorageAccess.openAllFilesSettings(context) },
            onScanSystemMedia = {
                scope.launch {
                    snackbar.showSnackbar("正在请系统媒体库扫描 U 盘，可能需要十几秒…")
                    withContext(Dispatchers.IO) { MediaIndex.scanRoots(context) }
                    vm.scanLibrary()
                }
            },
            onBack = {
                showStorage = false
                restoreFocus()
            },
        )
        return
    }

    if (settingsPage != null) {
        BackHandler {
            settingsPage = null
            restoreFocus()
        }
        when (settingsPage) {
            PAGE_EFFECTS -> EffectsScreen(
                effectId = effectId,
                onSelectEffect = selectEffect,
                onBack = {
                    settingsPage = null
                    restoreFocus()
                },
            )
            PAGE_SKIN -> SkinScreen(
                skinId = skinId,
                onSelectSkin = { id ->
                    skinId = id
                    applySkin(id)
                    prefs.edit().putString(KEY_SKIN, id).apply()
                },
                onBack = {
                    settingsPage = null
                    restoreFocus()
                },
            )
            else -> AboutScreen(onBack = {
                settingsPage = null
                restoreFocus()
            })
        }
        return
    }

    // Full-screen picker for adding/removing songs of a user playlist.
    val pickerPlaylist = showPickerId?.let { id ->
        playlists.firstOrNull { it.id == id && it.kind == PlaylistKind.USER }
    }
    if (pickerPlaylist != null) {
        BackHandler {
            showPickerId = null
            restoreFocus()
        }
        TrackPickerScreen(
            playlist = pickerPlaylist,
            allTracks = lib.allTracks,
            onBack = {
                showPickerId = null
                restoreFocus()
            },
            onSave = { tracks ->
                vm.setPlaylistTracks(pickerPlaylist.id, tracks)
                showPickerId = null
                restoreFocus()
            },
        )
        return
    }

    // Hardware / remote back: 目录歌单 → 目录列表；歌单详情 → 本地歌单 tab；艺人/专辑歌曲 → 网格；
    // 其他二级页面返回首页。
    BackHandler(
        enabled = detailPlaylist != null || dirPlaylist != null ||
            groupPlaylist != null || page != PAGE_HOME,
    ) {
        when {
            dirPlaylist != null -> dirKey = null
            detailPlaylist != null -> detailPlaylistId = null
            groupPlaylist != null -> groupKey = null
            else -> {
                page = PAGE_HOME
                resetLocal()
            }
        }
        restoreFocus()
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        contentWindowInsets = WindowInsets(0),
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            if (lib.loading) {
                LinearProgressIndicator(
                    modifier = Modifier.fillMaxWidth().height(3.dp),
                    color = Amber,
                    trackColor = Surface2,
                )
            }
            if (allPlaylist == null) {
                if (lib.restoringCache) {
                    // Cache restore from the last scan: never phrase this as a storage scan.
                    ScanScreen(message = "读取已保存的歌曲列表…", title = "正在载入曲库…")
                } else {
                    ScanScreen(lib.scanMessage)
                }
            } else {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    if (dirPlaylist != null) {
                        DetailPane(
                            playlist = dirPlaylist,
                            player = player,
                            showBack = true,
                            onBack = {
                                dirKey = null
                                restoreFocus()
                            },
                            onPlayAll = { vm.playPlaylist(dirPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(dirPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            likedPaths = likedPaths,
                            onToggleLike = { vm.toggleLike(it) },
                            onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                            onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else if (groupPlaylist != null) {
                        DetailPane(
                            playlist = groupPlaylist,
                            player = player,
                            showBack = true,
                            onBack = {
                                groupKey = null
                                restoreFocus()
                            },
                            onPlayAll = { vm.playPlaylist(groupPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(groupPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            likedPaths = likedPaths,
                            onToggleLike = { vm.toggleLike(it) },
                            onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                            onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else if (detailPlaylist != null) {
                        DetailPane(
                            playlist = detailPlaylist,
                            player = player,
                            showBack = true,
                            onBack = {
                                detailPlaylistId = null
                                restoreFocus()
                            },
                            onPlayAll = { vm.playPlaylist(detailPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(detailPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            onEditTracks = if (detailPlaylist.kind == PlaylistKind.USER) {
                                {
                                    saveFocus()
                                    showPickerId = detailPlaylist.id
                                }
                            } else null,
                            onRename = if (detailPlaylist.kind == PlaylistKind.USER) {
                                {
                                    saveFocus()
                                    renameId = detailPlaylist.id
                                }
                            } else null,
                            onDelete = if (detailPlaylist.kind == PlaylistKind.USER || detailPlaylist.imported) {
                                {
                                    saveFocus()
                                    deleteId = detailPlaylist.id
                                }
                            } else null,
                            onExport = { onExport(detailPlaylist) },
                            proUnlocked = license.pro,
                            restricted = lib.restricted,
                            manualFolders = lib.manualFolders,
                            scannedRoots = lib.scannedRoots,
                            onPickUsbFolder = onPickUsbFolder,
                            onOpenStorage = openStorage,
                            likedPaths = likedPaths,
                            onToggleLike = { vm.toggleLike(it) },
                            onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                            onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        when (page) {
                            PAGE_LIKED -> DetailPane(
                                playlist = lib.liked,
                                player = player,
                                showBack = true,
                                onBack = { page = PAGE_HOME },
                                onPlayAll = { vm.playPlaylist(lib.liked, 0) },
                                onPlayIndex = { index -> vm.playPlaylist(lib.liked, index) },
                                onRescan = { vm.scanLibrary() },
                                likedPaths = likedPaths,
                                onToggleLike = { vm.toggleLike(it) },
                                onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                                onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                                modifier = Modifier.fillMaxSize(),
                            )
                            PAGE_RECENT -> DetailPane(
                                playlist = lib.recent,
                                player = player,
                                showBack = true,
                                onBack = { page = PAGE_HOME },
                                onPlayAll = { vm.playPlaylist(lib.recent, 0) },
                                onPlayIndex = { index -> vm.playPlaylist(lib.recent, index) },
                                onRescan = { vm.scanLibrary() },
                                likedPaths = likedPaths,
                                onToggleLike = { vm.toggleLike(it) },
                                onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                                onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                                onClearRecent = { vm.clearRecent() },
                                modifier = Modifier.fillMaxSize(),
                            )
                            PAGE_LOCAL -> when (localTab) {
                                LOCAL_TAB_PLAYLISTS -> LocalPlaylistListScreen(
                                    playlists = localPlaylists,
                                    query = playlistQuery,
                                    onQueryChange = { playlistQuery = it },
                                    onBack = localBack,
                                    onOpen = { playlist ->
                                        saveFocus()
                                        detailPlaylistId = playlist.id
                                    },
                                    onRescan = { vm.scanLibrary() },
                                    mode = localTab,
                                    counts = localCounts,
                                    onSelectTab = openLocalTab,
                                )
                                LOCAL_TAB_ARTISTS -> ArtistGridScreen(
                                    artists = artistGroups,
                                    totalTracks = libraryTracks.size,
                                    query = artistQuery,
                                    onQueryChange = { artistQuery = it },
                                    onBack = localBack,
                                    onOpen = {
                                        saveFocus()
                                        groupKey = LibraryGroups.ARTIST_ID_PREFIX + it.key
                                    },
                                    onRescan = { vm.scanLibrary() },
                                    mode = localTab,
                                    counts = localCounts,
                                    onSelectTab = openLocalTab,
                                )
                                LOCAL_TAB_ALBUMS -> AlbumGridScreen(
                                    albums = albumGroups,
                                    totalTracks = libraryTracks.size,
                                    query = albumQuery,
                                    onQueryChange = { albumQuery = it },
                                    onBack = localBack,
                                    onOpen = {
                                        saveFocus()
                                        groupKey = LibraryGroups.ALBUM_ID_PREFIX + it.key
                                    },
                                    onRescan = { vm.scanLibrary() },
                                    mode = localTab,
                                    counts = localCounts,
                                    onSelectTab = openLocalTab,
                                )
                                LOCAL_TAB_DIRS -> DirectoryScreen(
                                    directories = directoryGroups,
                                    totalTracks = libraryTracks.size,
                                    query = dirQuery,
                                    onQueryChange = { dirQuery = it },
                                    onBack = localBack,
                                    onOpen = { group ->
                                        saveFocus()
                                        dirKey = group.path
                                    },
                                    onRescan = { vm.scanLibrary() },
                                    mode = localTab,
                                    counts = localCounts,
                                    onSelectTab = openLocalTab,
                                )
                                else -> DetailPane(
                                    playlist = allPlaylist,
                                    player = player,
                                    showBack = true,
                                    onBack = localBack,
                                    onPlayAll = { vm.playPlaylist(allPlaylist, 0) },
                                    onPlayIndex = { index -> vm.playPlaylist(allPlaylist, index) },
                                    onRescan = { vm.scanLibrary() },
                                    restricted = lib.restricted,
                                    manualFolders = lib.manualFolders,
                                    scannedRoots = lib.scannedRoots,
                                    onPickUsbFolder = onPickUsbFolder,
                                    onOpenStorage = openStorage,
                                    likedPaths = likedPaths,
                                    onToggleLike = { vm.toggleLike(it) },
                                    onAddToPlaylist = { track ->
                                    saveFocus()
                                    addToPlaylistTracks = listOf(track)
                                },
                                    onBatchAddToPlaylist = { tracks -> addToPlaylistTracks = tracks },
                                    tabBar = localHeader,
                                    modifier = Modifier.fillMaxSize(),
                                )
                            }
                            PAGE_PLAYLISTS -> PlaylistHubScreen(
                                playlists = hubPlaylists,
                                player = player,
                                proUnlocked = license.pro,
                                onBack = { page = PAGE_HOME },
                                onCreate = {
                                    saveFocus()
                                    showCreate = true
                                },
                                onImport = onImport,
                                onExportAll = onExportAll,
                                onOpen = {
                                    saveFocus()
                                    detailPlaylistId = it
                                },
                                onExport = onExport,
                            )
                            else -> HomeScreen(
                                lib = lib,
                                player = player,
                                licenseShort = license.shortLabel,
                                skinName = (AmberSkins.firstOrNull { it.id == skinId } ?: AmberSkins[0]).name,
                                effectName = (SoundEffects.find(effectId) ?: SoundEffects.OFF).name,
                                onOpenLiked = {
                                    saveFocus()
                                    resetLocal()
                                    page = PAGE_LIKED
                                },
                                onOpenRecent = {
                                    saveFocus()
                                    resetLocal()
                                    page = PAGE_RECENT
                                },
                                onOpenPlaylists = {
                                    saveFocus()
                                    resetLocal()
                                    page = PAGE_PLAYLISTS
                                },
                                onOpenLocal = {
                                    saveFocus()
                                    resetLocal()
                                    page = PAGE_LOCAL
                                },
                                onOpenEffects = {
                                    saveFocus()
                                    settingsPage = PAGE_EFFECTS
                                },
                                onOpenSkin = {
                                    saveFocus()
                                    settingsPage = PAGE_SKIN
                                },
                                onOpenAbout = {
                                    saveFocus()
                                    settingsPage = PAGE_ABOUT
                                },
                                onOpenLicense = {
                                    licenseNotice = null
                                    license = licenseStore.status()
                                    saveFocus()
                                    showLicense = true
                                },
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                    }
                }
                PlayerBar(
                    player,
                    vm,
                    onExpand = {
                        saveFocus()
                        showNowPlaying = true
                    },
                )
            }
        }
    }

    if (showCreate) {
        CreatePlaylistDialog(
            onDismiss = {
                showCreate = false
                restoreFocus()
            },
            onCreate = { name ->
                showCreate = false
                restoreFocus()
                vm.createPlaylist(name) { id ->
                    page = PAGE_PLAYLISTS
                    detailPlaylistId = id
                    showPickerId = id
                }
            },
        )
    }

    val renameTarget = renameId?.let { id ->
        playlists.firstOrNull { it.id == id && it.kind == PlaylistKind.USER }
    }
    if (renameTarget != null) {
        RenamePlaylistDialog(
            initial = renameTarget.name,
            onDismiss = {
                renameId = null
                restoreFocus()
            },
            onRename = { name ->
                vm.renamePlaylist(renameTarget.id, name)
                renameId = null
                restoreFocus()
            },
        )
    }

    val deleteTarget = deleteId?.let { id ->
        playlists.firstOrNull { it.id == id && (it.kind == PlaylistKind.USER || it.imported) }
    }
    if (deleteTarget != null) {
        DeletePlaylistDialog(
            name = deleteTarget.name,
            onDismiss = {
                deleteId = null
                restoreFocus()
            },
            onDelete = {
                vm.deletePlaylist(deleteTarget.id)
                if (detailPlaylistId == deleteTarget.id) {
                    detailPlaylistId = null
                }
                deleteId = null
                restoreFocus()
            },
        )
    }

    addToPlaylistTracks?.let { tracks ->
        BackHandler {
            addToPlaylistTracks = null
            restoreFocus()
        }
        AddToPlaylistDialog(
            tracks = tracks,
            liked = lib.liked,
            playlists = userPlaylists,
            onDismiss = {
                addToPlaylistTracks = null
                restoreFocus()
            },
            onPick = { playlist ->
                vm.addTracksToPlaylist(playlist.id, tracks)
                addToPlaylistTracks = null
                restoreFocus()
            },
            onCreateNew = {
                addToPlaylistTracks = null
                createThenAddTracks = tracks
            },
        )
    }
    createThenAddTracks?.let { tracks ->
        CreatePlaylistDialog(
            onDismiss = {
                createThenAddTracks = null
                restoreFocus()
            },
            onCreate = { name ->
                createThenAddTracks = null
                restoreFocus()
                vm.createPlaylist(name) { id ->
                    vm.addTracksToPlaylist(id, tracks)
                }
            },
        )
    }
}

private const val PAGE_HOME = "home"
private const val PAGE_LIKED = "liked"
private const val PAGE_RECENT = "recent"
private const val PAGE_PLAYLISTS = "playlists"
private const val PAGE_LOCAL = "local"
private const val PAGE_EFFECTS = "effects"
private const val PAGE_SKIN = "skin"
private const val PAGE_ABOUT = "about"
private const val KEY_SKIN = "skin"

private data class PendingExport(
    val playlists: List<Playlist>,
    val dirPath: String?,
    val all: Boolean,
)

private fun safeFileName(raw: String): String =
    raw.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().take(60).ifBlank { "歌单" }
