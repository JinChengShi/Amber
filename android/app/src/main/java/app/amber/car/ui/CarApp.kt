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
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.amber.car.StorageAccess
import app.amber.car.data.DirectoryGroups
import app.amber.car.data.LibraryGroups
import app.amber.car.data.MediaIndex
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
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
            vm.scanLibrary()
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
    var showDirectories by rememberSaveable { mutableStateOf(false) }
    var dirKey by rememberSaveable { mutableStateOf<String?>(null) }
    var artistQuery by rememberSaveable { mutableStateOf("") }
    var albumQuery by rememberSaveable { mutableStateOf("") }
    var showPickerId by rememberSaveable { mutableStateOf<String?>(null) }
    var showCreate by remember { mutableStateOf(false) }
    var settingsPage by rememberSaveable { mutableStateOf<String?>(null) }
    var showLicense by rememberSaveable { mutableStateOf(false) }
    var showStorage by rememberSaveable { mutableStateOf(false) }
    var showFolderPicker by rememberSaveable { mutableStateOf(false) }
    var showNowPlaying by rememberSaveable { mutableStateOf(false) }
    var licenseNotice by rememberSaveable { mutableStateOf<String?>(null) }
    var renameId by remember { mutableStateOf<String?>(null) }
    var deleteId by remember { mutableStateOf<String?>(null) }
    // Full-screen pages below return before the Scaffold, so its SnackbarHost is not composed.
    // Collect player messages only while the main screen (and its snackbar host) is visible;
    // otherwise a message emitted on a full-screen page would stay pending and pop up again
    // after the user leaves that page.
    val fullScreenPage = showLicense || showNowPlaying || showFolderPicker || showStorage ||
        settingsPage != null || showPickerId != null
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
    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) vm.importPlaylist(uri)
    }
    var pendingExport by remember { mutableStateOf<Playlist?>(null) }
    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("audio/x-mpegurl"),
    ) { uri ->
        val target = pendingExport
        pendingExport = null
        if (uri != null && target != null) vm.exportPlaylist(uri, target)
    }
    val scope = rememberCoroutineScope()
    var pendingDirectExport by remember { mutableStateOf<Playlist?>(null) }
    val writePermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { ok ->
        val target = pendingDirectExport
        pendingDirectExport = null
        if (target != null) {
            val grantedNow = ok || ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.WRITE_EXTERNAL_STORAGE,
            ) == PackageManager.PERMISSION_GRANTED
            if (grantedNow) {
                vm.exportPlaylistDirect(target)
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
            runCatching { treeLauncher.launch(null) }.onFailure { showFolderPicker = true }
        } else {
            // Projector / TV without DocumentsUI: browse the storage roots in-app and pick a folder.
            showFolderPicker = true
        }
    }
    val openStorage: () -> Unit = {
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
        showLicense = true
    }
    val onImport: () -> Unit = onImport@{
        if (!license.pro) {
            lockFeature("歌单导入")
            return@onImport
        }
        if (canPickDocument) {
            importLauncher.launch(arrayOf("*/*"))
        } else {
            scope.launch {
                snackbar.showSnackbar("此系统没有文件选择器，无法导入 M3U 歌单")
            }
        }
    }
    val exportDirect: (Playlist) -> Unit = { playlist ->
        val hasWrite = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.WRITE_EXTERNAL_STORAGE,
        ) == PackageManager.PERMISSION_GRANTED
        if (hasWrite) {
            vm.exportPlaylistDirect(playlist)
        } else {
            pendingDirectExport = playlist
            val asked = runCatching {
                writePermissionLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            }.isSuccess
            if (!asked) {
                pendingDirectExport = null
                vm.exportPlaylistDirect(playlist)
            }
        }
    }
    val onExport: (Playlist) -> Unit = onExport@{ playlist ->
        if (!license.pro) {
            lockFeature("歌单导出")
            return@onExport
        }
        if (!canPickDocument) {
            // TV / projector without a system save picker: export straight to Download/Amber.
            exportDirect(playlist)
            return@onExport
        }
        pendingExport = playlist
        val launched = runCatching {
            exportLauncher.launch(safeFileName(playlist.name) + ".m3u8")
        }.isSuccess
        if (!launched) {
            pendingExport = null
            exportDirect(playlist)
        }
    }

    val playlists = lib.playlists
    val allPlaylist = playlists.firstOrNull { it.id == Playlist.ID_ALL }
    val hubPlaylists = playlists.filter { it.id != Playlist.ID_ALL }
    val detailPlaylist = detailPlaylistId?.let { id -> playlists.firstOrNull { it.id == id } }
    val likedPaths = remember(lib.liked) { lib.liked.tracks.mapTo(HashSet()) { it.path } }

    // 本地音乐 browse pages: 艺人 / 专辑 are derived from the live local library and refreshed
    // whenever a scan changes the track list.
    val libraryTracks = allPlaylist?.tracks.orEmpty()
    val artistGroups = remember(libraryTracks) { LibraryGroups.artists(libraryTracks) }
    val albumGroups = remember(libraryTracks) { LibraryGroups.albums(libraryTracks) }
    val directoryGroups = remember(libraryTracks) { DirectoryGroups.directories(libraryTracks) }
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
        showDirectories = false
        dirKey = null
        artistQuery = ""
        albumQuery = ""
    }
    val localTabs: @Composable () -> Unit = {
        LocalModeTabs(
            mode = localTab,
            trackCount = libraryTracks.size,
            artistCount = artistGroups.size,
            albumCount = albumGroups.size,
            onSelect = { tab ->
                groupKey = null
                localTab = tab
            },
        )
    }

    if (showLicense) {
        BackHandler {
            showLicense = false
            licenseNotice = null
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
            },
        )
        return
    }

    if (showNowPlaying) {
        BackHandler { showNowPlaying = false }
        NowPlayingScreen(
            player = player,
            vm = vm,
            onBack = { showNowPlaying = false },
        )
        return
    }

    if (showFolderPicker) {
        FolderPickerScreen(
            onPick = { path ->
                showFolderPicker = false
                vm.addManualDir(path)
            },
            onBack = { showFolderPicker = false },
        )
        return
    }

    if (showStorage) {
        BackHandler { showStorage = false }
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
            onBack = { showStorage = false },
        )
        return
    }

    if (settingsPage != null) {
        BackHandler { settingsPage = null }
        when (settingsPage) {
            PAGE_EFFECTS -> EffectsScreen(
                effectId = effectId,
                onSelectEffect = { id ->
                    effectId = id
                    prefs.edit().putString(SoundEffects.PREF_KEY, id).apply()
                },
                onBack = { settingsPage = null },
            )
            PAGE_SKIN -> SkinScreen(
                skinId = skinId,
                onSelectSkin = { id ->
                    skinId = id
                    applySkin(id)
                    prefs.edit().putString(KEY_SKIN, id).apply()
                },
                onBack = { settingsPage = null },
            )
            else -> AboutScreen(onBack = { settingsPage = null })
        }
        return
    }

    // Full-screen picker for adding/removing songs of a user playlist.
    val pickerPlaylist = showPickerId?.let { id ->
        playlists.firstOrNull { it.id == id && it.kind == PlaylistKind.USER }
    }
    if (pickerPlaylist != null) {
        BackHandler { showPickerId = null }
        TrackPickerScreen(
            playlist = pickerPlaylist,
            allTracks = lib.allTracks,
            onBack = { showPickerId = null },
            onSave = { tracks ->
                vm.setPlaylistTracks(pickerPlaylist.id, tracks)
                showPickerId = null
            },
        )
        return
    }

    // Hardware / remote back: 艺人/专辑 song list → the grid; grid → 本地音乐 songs tab;
    // playlist detail → 歌单 list; otherwise any second-level page returns to home.
    BackHandler(
        enabled = detailPlaylist != null || dirPlaylist != null || showDirectories ||
            groupPlaylist != null ||
            (page == PAGE_LOCAL && localTab != LOCAL_TAB_SONGS) || page != PAGE_HOME,
    ) {
        when {
            dirPlaylist != null -> dirKey = null
            showDirectories -> showDirectories = false
            detailPlaylist != null -> detailPlaylistId = null
            groupPlaylist != null -> groupKey = null
            page == PAGE_LOCAL && localTab != LOCAL_TAB_SONGS -> resetLocal()
            else -> {
                page = PAGE_HOME
                resetLocal()
            }
        }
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
                ScanScreen(lib.scanMessage)
            } else {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    if (dirPlaylist != null) {
                        DetailPane(
                            playlist = dirPlaylist,
                            player = player,
                            showBack = true,
                            onBack = { dirKey = null },
                            onPlayAll = { vm.playPlaylist(dirPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(dirPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            likedPaths = likedPaths,
                            onToggleLike = { vm.toggleLike(it) },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else if (showDirectories) {
                        DirectoryScreen(
                            directories = directoryGroups,
                            totalTracks = libraryTracks.size,
                            onBack = { showDirectories = false },
                            onOpen = { group ->
                                showDirectories = true
                                dirKey = group.path
                            },
                        )
                    } else if (groupPlaylist != null) {
                        DetailPane(
                            playlist = groupPlaylist,
                            player = player,
                            showBack = true,
                            onBack = { groupKey = null },
                            onPlayAll = { vm.playPlaylist(groupPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(groupPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            likedPaths = likedPaths,
                            onToggleLike = { vm.toggleLike(it) },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else if (detailPlaylist != null) {
                        DetailPane(
                            playlist = detailPlaylist,
                            player = player,
                            showBack = true,
                            onBack = { detailPlaylistId = null },
                            onPlayAll = { vm.playPlaylist(detailPlaylist, 0) },
                            onPlayIndex = { index -> vm.playPlaylist(detailPlaylist, index) },
                            onRescan = { vm.scanLibrary() },
                            onEditTracks = if (detailPlaylist.kind == PlaylistKind.USER) {
                                { showPickerId = detailPlaylist.id }
                            } else null,
                            onRename = if (detailPlaylist.kind == PlaylistKind.USER) {
                                { renameId = detailPlaylist.id }
                            } else null,
                            onDelete = if (detailPlaylist.kind == PlaylistKind.USER || detailPlaylist.imported) {
                                { deleteId = detailPlaylist.id }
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
                                onClearRecent = { vm.clearRecent() },
                                modifier = Modifier.fillMaxSize(),
                            )
                            PAGE_LOCAL -> when (localTab) {
                                LOCAL_TAB_ARTISTS -> ArtistGridScreen(
                                    artists = artistGroups,
                                    totalTracks = libraryTracks.size,
                                    query = artistQuery,
                                    onQueryChange = { artistQuery = it },
                                    onBack = { resetLocal() },
                                    onOpen = { groupKey = LibraryGroups.ARTIST_ID_PREFIX + it.key },
                                    tabs = localTabs,
                                )
                                LOCAL_TAB_ALBUMS -> AlbumGridScreen(
                                    albums = albumGroups,
                                    totalTracks = libraryTracks.size,
                                    query = albumQuery,
                                    onQueryChange = { albumQuery = it },
                                    onBack = { resetLocal() },
                                    onOpen = { groupKey = LibraryGroups.ALBUM_ID_PREFIX + it.key },
                                    tabs = localTabs,
                                )
                                else -> DetailPane(
                                    playlist = allPlaylist,
                                    player = player,
                                    showBack = true,
                                    onBack = {
                                        page = PAGE_HOME
                                        resetLocal()
                                    },
                                    onPlayAll = { vm.playPlaylist(allPlaylist, 0) },
                                    onPlayIndex = { index -> vm.playPlaylist(allPlaylist, index) },
                                    onRescan = { vm.scanLibrary() },
                                    onOpenDirectories = { showDirectories = true },
                                    restricted = lib.restricted,
                                    manualFolders = lib.manualFolders,
                                    scannedRoots = lib.scannedRoots,
                                    onPickUsbFolder = onPickUsbFolder,
                                    onOpenStorage = openStorage,
                                    likedPaths = likedPaths,
                                    onToggleLike = { vm.toggleLike(it) },
                                    tabBar = localTabs,
                                    modifier = Modifier.fillMaxSize(),
                                )
                            }
                            PAGE_PLAYLISTS -> PlaylistHubScreen(
                                playlists = hubPlaylists,
                                player = player,
                                proUnlocked = license.pro,
                                onBack = { page = PAGE_HOME },
                                onCreate = { showCreate = true },
                                onImport = onImport,
                                onOpen = { detailPlaylistId = it },
                                onExport = onExport,
                            )
                            else -> HomeScreen(
                                lib = lib,
                                player = player,
                                licenseShort = license.shortLabel,
                                skinName = (AmberSkins.firstOrNull { it.id == skinId } ?: AmberSkins[0]).name,
                                effectName = (SoundEffects.find(effectId) ?: SoundEffects.OFF).name,
                                onOpenLiked = {
                                    resetLocal()
                                    page = PAGE_LIKED
                                },
                                onOpenRecent = {
                                    resetLocal()
                                    page = PAGE_RECENT
                                },
                                onOpenPlaylists = {
                                    resetLocal()
                                    page = PAGE_PLAYLISTS
                                },
                                onOpenLocal = {
                                    resetLocal()
                                    page = PAGE_LOCAL
                                },
                                onOpenEffects = { settingsPage = PAGE_EFFECTS },
                                onOpenSkin = { settingsPage = PAGE_SKIN },
                                onOpenAbout = { settingsPage = PAGE_ABOUT },
                                onOpenLicense = {
                                    licenseNotice = null
                                    license = licenseStore.status()
                                    showLicense = true
                                },
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                    }
                }
                PlayerBar(player, vm, onExpand = { showNowPlaying = true })
            }
        }
    }

    if (showCreate) {
        CreatePlaylistDialog(
            onDismiss = { showCreate = false },
            onCreate = { name ->
                showCreate = false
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
            onDismiss = { renameId = null },
            onRename = { name ->
                vm.renamePlaylist(renameTarget.id, name)
                renameId = null
            },
        )
    }

    val deleteTarget = deleteId?.let { id ->
        playlists.firstOrNull { it.id == id && (it.kind == PlaylistKind.USER || it.imported) }
    }
    if (deleteTarget != null) {
        DeletePlaylistDialog(
            name = deleteTarget.name,
            onDismiss = { deleteId = null },
            onDelete = {
                vm.deletePlaylist(deleteTarget.id)
                if (detailPlaylistId == deleteTarget.id) {
                    detailPlaylistId = null
                }
                deleteId = null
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

private fun safeFileName(raw: String): String =
    raw.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().take(60).ifBlank { "歌单" }
