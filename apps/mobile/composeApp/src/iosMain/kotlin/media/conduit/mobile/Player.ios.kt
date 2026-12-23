package media.conduit.mobile

import media.conduit.mobile.foundation.LocalScreenReader

import androidx.compose.foundation.background
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.AspectRatio
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.interop.UIKitViewController
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.useContents
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import media.conduit.mobile.account.DiagnosticLogStore
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.foundation.SubtitleStyle
import platform.Foundation.NSLocale
import platform.Foundation.currentLocale
import platform.Foundation.languageCode

private data class IosTrack(
    val id: Int,
    val label: String,
    val language: String,
    val localizedLanguage: String = "",
    val codec: String = "",
    val channels: String = "",
    val channelCount: Int = 0,
    val sampleRate: Int = 0,
    val bitrate: Long = 0,
    val external: Boolean = false,
    val url: String = "",
    val selected: Boolean,
)

@Composable
actual fun PlayerOrientationLock(active: Boolean) {
    val bridge = remember(active) {
        if (active) IosPlayerBridgeFactory.create() else null
    }
    DisposableEffect(bridge) {
        bridge?.setImmersivePlayback(true)
        onDispose {
            bridge?.setImmersivePlayback(false)
            bridge?.destroy()
        }
    }
}

@OptIn(ExperimentalForeignApi::class)
@Composable
actual fun NativePlayer(
    url: String?,
    active: Boolean,
    loadId: String,
    controlsEnabled: Boolean,
    transportEnabled: Boolean,
    presentation: PlaybackPresentation,
    command: SequencedPlaybackCommand?,
    startPositionMs: Long,
    requestHeaders: Map<String, String>,
    subtitles: List<SubtitleItem>,
    subtitlesResolved: Boolean,
    contentLogo: String?,
    contentTitle: String?,
    contentSubtitle: String?,
    contentArtwork: String?,
    hasNextEpisode: Boolean,
    onNextEpisode: () -> Unit,
    hasEpisodes: Boolean,
    hasSources: Boolean,
    touchGestures: Boolean,
    holdToSpeed: Boolean,
    preferredAudioLanguage: String,
    preferredSubtitleLanguage: String,
    secondarySubtitleLanguage: String?,
    onTrackChoice: (TitlePlaybackChoices) -> Unit,
    forcedSubtitlesOnly: Boolean,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    androidPlaybackEngine: AndroidPlaybackEngine,
    playbackTuning: PlaybackTuning,
    onEpisodes: () -> Unit,
    onSources: () -> Unit,
    onControlsVisibilityChanged: (Boolean) -> Unit,
    onOverlayVisibilityChanged: (Boolean) -> Unit,
    onTemporarySpeedChanged: (Boolean) -> Unit,
    onSystemPipChanged: (Boolean) -> Unit,
    onSystemPipAvailabilityChanged: (Boolean) -> Unit,
    interactiveResize: Boolean,
    modifier: Modifier,
    onState: (PlaybackState) -> Unit,
) {
    val currentCallback by rememberUpdatedState(onState)
    val latestControlsCallback by rememberUpdatedState(onControlsVisibilityChanged)
    val latestTemporarySpeedCallback by rememberUpdatedState(onTemporarySpeedChanged)
    val latestPipCallback by rememberUpdatedState(onSystemPipChanged)
    val latestPipAvailabilityCallback by rememberUpdatedState(onSystemPipAvailabilityChanged)
    // The bridge is latched when this native player session is created.
    val bridge = remember { IosPlayerBridgeFactory.create() }
    val density = LocalDensity.current
    val windowSize = LocalWindowInfo.current.containerSize
    val isIpad = with(density) {
        windowSize.width.toDp() >= 600.dp || windowSize.height.toDp() >= 600.dp
    }

    if (bridge == null) {
        LaunchedEffect(Unit) {
            currentCallback(
                PlaybackState(
                    loading = false,
                error = "The selected iOS player is not registered in this build.",
                engine = NativePlaybackEngine.MPVKit,
                ),
            )
        }
        Box(modifier.background(Color.Black), contentAlignment = Alignment.Center) {
            Text(
                "iOS playback is unavailable in this build.",
                color = Color.White.copy(alpha = .72f),
                modifier = Modifier.padding(24.dp),
            )
        }
        return
    }

    val screenReader = LocalScreenReader.current
    val sourceMonitor = remember(bridge) { MpvSourceMonitor() }
    val seekTo: (Long) -> Unit = { position ->
        sourceMonitor.seekTo(position)
        bridge.seekTo(position)
    }
    var controlsVisible by remember(bridge, loadId) { mutableStateOf(true) }
    val seekFeedback = remember(bridge, loadId) { DoubleTapSeekFeedback() }
    var dragging by remember(bridge, loadId) { mutableStateOf(false) }
    var draggedPosition by remember(bridge, loadId) { mutableLongStateOf(0L) }
    var positionMs by remember(bridge, loadId) { mutableLongStateOf(0L) }
    var durationMs by remember(bridge, loadId) { mutableLongStateOf(0L) }
    var playing by remember(bridge, loadId) { mutableStateOf(false) }
    var buffering by remember(bridge, loadId) { mutableStateOf(false) }
    var playbackSpeed by remember(bridge, loadId) { mutableFloatStateOf(1f) }
    var resizeMode by remember(bridge, loadId) { mutableIntStateOf(0) }
    var showRemainingTime by remember(bridge, loadId) { mutableStateOf(false) }
    var trackPanel by remember(bridge, loadId) { mutableStateOf<Int?>(null) }
    var syncByEarOpen by remember(bridge, loadId) { mutableStateOf(false) }
    LaunchedEffect(trackPanel) { onOverlayVisibilityChanged(trackPanel != null) }
    var speedMenuOpen by remember(bridge, loadId) { mutableStateOf(false) }
    var playbackReady by remember(bridge, loadId) { mutableStateOf(false) }
    var audioTracks by remember(bridge, loadId) { mutableStateOf<List<IosTrack>>(emptyList()) }
    var subtitleTracks by remember(bridge, loadId) { mutableStateOf<List<IosTrack>>(emptyList()) }
    var lastDiagnosticPlaybackState by remember(bridge, loadId) { mutableStateOf<String?>(null) }

    val encodedHeaders = remember(requestHeaders) {
        Json.encodeToString<Map<String, String>>(requestHeaders)
    }
    val encodedSubtitles = remember(subtitles) {
        Json.encodeToString(subtitles)
    }

    LaunchedEffect(bridge, windowSize) {
        if (windowSize.width > 1 && windowSize.height > 1) {
            bridge.syncVideoSurfaceLayout(
                width = with(density) { windowSize.width.toDp().value.toDouble() },
                height = with(density) { windowSize.height.toDp().value.toDouble() },
            )
        }
    }

    LaunchedEffect(bridge, loadId, url, encodedHeaders, startPositionMs) {
        showRemainingTime = false
        resizeMode = 0
        playbackReady = false
        url?.takeIf(String::isNotBlank)?.let {
            // Set preferences before mpv opens the asset so its initial
            // stream choice matches the app settings, not the first stream.
            bridge.setPreferredAudioLanguage(iosPreferredLanguageCode(preferredAudioLanguage))
            bridge.setAudioMixingEnabled(playbackTuning.mixAudioWithOtherApps)
            bridge.setSubtitlePreferences(preferredSubtitleLanguage, secondarySubtitleLanguage, subtitlesResolved, forcedSubtitlesOnly)
            bridge.setSubtitleDelay(subtitleDelayMs)
            sourceMonitor.reset(startPositionMs)
            bridge.loadFile(
                url = it,
                loadId = loadId,
                initialPositionMs = startPositionMs.coerceAtLeast(0),
                readAheadSeconds = playbackTuning.boundedReadAheadSeconds ?: 0,
                hardwareDecoding = playbackTuning.hardwareDecoding,
                headersJson = encodedHeaders,
                subtitlesJson = encodedSubtitles,
            )
            if (active) bridge.play() else bridge.pause()
        }
    }

    LaunchedEffect(bridge, playbackTuning.mixAudioWithOtherApps) {
        bridge.setAudioMixingEnabled(playbackTuning.mixAudioWithOtherApps)
    }

    LaunchedEffect(bridge, encodedSubtitles, preferredSubtitleLanguage, secondarySubtitleLanguage, subtitlesResolved, forcedSubtitlesOnly) {
        bridge.updateExternalSubtitles(encodedSubtitles)
        bridge.setSubtitlePreferences(preferredSubtitleLanguage, secondarySubtitleLanguage, subtitlesResolved, forcedSubtitlesOnly)
    }

    LaunchedEffect(bridge, subtitleDelayMs) {
        bridge.setSubtitleDelay(subtitleDelayMs)
    }

    LaunchedEffect(bridge, active) {
        if (active) {
            bridge.play()
        } else {
            bridge.pause()
            bridge.stopPictureInPicture()
        }
    }

    LaunchedEffect(bridge, contentTitle, contentSubtitle, contentArtwork) {
        val title = contentTitle?.trim().orEmpty()
        if (title.isEmpty()) {
            bridge.clearNowPlayingMetadata()
        } else {
            bridge.updateNowPlayingMetadata(title, contentSubtitle, contentArtwork)
        }
    }

    LaunchedEffect(bridge, transportEnabled) { bridge.setTransportEnabled(transportEnabled) }

    LaunchedEffect(bridge, command?.sequence) {
        when (val next = command?.command) {
            is PlaybackCommand.PartyState -> {
                next.seekMs?.let(seekTo)
                bridge.setPlaybackSpeed(next.rate)
                if (next.playing) bridge.play() else bridge.pause()
            }
            PlaybackCommand.Play -> bridge.play()
            PlaybackCommand.Pause -> bridge.pause()
            is PlaybackCommand.SeekTo -> seekTo(next.positionMs.coerceAtLeast(0))
            PlaybackCommand.EnterSystemPip -> bridge.startPictureInPicture()
            PlaybackCommand.RetryVideoOutput -> bridge.retryVideoOutput()
            null -> Unit
        }
    }

    LaunchedEffect(bridge, resizeMode) {
        bridge.setResizeMode(resizeMode)
    }

    LaunchedEffect(bridge, preferredAudioLanguage) {
        bridge.setPreferredAudioLanguage(iosPreferredLanguageCode(preferredAudioLanguage))
    }

    LaunchedEffect(bridge, subtitleStyle) {
        bridge.setSubtitleStyle(subtitleStyle.sizePercent, subtitleStyle.offsetPercent, subtitleStyle.outline)
    }

    LaunchedEffect(controlsVisible) {
        latestControlsCallback(controlsVisible)
    }

    LaunchedEffect(bridge, loadId, presentation) {
        val callback = onState
        while (isActive) {
            if (bridge.getLoadId() != loadId) {
                delay(50)
                continue
            }
            val next = sourceMonitor.check(PlaybackState(
                loading = bridge.getIsLoading(),
                buffering = bridge.getIsBuffering(),
                playing = bridge.getIsPlaying(),
                rate = bridge.getPlaybackSpeed().toDouble(),
                positionMs = bridge.getPositionMs().coerceAtLeast(0),
                durationMs = bridge.getDurationMs().coerceAtLeast(0),
                videoWidth = bridge.getVideoWidth(),
                videoHeight = bridge.getVideoHeight(),
                ended = bridge.getIsEnded(),
                error = bridge.getErrorMessage().ifBlank { null },
                engine = NativePlaybackEngine.MPVKit,
                pipReady = !bridge.getIsLoading() &&
                    bridge.getDurationMs() > 0 &&
                    bridge.getVideoWidth() > 0 &&
                    bridge.getVideoHeight() > 0 &&
                    bridge.getErrorMessage().isBlank(),
            ))
            callback(next)
            val diagnosticState = "loading=${next.loading} buffering=${next.buffering} playing=${next.playing} " +
                "positionMs=${next.positionMs} durationMs=${next.durationMs} video=${next.videoWidth}x${next.videoHeight} " +
                "ended=${next.ended} error=${next.error != null}"
            if (diagnosticState != lastDiagnosticPlaybackState) {
                lastDiagnosticPlaybackState = diagnosticState
                DiagnosticLogStore.debug("playback/state", diagnosticState)
            }
            if (!dragging) positionMs = next.positionMs
            durationMs = next.durationMs
            playbackReady = playbackReady || (
                !next.loading &&
                    !next.buffering &&
                    next.videoWidth > 0 &&
                    next.videoHeight > 0 &&
                    (next.durationMs > 0 || next.playing)
            )
            playing = next.playing
            buffering = next.buffering
            playbackSpeed = bridge.getPlaybackSpeed()
            latestPipAvailabilityCallback(bridge.isPictureInPictureSupported())
            latestPipCallback(bridge.isPictureInPictureActive())
            delay(500)
        }
    }


    LaunchedEffect(bridge, trackPanel) {
        if (trackPanel == null) return@LaunchedEffect
        audioTracks = bridge.readAudioTracks()
        subtitleTracks = bridge.readSubtitleTracks()
        while (isActive) {
            audioTracks = bridge.readAudioTracks()
            subtitleTracks = bridge.readSubtitleTracks()
            delay(500)
        }
    }

    LaunchedEffect(bridge, presentation) {
        // Full-screen playback owns system chrome for the whole session. Keeping
        // it hidden while controls are shown avoids a status-bar flash whenever
        // the user taps to reveal the player overlay.
        bridge.setImmersivePlayback(
            presentation == PlaybackPresentation.FullScreen ||
                presentation == PlaybackPresentation.SystemPip,
        )
    }

    LaunchedEffect(screenReader) { if (screenReader) controlsVisible = true }
    LaunchedEffect(presentation) {
        controlsVisible = presentation != PlaybackPresentation.Mini
    }

    LaunchedEffect(controlsVisible, playing, speedMenuOpen, presentation, screenReader) {
        if (!screenReader && presentation == PlaybackPresentation.FullScreen && controlsVisible && playing && !speedMenuOpen) {
            delay(4_000)
            controlsVisible = false
        }
    }

    DisposableEffect(bridge) {
        onDispose {
            bridge.setImmersivePlayback(false)
            bridge.destroy()
        }
    }

    LaunchedEffect(bridge, interactiveResize) {
        bridge.setInteractiveResize(interactiveResize)
    }

    val doubleTapSlopPx = with(density) { 48.dp.toPx() }
    Box(
        modifier
            .background(Color.Black)
            .pointerInput(bridge, resizeMode) {
                detectTransformGestures { _, _, zoom, _ ->
                    val next = when {
                        zoom > 1.04f -> if (isIpad) 1 else 2
                        zoom < .96f -> 0
                        else -> resizeMode
                    }
                    if (next != resizeMode) resizeMode = next
                }
            }
            .pointerInput(bridge, touchGestures, holdToSpeed, playbackReady, doubleTapSlopPx) {
                detectMovementTolerantPlayerGestures(
                    touchGestures = touchGestures,
                    holdToSpeed = holdToSpeed,
                    holdToSpeedReady = playbackReady,
                    doubleTapSlopPx = doubleTapSlopPx,
                    currentSpeed = bridge::getPlaybackSpeed,
                    setSpeed = bridge::setPlaybackSpeed,
                    onTemporarySpeedChanged = latestTemporarySpeedCallback,
                    onTap = {
                        DiagnosticLogStore.debug("playback/touch", "player surface tap controlsVisible=$controlsVisible")
                        controlsVisible = !controlsVisible
                    },
                    onDoubleTap = { offset ->
                        val forwardTap = offset.x >= size.width / 2f
                        seekFeedback.record(forwardTap)
                        sourceMonitor.seekBy(if (forwardTap) 10_000 else -10_000)
                        bridge.seekBy(if (forwardTap) 10_000 else -10_000)
                    },
                )
            },
    ) {
        UIKitViewController(
            factory = { bridge.createPlayerViewController() },
            modifier = Modifier
                .fillMaxSize()
                .onSizeChanged { size ->
                    if (size.width > 1 && size.height > 1) {
                        bridge.syncVideoSurfaceLayout(
                            width = with(density) { size.width.toDp().value.toDouble() },
                            height = with(density) { size.height.toDp().value.toDouble() },
                        )
                    }
                },
            onResize = { viewController, rect ->
                viewController.view.setFrame(rect)
                rect.useContents {
                    if (size.width > 1 && size.height > 1) {
                        bridge.syncVideoSurfaceLayout(
                            width = size.width,
                            height = size.height,
                        )
                    }
                }
            },
            interactive = false,
        )

        if (controlsEnabled && playbackReady && presentation != PlaybackPresentation.Mini) FadingChrome(controlsVisible, Modifier.fillMaxSize(), FadeMillis) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = .42f)),
            ) {
                Box(Modifier.fillMaxSize()) {
                    if (shouldShowCenterPlaybackControl(dragging, buffering, presentation == PlaybackPresentation.SystemPip)) {
                        FilledIconButton(
                            onClick = {
                                if (!transportEnabled) return@FilledIconButton
                                if (playing) {
                                    bridge.pause()
                                    playing = false
                                } else {
                                    bridge.play()
                                    playing = true
                                }
                                controlsVisible = true
                            },
                            modifier = Modifier.align(Alignment.Center).size(64.dp),
                            colors = IconButtonDefaults.filledIconButtonColors(
                                containerColor = Color.White,
                                contentColor = Color.Black,
                            ),
                        ) {
                            Icon(
                                if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                if (playing) "Pause" else "Play",
                                modifier = Modifier.size(38.dp),
                            )
                        }
                    }
                    if (hasNextEpisode) {
                        FilledIconButton(
                            onClick = { onNextEpisode(); controlsVisible = true },
                            modifier = Modifier.align(Alignment.Center).offset(x = 70.dp).size(52.dp),
                            colors = IconButtonDefaults.filledIconButtonColors(containerColor = Color.Black.copy(alpha = .72f), contentColor = Color.White),
                        ) {
                            Icon(Icons.Rounded.SkipNext, "Next episode", modifier = Modifier.size(30.dp))
                        }
                    }
                }

                Column(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .padding(horizontal = 18.dp, vertical = 14.dp),
                ) {
                    Slider(
                        value = (if (dragging) draggedPosition else positionMs).toFloat(),
                        onValueChange = {
                            dragging = true
                            draggedPosition = it.toLong()
                        },
                        onValueChangeFinished = {
                            seekTo(draggedPosition)
                            positionMs = draggedPosition
                            dragging = false
                            controlsVisible = true
                        },
                        valueRange = 0f..durationMs.coerceAtLeast(1).toFloat(),
                        colors = SliderDefaults.colors(
                            thumbColor = MaterialTheme.colorScheme.primary,
                            activeTrackColor = MaterialTheme.colorScheme.primary,
                            inactiveTrackColor = Color.White.copy(alpha = .35f),
                        ),
                        modifier = Modifier.height(30.dp),
                    )
                    val displayedPosition = if (dragging) draggedPosition else positionMs
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        IosPlayerTimePill(formatPlayerTime(displayedPosition))
                        IosPlayerTimePill(
                            value = if (showRemainingTime) {
                                "-${formatPlayerTime((durationMs - displayedPosition).coerceAtLeast(0))}"
                            } else {
                                formatPlayerTime(durationMs)
                            },
                            onClick = {
                                showRemainingTime = !showRemainingTime
                                controlsVisible = true
                            },
                            contentDescription = if (showRemainingTime) {
                                "Time remaining. Tap to show end time."
                            } else {
                                "End time. Tap to show time remaining."
                            },
                        )
                    }
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceEvenly,
                    ) {
                        val haptics = LocalHapticFeedback.current
                        val speeds = listOf(.5f, .75f, 1f, 1.25f, 1.5f, 2f)
                        Box {
                            IosPlayerBottomAction(
                                Icons.Rounded.Speed,
                                "${playbackSpeed.trimSpeed()}×",
                                onLongClick = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    speedMenuOpen = true
                                    controlsVisible = true
                                },
                            ) {
                                val index = speeds.indexOfFirst { it == playbackSpeed }.takeIf { it >= 0 } ?: 2
                                val next = speeds[(index + 1) % speeds.size]
                                if (transportEnabled) bridge.setPlaybackSpeed(next)
                                playbackSpeed = next
                                controlsVisible = true
                            }
                            DropdownMenu(
                                expanded = speedMenuOpen,
                                onDismissRequest = { speedMenuOpen = false },
                                modifier = Modifier.width(176.dp).background(Color(0xFF151518)),
                                shape = RoundedCornerShape(16.dp),
                                containerColor = Color(0xFF151518),
                                border = BorderStroke(1.dp, Color.White.copy(alpha = .16f)),
                                shadowElevation = 12.dp,
                            ) {
                                Text(
                                    "Playback speed",
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                    color = Color.White.copy(alpha = .58f),
                                    style = MaterialTheme.typography.labelMedium,
                                )
                                speeds.forEach { speed ->
                                    val selected = speed == playbackSpeed
                                    DropdownMenuItem(
                                        modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(10.dp)).background(if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .13f) else Color.Transparent),
                                        text = { Text("${speed.trimSpeed()}×", color = if (selected) Color.White else Color.White.copy(alpha = .78f), fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal) },
                                        trailingIcon = if (selected) {{ Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp)) }} else null,
                                        onClick = {
                                            if (transportEnabled) bridge.setPlaybackSpeed(speed)
                                            playbackSpeed = speed
                                            speedMenuOpen = false
                                            controlsVisible = true
                                        },
                                    )
                                }
                            }
                        }
                        if (isIpad) {
                            IosPlayerBottomAction(
                                Icons.Rounded.AspectRatio,
                                iosResizeModeLabel(resizeMode),
                            ) {
                                resizeMode = nextIosResizeMode(resizeMode)
                                controlsVisible = true
                            }
                        }
                        IosPlayerBottomAction(Icons.Rounded.Headphones, "Audio") {
                            audioTracks = bridge.readAudioTracks()
                            subtitleTracks = bridge.readSubtitleTracks()
                            trackPanel = 0
                            controlsVisible = true
                        }
                        IosPlayerBottomAction(Icons.Rounded.Subtitles, "Subtitles") {
                            audioTracks = bridge.readAudioTracks()
                            subtitleTracks = bridge.readSubtitleTracks()
                            trackPanel = 1
                            controlsVisible = true
                        }
                        if (hasSources) {
                            IosPlayerBottomAction(Icons.Rounded.Tune, "Sources", onClick = onSources)
                        }
                        if (hasEpisodes) {
                            IosPlayerBottomAction(Icons.Rounded.PlaylistPlay, "Episodes", onClick = onEpisodes)
                        }
                    }
                }
            }
        }

        trackPanel?.let { panel ->
            if (panel == 1) {
                IosSubtitlePanel(
                    tracks = subtitleTracks,
                    preferredLanguage = preferredSubtitleLanguage,
                    subtitleStyle = subtitleStyle,
                    onSubtitleStyleChanged = onSubtitleStyleChanged,
                    subtitleDelayMs = subtitleDelayMs,
                    onSubtitleDelayChanged = onSubtitleDelayChanged,
                    onSyncByEar = { trackPanel = null; syncByEarOpen = true },
                    // Auto sync compares the selected add-on subtitle with the video's embedded subtitle timing.
                    onAutoSync = {
                        val selected = bridge.readSubtitleTracks().firstOrNull { it.selected && it.external }
                        autoSyncSubtitle(url, requestHeaders, selected?.url)
                    },
                    onSelect = { trackId ->
                        bridge.selectSubtitleTrack(trackId)
                        val track = subtitleTracks.firstOrNull { it.id == trackId }
                        onTrackChoice(subtitleChoice(track != null, track?.language, track?.label))
                        subtitleTracks = subtitleTracks.map { track ->
                            track.copy(selected = track.id == trackId)
                        }
                    },
                    onDismiss = { trackPanel = null },
                )
            } else {
                IosPlayerTrackPanel(
                    title = "Audio tracks",
                    tracks = audioTracks,
                    selectedId = audioTracks.firstOrNull { it.selected }?.id,
                    allowOff = false,
                    onSelect = { trackId ->
                        bridge.selectAudioTrack(trackId)
                        audioTracks.firstOrNull { it.id == trackId }?.let { onTrackChoice(audioChoice(it.language, it.label)) }
                        trackPanel = null
                    },
                    onDismiss = { trackPanel = null },
                )
            }
        }

        if (syncByEarOpen) {
            SubtitleSyncByEarCard(
                delayMs = subtitleDelayMs,
                onDelayChange = onSubtitleDelayChanged,
                positionMs = { bridge.getCurrentPositionMs().coerceAtLeast(0) },
                onClose = { syncByEarOpen = false },
                modifier = Modifier.align(Alignment.TopCenter).safeDrawingPadding().padding(top = 16.dp, start = 16.dp, end = 16.dp),
            )
        }

        DoubleTapSeekOverlay(
            feedback = seekFeedback,
            modifier = Modifier.matchParentSize(),
        )
    }
}

private fun IosPlayerBridge.readAudioTracks(): List<IosTrack> =
    (0 until getAudioTrackCount()).map { index ->
        IosTrack(
            id = getAudioTrackId(index),
            label = getAudioTrackLabel(index).ifBlank { "Audio ${index + 1}" },
            language = getAudioTrackLang(index),
            localizedLanguage = getAudioTrackLanguageName(index),
            codec = getAudioTrackCodec(index),
            channels = getAudioTrackChannels(index),
            channelCount = getAudioTrackChannelCount(index),
            sampleRate = getAudioTrackSampleRate(index),
            bitrate = getAudioTrackBitrate(index),
            selected = isAudioTrackSelected(index),
        )
    }

private fun IosPlayerBridge.readSubtitleTracks(): List<IosTrack> =
    (0 until getSubtitleTrackCount()).map { index ->
        IosTrack(
            id = getSubtitleTrackId(index),
            label = getSubtitleTrackLabel(index).ifBlank { "Subtitle ${index + 1}" },
            language = getSubtitleTrackLang(index),
            codec = getSubtitleTrackCodec(index),
            external = isSubtitleTrackExternal(index),
            url = getSubtitleTrackUrl(index),
            selected = isSubtitleTrackSelected(index),
        )
    }

@Composable
private fun IosPlayerTimePill(
    value: String,
    onClick: (() -> Unit)? = null,
    contentDescription: String? = null,
) {
    val interactionModifier = if (onClick != null) {
        Modifier
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription?.let { this.contentDescription = it } }
    } else {
        Modifier
    }
    Surface(
        modifier = interactionModifier,
        color = Color.Black.copy(alpha = .65f),
        shape = RoundedCornerShape(18.dp),
        border = androidx.compose.foundation.BorderStroke(1.dp, Color.White.copy(alpha = .22f)),
    ) {
        Text(
            value,
            color = Color.White,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp),
            style = MaterialTheme.typography.labelLarge,
        )
    }
}

private fun nextIosResizeMode(mode: Int): Int = when (mode) {
    0 -> 1
    1 -> 2
    else -> 0
}

private fun iosResizeModeLabel(mode: Int): String = when (mode) {
    1 -> "Fill"
    2 -> "Zoom"
    else -> "Fit"
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun IosPlayerBottomAction(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, label, tint = Color.White)
        Spacer(Modifier.width(5.dp))
        Text(label, color = Color.White, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
private fun BoxScope.IosPlayerTrackPanel(
    title: String,
    tracks: List<IosTrack>,
    selectedId: Int?,
    allowOff: Boolean,
    onSelect: (Int) -> Unit,
    onDismiss: () -> Unit,
) {
    Box(
        Modifier
            .matchParentSize()
            .background(Color.Black.copy(alpha = .32f))
            .clickable(onClick = onDismiss),
    )
    Surface(
        Modifier
            .align(Alignment.Center)
            .fillMaxWidth(.88f)
            .fillMaxHeight(.72f)
            .clickable(onClick = {}),
        color = Color(0xF21A1A1D),
        shape = RoundedCornerShape(22.dp),
        shadowElevation = 20.dp,
    ) {
        Column(Modifier.padding(18.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, color = Color.White, style = MaterialTheme.typography.headlineSmall)
                Spacer(Modifier.weight(1f))
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Rounded.Close, "Close", tint = Color.White)
                }
            }
            if (tracks.isEmpty() && !allowOff) {
                Text("No tracks were reported by mpv yet.", color = Color.White.copy(alpha = .65f))
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (allowOff) {
                        item {
                            IosPlayerTrackRow("Off", selectedId == null) { onSelect(-1) }
                        }
                    }
                    items(tracks, key = { it.id }) { track ->
                        val display = audioTrackDisplay(
                            AudioTrackDisplayInfo(
                                title = track.label,
                                languageCode = track.language,
                                languageName = track.audioLanguageName,
                                codec = track.codec,
                                channels = track.channels,
                                channelCount = track.channelCount.takeIf { it > 0 },
                                sampleRate = track.sampleRate.takeIf { it > 0 },
                                bitrate = track.bitrate.takeIf { it > 0 },
                            ),
                            fallback = "Audio ${track.id}",
                        )
                        IosPlayerAudioTrackRow(
                            display = display,
                            selected = track.id == selectedId,
                            onClick = { onSelect(track.id) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun BoxScope.IosSubtitlePanel(
    tracks: List<IosTrack>,
    preferredLanguage: String,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    onSyncByEar: () -> Unit,
    onAutoSync: suspend () -> SubtitleAutoSyncResult,
    onSelect: (Int) -> Unit,
    onDismiss: () -> Unit,
) {
    val orderedTracks = remember(tracks) {
        tracks.sortedWith(compareBy<IosTrack> { it.external }.thenBy { it.variantName.lowercase() })
    }
    val preferredKey = remember(preferredLanguage) { iosPreferredLanguageCode(preferredLanguage).ifBlank { "und" } }
    val languageGroups = remember(orderedTracks, preferredKey) {
        orderedTracks
            .groupBy { it.languageKey }
            .toList()
            .sortedWith(
                compareBy<Pair<String, List<IosTrack>>> { if (it.first == preferredKey) 0 else 1 }
                    .thenBy { if (it.first == "und") 1 else 0 }
                    .thenBy { it.second.first().languageName },
            )
    }
    val reportedSelectedId = tracks.firstOrNull { it.selected }?.id
    var selectedTrackId by remember(reportedSelectedId) { mutableStateOf(reportedSelectedId) }
    var language by remember(reportedSelectedId, languageGroups) {
        mutableStateOf(
            tracks.firstOrNull { it.id == reportedSelectedId }?.languageKey
                ?: languageGroups.firstOrNull()?.first,
        )
    }
    LaunchedEffect(reportedSelectedId) {
        selectedTrackId = reportedSelectedId
        tracks.firstOrNull { it.id == reportedSelectedId }?.let { language = it.languageKey }
    }

    fun choose(track: IosTrack) {
        language = track.languageKey
        selectedTrackId = track.id
        onSelect(track.id)
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = maxWidth >= 700.dp && maxHeight >= 500.dp
        if (expanded) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = .52f))
                    .clickable(onClick = onDismiss),
            )
        }
        Surface(
            modifier = if (expanded) {
                Modifier.align(Alignment.Center).fillMaxWidth(.9f).fillMaxHeight(.8f)
                    .widthIn(max = 1_100.dp).heightIn(max = 760.dp)
                    .clickable(onClick = {})
            } else {
                Modifier.fillMaxSize()
            },
            color = Color(0xFA0D0C12),
            shape = if (expanded) RoundedCornerShape(24.dp) else RoundedCornerShape(0.dp),
            shadowElevation = if (expanded) 24.dp else 0.dp,
        ) {
          Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text("Subtitles", color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                Spacer(Modifier.weight(1f))
                IconButton(onClick = onDismiss) { Icon(Icons.Rounded.Close, "Close", tint = Color.White, modifier = Modifier.size(30.dp)) }
            }
            Row(
                Modifier.fillMaxWidth().weight(1f).padding(horizontal = 18.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(30.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Subtitle Languages", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(18.dp))
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        item {
                            IosPlayerTrackRow("Disabled", selectedTrackId == null) {
                                selectedTrackId = null
                                onSelect(-1)
                            }
                        }
                        languageGroups.forEach { (code, variants) ->
                            item(code) {
                                IosPlayerTrackRow(
                                    variants.first().languageName,
                                    selectedTrackId != null && language == code,
                                ) { choose(variants.first()) }
                            }
                        }
                    }
                }
                Column(Modifier.weight(1f)) {
                    Text("Subtitle Variants", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(18.dp))
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        orderedTracks.filter { it.languageKey == language }.forEach { track ->
                            item(track.id) {
                                IosPlayerTrackRow(track.variantName, selectedTrackId == track.id) { choose(track) }
                            }
                        }
                    }
                }
                Column(Modifier.weight(1f)) {
                    Text("Subtitle Settings", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.height(18.dp))
                    SubtitleStyleControls(
                        style = subtitleStyle,
                        onChange = onSubtitleStyleChanged,
                        modifier = Modifier.verticalScroll(rememberScrollState()),
                        contentColor = Color.White,
                        delayMs = subtitleDelayMs,
                        onDelayChange = onSubtitleDelayChanged,
                        onSyncByEar = onSyncByEar,
                        onAutoSync = onAutoSync,
                    )
                }
            }
          }
        }
    }
}

private val IosTrack.languageKey: String
    get() = iosSubtitleLanguageKey(language, label)

private val IosTrack.languageName: String
    get() = localizedLanguage.ifBlank {
        languageName(languageKey) ?: label.takeIf { languageKey != "und" }.orEmpty().ifBlank { "Unknown language" }
    }

private val IosTrack.audioLanguageName: String
    get() = localizedLanguage.ifBlank { languageName(languageKey) ?: "Unknown language" }

private val IosTrack.variantName: String
    get() {
        if (external) return "${label.ifBlank { "Add-on subtitle" }} · External"
        val subtitleCodec = codec.trim().takeIf(String::isNotBlank)?.lowercase()
        return subtitleCodec?.let { "${languageName}: $it" } ?: "Embedded"
    }

private fun iosSubtitleLanguageKey(language: String, label: String): String =
    trackLanguageCode(language, label) ?: "und"

/** Language a stored preference asks for on this device; blank when it names none. */
private fun iosPreferredLanguageCode(preference: String): String =
    preferredLanguageCode(preference, NSLocale.currentLocale.languageCode).orEmpty()

@Composable
private fun IosPlayerTrackRow(label: String, selected: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        color = if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .18f) else Color.White.copy(alpha = .05f),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(label, color = Color.White, modifier = Modifier.weight(1f))
            if (selected) Icon(Icons.Rounded.Check, "Selected", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

@Composable
private fun IosPlayerAudioTrackRow(display: AudioTrackDisplay, selected: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        color = if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .18f) else Color.White.copy(alpha = .05f),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(display.primary, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                Text(display.secondary, color = Color.White.copy(alpha = .6f), style = MaterialTheme.typography.bodySmall, maxLines = 1)
            }
            if (selected) Icon(Icons.Rounded.Check, "Selected", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

private fun Float.trimSpeed(): String =
    if (this % 1f == 0f) toInt().toString() else toString().trimEnd('0').trimEnd('.')

private fun formatPlayerTime(milliseconds: Long): String {
    val totalSeconds = (milliseconds / 1_000).coerceAtLeast(0)
    val hours = totalSeconds / 3_600
    val minutes = (totalSeconds % 3_600) / 60
    val seconds = totalSeconds % 60
    return if (hours > 0) {
        "$hours:${minutes.toString().padStart(2, '0')}:${seconds.toString().padStart(2, '0')}"
    } else {
        "$minutes:${seconds.toString().padStart(2, '0')}"
    }
}
