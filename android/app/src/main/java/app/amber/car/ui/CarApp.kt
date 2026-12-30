package app.amber.car.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.VerticalDivider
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
    LaunchedEffect(Unit) {
        vm.messages.collect { snackbar.showSnackbar(it) }
    }

    var selectedId by rememberSaveable { mutableStateOf(Playlist.ID_ALL) }
    var restoredSelection by rememberSaveable { mutableStateOf(false) }
    var showPickerId by rememberSaveable { mutableStateOf<String?>(null) }
    var narrowDetail by rememberSaveable { mutableStateOf(false) }
    var showCreate by remember { mutableStateOf(false) }
    var showSettings by rememberSaveable { mutableStateOf(false) }
    var showLicense by rememberSaveable { mutableStateOf(false) }
    var showStorage by rememberSaveable { mutableStateOf(false) }
    var showFolderPicker by rememberSaveable { mutableStateOf(false) }
    var showNowPlaying by rememberSaveable { mutableStateOf(false) }
    var licenseNotice by rememberSaveable { mutableStateOf<String?>(null) }
    var renameId by remember { mutableStateOf<String?>(null) }
    var deleteId by remember { mutableStateOf<String?>(null) }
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
    val openSettings = { showSettings = true }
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
    val onExport: (Playlist) -> Unit = onExport@{ playlist ->
        if (!license.pro) {
            lockFeature("歌单导出")
            return@onExport
        }
        if (!canPickDocument) {
            scope.launch { snackbar.showSnackbar("此系统没有文件保存界面，无法导出歌单") }
            return@onExport
        }
        pendingExport = playlist
        exportLauncher.launch(safeFileName(playlist.name) + ".m3u8")
    }

    val playlists = lib.playlists
    val selected = playlists.firstOrNull { it.id == selectedId } ?: playlists.firstOrNull()

    // After a cold start, land on the playlist that owns the restored queue so the driver sees
    // (and can resume) the same list they left off on.
    LaunchedEffect(lib.scannedAt, player.queuePlaylistId, playlists) {
        if (!restoredSelection && lib.scannedAt != 0L) {
            val queueId = player.queuePlaylistId
            if (selectedId == Playlist.ID_ALL && queueId != null && playlists.any { it.id == queueId }) {
                selectedId = queueId
            }
            restoredSelection = true
        }
    }

    // Remote / phone back key: close the picker first, then settings, then the narrow detail page.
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

    BackHandler(enabled = showPickerId != null) { showPickerId = null }
    BackHandler(enabled = showPickerId == null && showSettings) { showSettings = false }
    BackHandler(enabled = showPickerId == null && !showSettings && narrowDetail) { narrowDetail = false }

    if (showSettings) {
        SettingsScreen(
            skinId = skinId,
            effectId = effectId,
            onSelectSkin = { id ->
                skinId = id
                applySkin(id)
                prefs.edit().putString(KEY_SKIN, id).apply()
            },
            onSelectEffect = { id ->
                effectId = id
                prefs.edit().putString(SoundEffects.PREF_KEY, id).apply()
            },
            onBack = { showSettings = false },
        )
        return
    }

    // Full-screen picker for adding/removing songs of a user playlist.
    val pickerPlaylist = showPickerId?.let { id ->
        playlists.firstOrNull { it.id == id && it.kind == PlaylistKind.USER }
    }
    if (pickerPlaylist != null) {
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
            if (selected == null) {
                ScanScreen(lib.scanMessage)
            } else {
                androidx.compose.foundation.layout.BoxWithConstraints(
                    Modifier.weight(1f).fillMaxWidth(),
                ) {
                    val wide = maxWidth >= 680.dp
                    val detail: @Composable (Boolean, Modifier) -> Unit = { showBack, modifier ->
                        DetailPane(
                            playlist = selected,
                            player = player,
                            showBack = showBack,
                            onBack = { narrowDetail = false },
                            onPlayAll = { vm.playPlaylist(selected, 0) },
                            onShuffle = { vm.shufflePlay(selected) },
                            onPlayIndex = { index -> vm.playPlaylist(selected, index) },
                            onRescan = { vm.scanLibrary() },
                            onEditTracks = if (selected.kind == PlaylistKind.USER) {
                                { showPickerId = selected.id }
                            } else null,
                            onRename = if (selected.kind == PlaylistKind.USER) {
                                { renameId = selected.id }
                            } else null,
                            onDelete = if (selected.kind == PlaylistKind.USER || selected.imported) {
                                { deleteId = selected.id }
                            } else null,
                            onExport = { onExport(selected) },
                            proUnlocked = license.pro,
                            restricted = lib.restricted,
                            manualFolders = lib.manualFolders,
                            scannedRoots = lib.scannedRoots,
                            onPickUsbFolder = onPickUsbFolder,
                            onOpenStorage = openStorage,
                            modifier = modifier,
                        )
                    }
                    if (wide) {
                        Row(Modifier.fillMaxSize()) {
                            Sidebar(
                                playlists = playlists,
                                selectedId = selected.id,
                                player = player,
                                loading = lib.loading,
                                onSelect = { selectedId = it },
                                onCreate = { showCreate = true },
                                onRescan = { vm.scanLibrary() },
                                onOpenSettings = openSettings,
                                onImport = onImport,
                                proUnlocked = license.pro,
                                onOpenStorage = openStorage,
                                onOpenLicense = {
                                    licenseNotice = null
                                    license = licenseStore.status()
                                    showLicense = true
                                },
                                licenseLabel = "授权激活 · ${license.shortLabel}",
                                modifier = Modifier.width(340.dp).fillMaxHeight(),
                            )
                            VerticalDivider(color = Hairline)
                            detail(false, Modifier.weight(1f).fillMaxHeight())
                        }
                    } else if (!narrowDetail) {
                        Sidebar(
                            playlists = playlists,
                            selectedId = selected.id,
                            player = player,
                            loading = lib.loading,
                            onSelect = {
                                selectedId = it
                                narrowDetail = true
                            },
                            onCreate = { showCreate = true },
                            onRescan = { vm.scanLibrary() },
                            onOpenSettings = openSettings,
                            onImport = onImport,
                            proUnlocked = license.pro,
                            onOpenStorage = openStorage,
                            onOpenLicense = {
                                licenseNotice = null
                                license = licenseStore.status()
                                showLicense = true
                            },
                            licenseLabel = "授权激活 · ${license.shortLabel}",
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        detail(true, Modifier.fillMaxSize())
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
                    selectedId = id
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
                if (selectedId == deleteTarget.id) {
                    selectedId = Playlist.ID_ALL
                    narrowDetail = false
                }
                deleteId = null
            },
        )
    }
}

private const val KEY_SKIN = "skin"

private fun safeFileName(raw: String): String =
    raw.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().take(60).ifBlank { "歌单" }
