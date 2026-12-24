package media.conduit.mobile

import media.conduit.mobile.tv.TvAudioDrawer
import media.conduit.mobile.tv.TvSubtitleDrawer
import media.conduit.mobile.tv.TvTrack
import media.conduit.mobile.foundation.LocalScreenReader

import android.app.Activity
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.SystemClock
import android.util.Log
import android.widget.Toast
import androidx.annotation.OptIn
import androidx.compose.runtime.*
import androidx.compose.foundation.background
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.ui.PlayerView
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.SubtitleView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import media.conduit.mobile.account.DiagnosticLogStore
import media.conduit.mobile.account.SubtitleItem
import media.conduit.mobile.foundation.SubtitleStyle
import media.conduit.mobile.tv.isTelevision
import media.conduit.mobile.tv.tvFocusTrap
import androidx.activity.compose.BackHandler
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import android.net.Uri

internal const val ANDROID_RESIZE_MODE_ZOOM = -1

/** The player and the details screen under it both hold the lock, so only the last one to let go unlocks. */
private var orientationLockHolders = 0

@Composable
actual fun PlayerOrientationLock(active: Boolean) {
    val activity = androidx.compose.ui.platform.LocalContext.current as? Activity
    // A television is always landscape; requesting an orientation would letterbox the app.
    if (activity?.isTelevision() == true) return
    val restoresPortrait = activity?.resources?.configuration?.smallestScreenWidthDp
        ?.let(::shouldRestorePortraitAfterPlayback)
        ?: true
    DisposableEffect(activity, active) {
        if (active) {
            orientationLockHolders += 1
            activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        }
        onDispose {
            if (active && --orientationLockHolders == 0) {
                activity?.requestedOrientation = if (restoresPortrait) {
                    ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
                } else {
                    ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                }
            }
        }
    }
}

@Composable
private fun AndroidPlayerSystemChrome(presentation: PlaybackPresentation) {
    val activity = androidx.compose.ui.platform.LocalContext.current as? MainActivity
    LaunchedEffect(activity, presentation) {
        activity?.setConduitImmersivePlayback(presentation == PlaybackPresentation.FullScreen)
    }
    DisposableEffect(activity) {
        onDispose { activity?.setConduitImmersivePlayback(false) }
    }
}

@OptIn(UnstableApi::class)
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
    val context = androidx.compose.ui.platform.LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val activity = context as? Activity
    AndroidPlayerSystemChrome(presentation)
    val landscape = context.resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
    val windowSize = LocalWindowInfo.current.containerSize
    val isTablet = with(LocalDensity.current) {
        windowSize.width.toDp() >= 600.dp || windowSize.height.toDp() >= 600.dp
    }
    val latestTemporarySpeedCallback by rememberUpdatedState(onTemporarySpeedChanged)
    val latestPipCallback by rememberUpdatedState(onSystemPipChanged)
    val latestPipAvailabilityCallback by rememberUpdatedState(onSystemPipAvailabilityChanged)
    val subtitleDelayUs = remember { java.util.concurrent.atomic.AtomicLong(subtitleDelayMs * 1_000) }
    fun createMedia3Player(): ExoPlayer {
        val http = DefaultHttpDataSource.Factory()
            .setAllowCrossProtocolRedirects(true)
            .setUserAgent("conduit Mobile")
            .setDefaultRequestProperties(requestHeaders)
        val renderers = SubtitleDelayRenderersFactory(context, subtitleDelayUs).setEnableDecoderFallback(true)
        return ExoPlayer.Builder(context, renderers)
            .apply {
                playbackTuning.boundedReadAheadSeconds?.let { seconds ->
                    val targetMs = seconds * 1000
                    setLoadControl(androidx.media3.exoplayer.DefaultLoadControl.Builder()
                        .setBufferDurationsMs(
                            minOf(androidx.media3.exoplayer.DefaultLoadControl.DEFAULT_MIN_BUFFER_MS, targetMs),
                            targetMs,
                            androidx.media3.exoplayer.DefaultLoadControl.DEFAULT_BUFFER_FOR_PLAYBACK_MS,
                            androidx.media3.exoplayer.DefaultLoadControl.DEFAULT_BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS,
                        )
                        .setTargetBufferBytes(64 * 1024 * 1024)
                        .setPrioritizeTimeOverSizeThresholds(false)
                        .build())
                }
            }
            .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(context, http)))
            .build()
            .apply { setAudioAttributes(AudioAttributes.DEFAULT, true) }
    }
    var player by remember(loadId, url, requestHeaders) { mutableStateOf(createMedia3Player()) }
    var activeEngine by remember(loadId, url, requestHeaders, androidPlaybackEngine) {
        mutableStateOf(
            if (androidPlaybackEngine == AndroidPlaybackEngine.Libmpv) {
                NativePlaybackEngine.Libmpv
            } else {
                NativePlaybackEngine.Media3
            },
        )
    }
    var fallbackAttempted by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableStateOf(false) }
    var fallbackReason by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableStateOf<String?>(null) }
    var fallbackStartPositionMs by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableLongStateOf(0L) }
    var media3StartPositionMs by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableLongStateOf(startPositionMs) }
    var fallbackPlaybackSpeed by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableFloatStateOf(1f) }
    var fallbackPlayWhenReady by remember(loadId, url, requestHeaders, androidPlaybackEngine) { mutableStateOf(true) }
    var mpvView by remember(loadId, url, requestHeaders, activeEngine) { mutableStateOf<ConduitMpvView?>(null) }
    var mpvTrackRevision by remember(loadId, url, requestHeaders, activeEngine) { mutableIntStateOf(0) }
    var playbackError by remember(player) { mutableStateOf<String?>(null) }
    val screenReader = LocalScreenReader.current
    var controlsVisible by remember(player) { mutableStateOf(true) }
    var speedMenuOpen by remember(player) { mutableStateOf(false) }
    LaunchedEffect(controlsVisible) { onControlsVisibilityChanged(controlsVisible) }
    var positionMs by remember(player) { mutableLongStateOf(0L) }
    var durationMs by remember(player) { mutableLongStateOf(0L) }
    var playing by remember(player) { mutableStateOf(false) }
    val latestTransportEnabled by rememberUpdatedState(transportEnabled)
    var playbackSpeed by remember(player) { mutableFloatStateOf(1f) }
    var initialLoadComplete by remember(player, activeEngine) { mutableStateOf(false) }
    var firstFrameRendered by remember(player, activeEngine) { mutableStateOf(false) }
    var buffering by remember(player) { mutableStateOf(false) }
    var dragging by remember(player) { mutableStateOf(false) }
    var draggedPosition by remember(player) { mutableFloatStateOf(0f) }
    var trackPanel by remember { mutableStateOf<Int?>(null) }
    var syncByEarOpen by remember { mutableStateOf(false) }
    LaunchedEffect(trackPanel) { onOverlayVisibilityChanged(trackPanel != null) }
    // Android TV draws its own control bar in the session host and calls back through this bridge.
    val engineBridge = LocalPlayerEngineBridge.current
    var tracksRevision by remember { mutableIntStateOf(0) }
    var trackFallback by remember(player) { mutableStateOf<androidx.media3.common.TrackSelectionParameters?>(null) }
    var selectedSubtitleId by remember(loadId, url, requestHeaders) { mutableStateOf<String?>(null) }
    var selectedSubtitleLanguage by remember(loadId, url, requestHeaders) { mutableStateOf<String?>(null) }
    var selectedSubtitleLabel by remember(loadId, url, requestHeaders) { mutableStateOf<String?>(null) }
    var subtitlesEnabled by remember(loadId, url, requestHeaders) { mutableStateOf(true) }
    var manualSubtitleSelection by remember(loadId, url, requestHeaders) { mutableStateOf(false) }
    var lastTrackChangeAt by remember(player) { mutableLongStateOf(0L) }
    var autoAudioSelection by remember(player) { mutableStateOf<String?>(null) }
    var resizeMode by remember(player) { mutableIntStateOf(AspectRatioFrameLayout.RESIZE_MODE_FIT) }
    var showRemainingTime by remember(player) { mutableStateOf(false) }
    val preferredAudioCode = remember(preferredAudioLanguage) { devicePreferredLanguageCode(preferredAudioLanguage) }
    var playerReleased by remember(player) { mutableStateOf(false) }
    var lastDiagnosticPlaybackState by remember(player, activeEngine) { mutableStateOf<String?>(null) }
    val currentNowPlayingControls by rememberUpdatedState(
        AndroidPlayerNowPlayingController.Controls(
            play = play@{
                if (!latestTransportEnabled) return@play
                fallbackPlayWhenReady = true
                if (activeEngine == NativePlaybackEngine.Media3) {
                    if (canStartNativePlayback(active, true, firstFrameRendered)) player.play()
                } else {
                    mpvView?.setPaused(false)
                }
            },
            pause = pause@{
                if (!latestTransportEnabled) return@pause
                fallbackPlayWhenReady = false
                if (activeEngine == NativePlaybackEngine.Media3) player.pause() else mpvView?.setPaused(true)
            },
            seekTo = seek@{ position ->
                if (!latestTransportEnabled) return@seek
                if (activeEngine == NativePlaybackEngine.Media3) player.seekTo(position) else mpvView?.seekTo(position)
            },
            seekBy = seek@{ offset ->
                if (!latestTransportEnabled) return@seek
                if (activeEngine == NativePlaybackEngine.Media3) {
                    player.seekTo((player.currentPosition + offset).coerceAtLeast(0))
                } else {
                    mpvView?.seekBy(offset)
                }
            },
        ),
    )
    val nowPlayingController = remember(context) {
        AndroidPlayerNowPlayingController(context, controls = { currentNowPlayingControls })
    }

    LaunchedEffect(nowPlayingController, contentTitle, contentSubtitle, contentArtwork) {
        nowPlayingController.updateMetadata(contentTitle, contentSubtitle, contentArtwork)
    }

    DisposableEffect(nowPlayingController) {
        onDispose { nowPlayingController.release() }
    }

    DisposableEffect(player) {
        onDispose {
            if (!playerReleased) player.release()
        }
    }

    fun releaseMedia3Player() {
        if (!playerReleased) {
            player.release()
            playerReleased = true
        }
    }

    fun fallbackToLibmpv(reason: String) {
        val transition = beginLibmpvFallback(
            PlaybackEngineSession(androidPlaybackEngine, activeEngine, fallbackAttempted, fallbackReason),
            reason,
        )
        if (transition == null) {
            player.pause()
            playbackError = sanitizePlaybackError(reason)
            return
        }
        fallbackAttempted = transition.fallbackAttempted
        fallbackReason = transition.fallbackReason
        fallbackStartPositionMs = fallbackPositionMs(player.currentPosition, media3StartPositionMs)
        media3StartPositionMs = fallbackStartPositionMs
        fallbackPlaybackSpeed = player.playbackParameters.speed
        (activity as? MainActivity)?.exitConduitPictureInPicture()
        releaseMedia3Player()
        playbackError = null
        initialLoadComplete = false
        firstFrameRendered = false
        activeEngine = transition.activeEngine
    }

    DisposableEffect(player, url, activeEngine) {
        if (activeEngine != NativePlaybackEngine.Media3) return@DisposableEffect onDispose {}
        var resumed = false
        val listener = object : Player.Listener {
            override fun onPlayerError(error: androidx.media3.common.PlaybackException) {
                val fallback = trackFallback
                if (fallback != null && SystemClock.elapsedRealtime() - lastTrackChangeAt < 8_000) {
                    val restorePosition = player.currentPosition.coerceAtLeast(0)
                    player.trackSelectionParameters = fallback
                    trackFallback = null
                    playbackError = null
                    player.prepare()
                    player.seekTo(restorePosition)
                    if (canStartNativePlayback(active, fallbackPlayWhenReady, firstFrameRendered)) {
                        player.play()
                    } else {
                        player.pause()
                    }
                    Toast.makeText(context, "That track is not supported on this device. Restored the previous audio selection.", Toast.LENGTH_LONG).show()
                    return
                }
                val message = when (error.errorCode) {
                    androidx.media3.common.PlaybackException.ERROR_CODE_DECODING_FAILED,
                    androidx.media3.common.PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
                    -> "This device cannot decode this stream's video format. Try a 1080p H.264/AVC stream or a physical device with HEVC support."
                    else -> sanitizePlaybackError(
                        error.cause?.message ?: error.message ?: "Media3 could not play this stream.",
                    )
                }
                fallbackToLibmpv(message)
            }
            override fun onTracksChanged(tracks: Tracks) {
                tracksRevision++
                val textGroups = tracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }
                val selectedText = textGroups
                    .flatMap { group -> (0 until group.length).map { index -> group to index } }
                    .firstOrNull { (group, index) -> group.isTrackSelected(index) }
                val languageMatches = selectedSubtitleLanguage?.let { language ->
                    textGroups
                        .flatMap { group -> (0 until group.length).map { index -> group to index } }
                        .filter { (group, index) ->
                            group.isTrackSupported(index) &&
                                sameLanguage(group.getTrackFormat(index).language, language)
                        }
                } ?: emptyList()
                val labelMatches = selectedSubtitleLabel?.let { label ->
                    textGroups
                        .flatMap { group -> (0 until group.length).map { index -> group to index } }
                        .filter { (group, index) ->
                            group.isTrackSupported(index) && group.getTrackFormat(index).label == label
                        }
                } ?: emptyList()
                val requestedText = selectedSubtitleId?.let { id ->
                    textGroups
                        .flatMap { group -> (0 until group.length).map { index -> group to index } }
                        .firstOrNull { (group, index) ->
                            group.isTrackSupported(index) && group.getTrackFormat(index).id == id
                        }
                } ?: labelMatches.firstOrNull() ?: languageMatches.firstOrNull()
                if (!subtitlesEnabled) {
                    if (C.TRACK_TYPE_TEXT !in player.trackSelectionParameters.disabledTrackTypes) {
                        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                            .clearOverridesOfType(C.TRACK_TYPE_TEXT)
                            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                            .build()
                    }
                } else if (requestedText != null && !requestedText.first.isTrackSelected(requestedText.second)) {
                    player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                        .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
                        .clearOverridesOfType(C.TRACK_TYPE_TEXT)
                        .addOverride(TrackSelectionOverride(requestedText.first.mediaTrackGroup, requestedText.second))
                        .build()
                } else if (manualSubtitleSelection) {
                    selectedText
                        ?.let { (group, index) -> group.getTrackFormat(index) }
                        ?.let { format ->
                            format.id
                                ?.takeIf { id -> subtitles.any { subtitleSelectionKey(it) == id } }
                                ?.let { id -> selectedSubtitleId = id }
                            selectedSubtitleLanguage = format.language ?: selectedSubtitleLanguage
                            selectedSubtitleLabel = format.label ?: selectedSubtitleLabel
                            subtitlesEnabled = true
                        }
                }
                val audio = tracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }
                if (audio.isNotEmpty() && audio.none { group -> (0 until group.length).any(group::isTrackSupported) }) {
                    fallbackToLibmpv("Media3 could not decode any audio track in this stream.")
                } else {
                    val candidates = audio.flatMap { group -> (0 until group.length).filter(group::isTrackSupported).map { index -> group to index } }
                    val best = candidates.maxByOrNull { (group, index) -> audioTrackScore(group.getTrackFormat(index), preferredAudioCode) }
                    val selected = candidates.firstOrNull { (group, index) -> group.isTrackSelected(index) }
                    if (best != null && audioTrackScore(best.first.getTrackFormat(best.second), preferredAudioCode) > (selected?.let { audioTrackScore(it.first.getTrackFormat(it.second), preferredAudioCode) } ?: Int.MIN_VALUE)) {
                        val key = "${best.first.mediaTrackGroup.id}:${best.second}"
                        if (autoAudioSelection != key) {
                            autoAudioSelection = key
                            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverridesOfType(C.TRACK_TYPE_AUDIO).addOverride(TrackSelectionOverride(best.first.mediaTrackGroup, best.second)).build()
                        }
                    }
                }
            }
            override fun onPlaybackStateChanged(state: Int) {
                if (state == Player.STATE_READY && !resumed) {
                    resumed = true
                    initialLoadComplete = true
                    val duration = player.duration.coerceAtLeast(0)
                    if (media3StartPositionMs > 0 && media3StartPositionMs < duration - 5_000) player.seekTo(media3StartPositionMs)
                    // From here the player knows the position, even after seeking back past the start.
                    media3StartPositionMs = 0L
                }
            }
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                (activity as? MainActivity)?.updateConduitPictureInPictureParams()
            }
            override fun onVideoSizeChanged(videoSize: androidx.media3.common.VideoSize) {
                (activity as? MainActivity)?.updateConduitPipVideoSize(videoSize.width, videoSize.height)
            }
            override fun onRenderedFirstFrame() {
                firstFrameRendered = true
                if (canStartNativePlayback(active, fallbackPlayWhenReady, firstFrameRendered)) {
                    player.play()
                }
            }
        }
        player.addListener(listener)
        if (url != null) {
            val item = MediaItem.Builder().setUri(url).apply {
                val lower = url.lowercase().substringBefore('#')
                when {
                    ".m3u8" in lower || "format=m3u8" in lower -> setMimeType(MimeTypes.APPLICATION_M3U8)
                    ".mpd" in lower || "format=mpd" in lower -> setMimeType(MimeTypes.APPLICATION_MPD)
                    ".ism" in lower || ".isml" in lower -> setMimeType(MimeTypes.APPLICATION_SS)
                }
                setSubtitleConfigurations(media3SubtitleConfigurations(subtitles))
            }.build()
            player.setMediaItem(item)
            preferredAudioCode?.let { code -> player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().setPreferredAudioLanguages(code).build() }
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build()
            player.setPlaybackSpeed(fallbackPlaybackSpeed)
            player.prepare()
            player.playWhenReady = false
        }
        onDispose {
            player.removeListener(listener)
        }
    }
    LaunchedEffect(player, url, activeEngine, androidPlaybackEngine, firstFrameRendered, fallbackAttempted) {
        if (activeEngine != NativePlaybackEngine.Media3 || androidPlaybackEngine != AndroidPlaybackEngine.Automatic || url.isNullOrBlank()) return@LaunchedEffect
        if (firstFrameRendered || fallbackAttempted) return@LaunchedEffect
        delay(AndroidPlaybackStartupTimeoutMs)
        if (activeEngine == NativePlaybackEngine.Media3 &&
            shouldFallbackAfterStartup(AndroidPlaybackStartupTimeoutMs, firstFrameRendered, fallbackAttempted)
        ) {
            fallbackToLibmpv("Media3 did not render a first frame within 10 seconds.")
        }
    }
    DisposableEffect(player, mpvView, activity, activeEngine) {
        val mainActivity = activity as? MainActivity
        if (activeEngine == NativePlaybackEngine.Media3) {
            mainActivity?.attachConduitPipSession(
                isPlaying = { player.isPlaying },
                togglePlayback = { if (latestTransportEnabled) { if (player.isPlaying) player.pause() else player.play() } },
                onModeChanged = { latestPipCallback(it) },
            )
        } else if (mpvView != null) {
            mainActivity?.attachConduitPipSession(
                isPlaying = { mpvView?.snapshot()?.playing == true },
                togglePlayback = { if (latestTransportEnabled) mpvView?.let { view -> view.setPaused(view.snapshot().playing) } },
                onModeChanged = { latestPipCallback(it) },
            )
        }
        onDispose { mainActivity?.detachConduitPipSession() }
    }
    LaunchedEffect(activity) {
        latestPipAvailabilityCallback(
            android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O &&
                context.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_PICTURE_IN_PICTURE),
        )
    }
    DisposableEffect(player, lifecycle, activeEngine, mpvView, nowPlayingController) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && shouldPauseAndroidPlaybackOnStop(
                    isInPictureInPicture = activity?.isInPictureInPictureMode == true,
                    activityIsFinishing = activity?.isFinishing == true,
                    hasActiveNowPlayingSession = nowPlayingController.isActive,
                )
            ) {
                if (activeEngine == NativePlaybackEngine.Media3) player.pause() else mpvView?.setPaused(true)
            }
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    LaunchedEffect(loadId, mpvView, url, requestHeaders, activeEngine) {
        val view = mpvView ?: return@LaunchedEffect
        if (activeEngine != NativePlaybackEngine.Libmpv || url.isNullOrBlank()) return@LaunchedEffect
        withContext(Dispatchers.IO) {
            view.loadSource(
                loadId = loadId,
                url = url,
                requestHeaders = requestHeaders,
                subtitles = subtitles,
                startPositionMs = fallbackStartPositionMs.takeIf { it > 0 } ?: startPositionMs,
                playWhenReady = active && (fallbackReason == null || fallbackPlayWhenReady),
                preferredAudioLanguage = preferredAudioLanguage,
                preferredSubtitleLanguage = preferredSubtitleLanguage,
                playbackSpeed = fallbackPlaybackSpeed,
                selectedSubtitleId = selectedSubtitleId.takeIf { manualSubtitleSelection },
                selectedSubtitleLanguage = selectedSubtitleLanguage.takeIf { manualSubtitleSelection },
                selectedSubtitleLabel = selectedSubtitleLabel.takeIf { manualSubtitleSelection },
                subtitlesEnabled = subtitlesEnabled,
                secondarySubtitleLanguage = secondarySubtitleLanguage,
                subtitlesResolved = subtitlesResolved,
                forcedSubtitlesOnly = forcedSubtitlesOnly,
            )
        }
    }
    LaunchedEffect(mpvView, subtitles, subtitlesResolved, activeEngine, preferredSubtitleLanguage, secondarySubtitleLanguage, forcedSubtitlesOnly) {
        if (activeEngine == NativePlaybackEngine.Libmpv) {
            mpvView?.updateExternalSubtitles(subtitles)
            mpvView?.updateSubtitlePreferences(preferredSubtitleLanguage, secondarySubtitleLanguage, subtitlesResolved, forcedSubtitlesOnly)
        }
    }
    LaunchedEffect(mpvView, activeEngine, subtitleDelayMs) {
        if (activeEngine == NativePlaybackEngine.Libmpv) mpvView?.setSubtitleDelay(subtitleDelayMs)
    }
    LaunchedEffect(player, subtitleDelayMs) {
        val delayUs = subtitleDelayMs * 1_000
        if (subtitleDelayUs.getAndSet(delayUs) == delayUs) return@LaunchedEffect
        // Let repeated presses settle before the seek that refreshes the shifted text renderer.
        delay(400)
        if (activeEngine == NativePlaybackEngine.Media3 && player.playbackState != Player.STATE_IDLE &&
            C.TRACK_TYPE_TEXT !in player.trackSelectionParameters.disabledTrackTypes
        ) {
            player.seekTo(player.currentPosition)
        }
    }
    LaunchedEffect(player, subtitles, activeEngine) {
        if (activeEngine != NativePlaybackEngine.Media3) return@LaunchedEffect
        val item = player.currentMediaItem ?: return@LaunchedEffect
        val configurations = media3SubtitleConfigurations(subtitles)
        if (item.localConfiguration?.subtitleConfigurations != configurations) {
            // replaceMediaItem keeps the existing source when the video URI is
            // unchanged, which drops add-on subtitles that arrive after loading
            // (e.g. right after a source switch). Setting the item rebuilds the
            // source with them and keeps the playback position.
            player.setMediaItem(item.buildUpon().setSubtitleConfigurations(configurations).build(), false)
        }
    }
    LaunchedEffect(player, activeEngine, tracksRevision, initialLoadComplete, subtitles, subtitlesResolved, preferredSubtitleLanguage, secondarySubtitleLanguage, forcedSubtitlesOnly, manualSubtitleSelection) {
        if (activeEngine != NativePlaybackEngine.Media3 || manualSubtitleSelection || !initialLoadComplete) return@LaunchedEffect
        val tracks = player.currentTracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }
            .flatMap { group -> (0 until group.length).filter(group::isTrackSupported).map { index -> group to index } }
        val candidates = tracks.map { (group, index) ->
            val format = group.getTrackFormat(index)
            SubtitleCandidate(format.id ?: "embedded:${group.mediaTrackGroup.id}:$index", format.language, format.label,
                embedded = subtitles.none { subtitleSelectionKey(it) == format.id },
                forced = format.selectionFlags and C.SELECTION_FLAG_FORCED != 0)
        } + subtitles.map { SubtitleCandidate(subtitleSelectionKey(it), it.lang, it.addonName, embedded = false) }
        when (val decision = preferredSubtitle(candidates, preferredSubtitleLanguage, secondarySubtitleLanguage,
            java.util.Locale.getDefault().language, embeddedReady = true, addonsReady = subtitlesResolved,
            forcedOnly = forcedSubtitlesOnly)) {
            SubtitleDecision.Wait -> Unit
            SubtitleDecision.Off -> {
                if (C.TRACK_TYPE_TEXT !in player.trackSelectionParameters.disabledTrackTypes) {
                    player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                        .clearOverridesOfType(C.TRACK_TYPE_TEXT).setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build()
                }
            }
            is SubtitleDecision.Select -> {
                val chosen = tracks.firstOrNull { (group, index) ->
                    val format = group.getTrackFormat(index)
                    (format.id ?: "embedded:${group.mediaTrackGroup.id}:$index") == decision.track
                } ?: return@LaunchedEffect
                if (chosen.first.isTrackSelected(chosen.second) && tracks.count { it.first.isTrackSelected(it.second) } == 1) return@LaunchedEffect
                player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                    .clearOverridesOfType(C.TRACK_TYPE_TEXT).setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
                    .addOverride(TrackSelectionOverride(chosen.first.mediaTrackGroup, chosen.second)).build()
            }
        }
    }
    LaunchedEffect(activeEngine, active, mpvView, firstFrameRendered) {
        if (activeEngine == NativePlaybackEngine.Media3) {
            if (canStartNativePlayback(active, fallbackPlayWhenReady, firstFrameRendered)) {
                player.play()
            } else {
                player.pause()
            }
        } else {
            mpvView?.setPaused(!(active && (fallbackReason == null || fallbackPlayWhenReady)))
        }
    }
    LaunchedEffect(loadId, player, mpvView, landscape, activeEngine, nowPlayingController) {
        val callback = onState
        while (true) {
            // A reused view still holds the previous video's state until this load begins.
            if (activeEngine == NativePlaybackEngine.Libmpv && mpvView?.let { it.snapshotLoadId != loadId } == true) {
                delay(50)
                continue
            }
            val mpvSnapshot = if (activeEngine == NativePlaybackEngine.Libmpv) {
                mpvView?.let { view -> withContext(Dispatchers.IO) { view.refreshSnapshot() } }
            } else {
                null
            }
            val next = if (mpvSnapshot != null) {
                mpvTrackRevision = mpvSnapshot.trackRevision
                firstFrameRendered = mpvSnapshot.firstFrameRendered
                initialLoadComplete = !mpvSnapshot.loading
                playbackError = mpvSnapshot.error?.let { error ->
                    combinedPlaybackError(fallbackReason, error)
                }
                PlaybackState(
                    loading = mpvSnapshot.loading,
                    buffering = mpvSnapshot.buffering,
                    playing = mpvSnapshot.playing,
                    rate = mpvView?.playbackSpeed()?.toDouble() ?: 1.0,
                    positionMs = mpvSnapshot.positionMs,
                    durationMs = mpvSnapshot.durationMs,
                    videoWidth = mpvSnapshot.videoWidth,
                    videoHeight = mpvSnapshot.videoHeight,
                    ended = mpvSnapshot.ended,
                    error = playbackError,
                    pipReady = landscape &&
                        !mpvSnapshot.loading &&
                        !mpvSnapshot.buffering &&
                        mpvSnapshot.firstFrameRendered &&
                        mpvSnapshot.videoWidth > 0 &&
                        mpvSnapshot.videoHeight > 0 &&
                        mpvSnapshot.durationMs > 0 &&
                        mpvSnapshot.error == null,
                    engine = NativePlaybackEngine.Libmpv,
                    fallbackReason = fallbackReason,
                ).let { mpvView?.sourceMonitor?.check(it) ?: it }
            } else {
                val isBuffering = initialLoadComplete && player.playbackState == Player.STATE_BUFFERING
                val playerPipReady = landscape &&
                    initialLoadComplete &&
                    firstFrameRendered &&
                    player.videoSize.width > 0 &&
                    player.videoSize.height > 0 &&
                    player.duration > 0 &&
                    playbackError == null
                PlaybackState(
                    loading = !initialLoadComplete,
                    buffering = isBuffering,
                    playing = player.isPlaying,
                    rate = player.playbackParameters.speed.toDouble(),
                    positionMs = player.currentPosition.coerceAtLeast(0),
                    durationMs = player.duration.coerceAtLeast(0),
                    videoWidth = player.videoSize.width,
                    videoHeight = player.videoSize.height,
                    ended = player.playbackState == Player.STATE_ENDED,
                    error = playbackError,
                    pipReady = playerPipReady,
                    engine = NativePlaybackEngine.Media3,
                    fallbackReason = fallbackReason,
                )
            }
            callback(next)
            nowPlayingController.syncPlayback(
                AndroidNowPlayingSnapshot(
                    loading = next.loading || next.buffering,
                    playing = next.playing,
                    ended = next.ended,
                    positionMs = next.positionMs,
                    durationMs = next.durationMs,
                    playbackSpeed = mpvSnapshot?.playbackSpeed ?: player.playbackParameters.speed,
                ),
            )
            val diagnosticState = "engine=${next.engine} loading=${next.loading} buffering=${next.buffering} " +
                "playing=${next.playing} positionMs=${next.positionMs} durationMs=${next.durationMs} " +
                "video=${next.videoWidth}x${next.videoHeight} ended=${next.ended} error=${next.error != null}"
            if (diagnosticState != lastDiagnosticPlaybackState) {
                lastDiagnosticPlaybackState = diagnosticState
                DiagnosticLogStore.debug("playback/state", diagnosticState)
            }
            if (!dragging) positionMs = next.positionMs
            durationMs = next.durationMs
            playing = next.playing
            buffering = next.buffering
            playbackSpeed = mpvSnapshot?.playbackSpeed ?: player.playbackParameters.speed
            (activity as? MainActivity)?.updateConduitPipVideoSize(next.videoWidth, next.videoHeight)
            (activity as? MainActivity)?.updateConduitPipReadiness(next.pipReady)
            (activity as? MainActivity)?.updateConduitPictureInPictureParams()
            delay(500)
        }
    }

    fun retryAutomaticFromLibmpv() {
        val view = mpvView ?: return
        val transition = retryPlaybackEngine(
            PlaybackEngineSession(androidPlaybackEngine, activeEngine, fallbackAttempted, fallbackReason),
        )
        if (transition.activeEngine != NativePlaybackEngine.Media3) return
        val retryPositionMs = view.resumePositionMs()
        media3StartPositionMs = retryPositionMs
        fallbackStartPositionMs = retryPositionMs
        fallbackPlaybackSpeed = view.playbackSpeed()
        fallbackPlayWhenReady = view.playWhenReady()
        fallbackAttempted = transition.fallbackAttempted
        fallbackReason = transition.fallbackReason
        playbackError = null
        initialLoadComplete = false
        firstFrameRendered = false
        player = createMedia3Player()
        activeEngine = NativePlaybackEngine.Media3
    }

    LaunchedEffect(command?.sequence) {
        when (val next = command?.command) {
            is PlaybackCommand.PartyState -> {
                fallbackPlayWhenReady = next.playing
                fallbackPlaybackSpeed = next.rate
                if (activeEngine == NativePlaybackEngine.Media3) {
                    next.seekMs?.let(player::seekTo)
                    player.setPlaybackSpeed(next.rate)
                    if (next.playing && canStartNativePlayback(active, true, firstFrameRendered)) player.play() else player.pause()
                } else {
                    next.seekMs?.let { mpvView?.seekTo(it) }
                    mpvView?.setPlaybackSpeed(next.rate)
                    mpvView?.setPaused(!next.playing)
                }
            }
            PlaybackCommand.Play -> {
                fallbackPlayWhenReady = true
                if (activeEngine == NativePlaybackEngine.Media3) {
                    if (canStartNativePlayback(active, fallbackPlayWhenReady, firstFrameRendered)) player.play() else player.pause()
                } else {
                    mpvView?.setPaused(false)
                }
            }
            PlaybackCommand.Pause -> {
                fallbackPlayWhenReady = false
                if (activeEngine == NativePlaybackEngine.Media3) player.pause() else mpvView?.setPaused(true)
            }
            is PlaybackCommand.SeekTo -> if (activeEngine == NativePlaybackEngine.Media3) player.seekTo(next.positionMs.coerceAtLeast(0)) else mpvView?.seekTo(next.positionMs.coerceAtLeast(0))
            PlaybackCommand.EnterSystemPip -> (activity as? MainActivity)?.enterConduitPictureInPicture()
            PlaybackCommand.RetryVideoOutput -> {
                playbackError = null
                initialLoadComplete = false
                firstFrameRendered = false
                if (activeEngine == NativePlaybackEngine.Media3) {
                    media3StartPositionMs = fallbackPositionMs(player.currentPosition, media3StartPositionMs)
                    fallbackPlaybackSpeed = player.playbackParameters.speed
                    fallbackPlayWhenReady = player.playWhenReady
                    trackFallback = null
                    releaseMedia3Player()
                    player = createMedia3Player()
                } else {
                    val session = PlaybackEngineSession(androidPlaybackEngine, activeEngine, fallbackAttempted, fallbackReason)
                    if (retryPlaybackEngine(session).activeEngine == NativePlaybackEngine.Media3) {
                        retryAutomaticFromLibmpv()
                    } else {
                        mpvView?.let { view ->
                            withContext(Dispatchers.IO) {
                                view.retry(
                                    loadId = loadId,
                                    selectedSubtitleId = selectedSubtitleId,
                                    selectedSubtitleLanguage = selectedSubtitleLanguage,
                                    selectedSubtitleLabel = selectedSubtitleLabel,
                                    subtitlesEnabled = subtitlesEnabled,
                                )
                            }
                        }
                    }
                }
            }
            null -> Unit
        }
    }
    LaunchedEffect(screenReader) { if (screenReader) controlsVisible = true }
    LaunchedEffect(presentation) {
        controlsVisible = presentation == PlaybackPresentation.FullScreen
    }
    LaunchedEffect(mpvView, resizeMode, activeEngine) {
        if (activeEngine == NativePlaybackEngine.Libmpv) {
            mpvView?.let { view -> withContext(Dispatchers.IO) { view.applyResizeMode(resizeMode) } }
        }
    }
    val shownSubtitleStyle = if (engineBridge?.controlsShown == true) {
        subtitleStyle.copy(offsetPercent = maxOf(subtitleStyle.offsetPercent, TvControlsSubtitleOffset))
    } else {
        subtitleStyle
    }
    LaunchedEffect(mpvView, shownSubtitleStyle, activeEngine) {
        if (activeEngine == NativePlaybackEngine.Libmpv) mpvView?.applySubtitleStyle(shownSubtitleStyle)
    }
    LaunchedEffect(controlsVisible, playing, speedMenuOpen, screenReader) {
        if (!screenReader && controlsVisible && playing && !speedMenuOpen) {
            delay(4_000)
            controlsVisible = false
        }
    }

    val holdToSpeedReady = firstFrameRendered && durationMs > 0
    val temporarySpeedChanged: (Boolean) -> Unit = { activeSpeed ->
        Log.d(
            "ConduitPlayer",
            "temporary speed active=$activeSpeed ready=$holdToSpeedReady firstFrame=$firstFrameRendered durationMs=$durationMs",
        )
        latestTemporarySpeedCallback(activeSpeed)
    }
    val doubleTapSlopPx = with(LocalDensity.current) { 48.dp.toPx() }
    val currentSpeed: () -> Float = { if (activeEngine == NativePlaybackEngine.Media3) player.playbackParameters.speed else mpvView?.playbackSpeed() ?: playbackSpeed }
    val setPlaybackSpeed: (Float) -> Unit = speed@{ speed -> if (!transportEnabled) return@speed; if (activeEngine == NativePlaybackEngine.Media3) player.setPlaybackSpeed(speed) else mpvView?.setPlaybackSpeed(speed) }
    val seekTo: (Long) -> Unit = seek@{ position -> if (!transportEnabled) return@seek; if (activeEngine == NativePlaybackEngine.Media3) player.seekTo(position) else mpvView?.seekTo(position) }
    val seekBy: (Long) -> Unit = seek@{ offset -> if (!transportEnabled) return@seek; if (activeEngine == NativePlaybackEngine.Media3) player.seekTo((player.currentPosition + offset).coerceAtLeast(0L)) else mpvView?.seekBy(offset) }
    val seekFeedback = remember(player) { DoubleTapSeekFeedback() }
    val togglePlayback: () -> Unit = toggle@{
        if (!transportEnabled) return@toggle
        if (activeEngine == NativePlaybackEngine.Media3) {
            fallbackPlayWhenReady = !playing
            if (canStartNativePlayback(active, fallbackPlayWhenReady, firstFrameRendered)) player.play() else player.pause()
        } else {
            val nextPlaying = !playing
            mpvView?.setPaused(!nextPlaying)
            playing = nextPlaying
        }
    }
    val playbackSpeeds = listOf(.5f, .75f, 1f, 1.25f, 1.5f, 2f)
    val cyclePlaybackSpeed = {
        val current = currentSpeed()
        val index = playbackSpeeds.indexOfFirst { it == current }.takeIf { it >= 0 } ?: 2
        playbackSpeed = playbackSpeeds[(index + 1) % playbackSpeeds.size]
        setPlaybackSpeed(playbackSpeed)
    }
    if (engineBridge != null) {
        SideEffect {
            engineBridge.openAudio = { trackPanel = C.TRACK_TYPE_AUDIO }
            engineBridge.openSubtitles = { trackPanel = C.TRACK_TYPE_TEXT }
            engineBridge.cycleSpeed = cyclePlaybackSpeed
            engineBridge.cycleScale = { resizeMode = nextAndroidResizeMode(resizeMode) }
            engineBridge.speedLabel = "$playbackSpeed×"
            engineBridge.scaleLabel = androidResizeModeLabel(resizeMode)
            engineBridge.panelOpen = trackPanel != null || syncByEarOpen
        }
        BackHandler(enabled = trackPanel != null) { trackPanel = null }
    }
    Box(modifier.background(Color.Black).pointerInput(player, activeEngine, resizeMode) { detectTransformGestures { _, _, zoom, _ ->
        val next = when { zoom > 1.04f -> ANDROID_RESIZE_MODE_ZOOM; zoom < .96f -> AspectRatioFrameLayout.RESIZE_MODE_FIT; else -> resizeMode }
        if (next != resizeMode) resizeMode = next
    } }) {
        if (activeEngine == NativePlaybackEngine.Libmpv) {
            AndroidView(
                factory = { viewContext ->
                    ConduitMpvView.create(viewContext, playbackTuning).apply {
                        layoutParams = android.view.ViewGroup.LayoutParams(-1, -1)
                        installObservers {}
                        mpvView = this
                        (activity as? MainActivity)?.setConduitPipSourceView(this)
                    }
                },
                update = {
                    mpvView = it
                    (activity as? MainActivity)?.setConduitPipSourceView(it)
                },
                onRelease = {
                    if (mpvView === it) mpvView = null
                    runCatching { it.destroySafely() }
                },
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            AndroidView(
                factory = { PlayerView(it).apply { this.player = player; useController = false; setShowBuffering(PlayerView.SHOW_BUFFERING_NEVER); keepScreenOn = true; (activity as? MainActivity)?.setConduitPipSourceView(this) } },
                update = {
                    it.player = player
                    it.resizeMode = if (resizeMode == ANDROID_RESIZE_MODE_ZOOM) AspectRatioFrameLayout.RESIZE_MODE_ZOOM else resizeMode
                    val scale = if (resizeMode == ANDROID_RESIZE_MODE_ZOOM) 1.15f else 1f
                    it.scaleX = scale
                    it.scaleY = scale
                    it.subtitleView?.applySubtitleStyle(shownSubtitleStyle, presentation == PlaybackPresentation.FullScreen)
                    (activity as? MainActivity)?.setConduitPipSourceView(it)
                },
                modifier = Modifier.fillMaxSize(),
            )
        }
        // Keep the gesture recognizer in a Compose layer above SurfaceView. A
        // SurfaceView can consume the initial down event before a parent
        // pointerInput modifier sees it, which breaks hold-to-speed on Android.
        // The visible controls are a later sibling, so their clicks still win.
        Box(
            Modifier
                .fillMaxSize()
                .pointerInput(player, activeEngine, touchGestures, holdToSpeed, holdToSpeedReady) {
                    detectMovementTolerantPlayerGestures(
                        touchGestures = touchGestures,
                        holdToSpeed = holdToSpeed,
                        holdToSpeedReady = holdToSpeedReady,
                        doubleTapSlopPx = doubleTapSlopPx,
                        currentSpeed = currentSpeed,
                        setSpeed = setPlaybackSpeed,
                        onTemporarySpeedChanged = temporarySpeedChanged,
                        onTap = { controlsVisible = !controlsVisible },
                        onDoubleTap = { offset ->
                            val forwardTap = offset.x >= size.width / 2f
                            seekFeedback.record(forwardTap)
                            seekBy(if (forwardTap) 10_000L else -10_000L)
                        },
                    )
                },
        )
        if (engineBridge == null && controlsEnabled && presentation == PlaybackPresentation.FullScreen) FadingChrome(controlsVisible, Modifier.fillMaxSize(), FadeMillis) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = .42f))) {
                val portraitLayout = !landscape
                val timelineAvailable = durationMs > 0
                Box(Modifier.fillMaxSize()) {
                    if (shouldShowCenterPlaybackControl(dragging, buffering)) {
                        FilledIconButton(onClick = { togglePlayback(); controlsVisible = true }, modifier = Modifier.align(Alignment.Center).size(64.dp), colors = IconButtonDefaults.filledIconButtonColors(containerColor = Color.White, contentColor = Color.Black)) {
                            Icon(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (playing) "Pause" else "Play", modifier = Modifier.size(38.dp))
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
                Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 6.dp, bottom = if (portraitLayout) 66.dp else 14.dp), verticalArrangement = Arrangement.spacedBy(0.dp)) {
                    Slider(
                        enabled = timelineAvailable && transportEnabled,
                        value = if (dragging) draggedPosition else positionMs.toFloat(),
                        onValueChange = { dragging = true; draggedPosition = it },
                        onValueChangeFinished = { seekTo(draggedPosition.toLong()); dragging = false; controlsVisible = true },
                        valueRange = 0f..durationMs.coerceAtLeast(1).toFloat(),
                        colors = SliderDefaults.colors(thumbColor = MaterialTheme.colorScheme.primary, activeTrackColor = MaterialTheme.colorScheme.primary, inactiveTrackColor = Color.White.copy(.35f)), modifier = Modifier.height(30.dp),
                    )
                    val displayedPosition = if (dragging) draggedPosition.toLong() else positionMs
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        PlayerTimePill(formatPlayerTime(displayedPosition))
                        PlayerTimePill(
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
                    if (!portraitLayout) Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceEvenly) {
                        val haptics = LocalHapticFeedback.current
                        val speeds = playbackSpeeds
                        Box {
                            PlayerBottomAction(
                                Icons.Rounded.Speed,
                                "$playbackSpeed×",
                                landscape,
                                onLongClick = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    speedMenuOpen = true
                                    controlsVisible = true
                                },
                            ) {
                                cyclePlaybackSpeed()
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
                                        text = { Text("$speed×", color = if (selected) Color.White else Color.White.copy(alpha = .78f), fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal) },
                                        trailingIcon = if (selected) {{ Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp)) }} else null,
                                        onClick = {
                                            setPlaybackSpeed(speed)
                                            playbackSpeed = speed
                                            speedMenuOpen = false
                                            controlsVisible = true
                                        },
                                    )
                                }
                            }
                        }
                        if (isTablet) PlayerBottomAction(Icons.Rounded.AspectRatio, androidResizeModeLabel(resizeMode), landscape) {
                            resizeMode = nextAndroidResizeMode(resizeMode)
                            controlsVisible = true
                        }
                        PlayerBottomAction(Icons.Rounded.Headphones, "Audio", landscape) { trackPanel = C.TRACK_TYPE_AUDIO; controlsVisible = false }
                        PlayerBottomAction(Icons.Rounded.Subtitles, "Subtitles", landscape) { trackPanel = C.TRACK_TYPE_TEXT; controlsVisible = false }
                        if (hasSources) PlayerBottomAction(Icons.Rounded.Tune, "Sources", landscape, onClick = onSources)
                        if (hasEpisodes) PlayerBottomAction(Icons.Rounded.PlaylistPlay, "Episodes", landscape, onClick = onEpisodes)
                    }
                }
                if (portraitLayout && hasEpisodes) IconButton(onClick = onEpisodes, modifier = Modifier.align(Alignment.BottomEnd).padding(end = 14.dp, bottom = 8.dp).background(Color.Black.copy(.58f), CircleShape)) { Icon(Icons.Rounded.PlaylistPlay, "Episodes", tint = Color.White) }
            }
        }
        // Auto sync compares the selected add-on subtitle with the video's embedded subtitle timing.
        val autoSync: suspend () -> SubtitleAutoSyncResult = {
            val selectedKey = if (activeEngine == NativePlaybackEngine.Libmpv) {
                mpvView?.tracks("sub")?.firstOrNull(MpvTrack::selected)?.selectionKey
            } else {
                player.currentTracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }.firstNotNullOfOrNull { group ->
                    (0 until group.length).firstOrNull(group::isTrackSelected)?.let { group.getTrackFormat(it).id }
                }
            }
            // Media3 prefixes side-loaded track IDs with their source index, such as "1:".
            val subtitle = subtitles.firstOrNull { subtitleSelectionKey(it).let { key -> key == selectedKey || selectedKey?.endsWith(":$key") == true } }
            autoSyncSubtitle(url, requestHeaders, subtitle?.url)
        }
        trackPanel?.let { type ->
            val panelFocus = remember { FocusRequester() }
            val panelGroup = remember { FocusRequester() }
            if (engineBridge != null) {
                // Start on the selected track; fall back to the panel's first control.
                LaunchedEffect(type) { if (!panelFocus.requestFocusWhenReady()) panelGroup.requestFocus() }
            }
            CompositionLocalProvider(LocalInitialFocus provides panelFocus.takeIf { engineBridge != null }) {
            Box(if (engineBridge != null) Modifier.fillMaxSize().focusRequester(panelGroup).tvFocusTrap() else Modifier.fillMaxSize()) {
            if (activeEngine == NativePlaybackEngine.Libmpv) {
                mpvView?.let {
                    MpvTrackPanel(
                        view = it,
                        type = type,
                        revision = mpvTrackRevision,
                        preferredSubtitleLanguage = preferredSubtitleLanguage,
                        subtitleStyle = subtitleStyle,
                        onSubtitleStyleChanged = onSubtitleStyleChanged,
                        subtitleDelayMs = subtitleDelayMs,
                        onSubtitleDelayChanged = onSubtitleDelayChanged,
                        onSyncByEar = { trackPanel = null; syncByEarOpen = true },
                        onAutoSync = autoSync,
                        onSubtitleSelectionChanged = { id, language, label, enabled ->
                            manualSubtitleSelection = true
                            selectedSubtitleId = id
                            selectedSubtitleLanguage = language
                            selectedSubtitleLabel = label
                            subtitlesEnabled = enabled
                            onTrackChoice(subtitleChoice(enabled, language, label))
                        },
                        onAudioSelected = { track -> onTrackChoice(audioChoice(track.language, track.label)) },
                        onDismiss = { trackPanel = null },
                    )
                }
            } else {
                @Suppress("UNUSED_EXPRESSION") tracksRevision
                PlayerTrackPanel(
                    player = player,
                    // The player is one object throughout, so only this tells the panel that a choice took effect.
                    tracks = player.currentTracks,
                    type = type,
                    preferredSubtitleLanguage = devicePreferredLanguageCode(preferredSubtitleLanguage),
                    subtitleStyle = subtitleStyle,
                    onSubtitleStyleChanged = onSubtitleStyleChanged,
                    subtitleDelayMs = subtitleDelayMs,
                    onSubtitleDelayChanged = onSubtitleDelayChanged,
                    onSyncByEar = { trackPanel = null; syncByEarOpen = true },
                    onAutoSync = autoSync,
                    onBeforeSelection = { trackFallback = player.trackSelectionParameters; lastTrackChangeAt = SystemClock.elapsedRealtime() },
                    onSubtitleSelectionChanged = { id, language, enabled ->
                        manualSubtitleSelection = true
                        selectedSubtitleId = id
                        selectedSubtitleLanguage = language
                        selectedSubtitleLabel = null
                        subtitlesEnabled = enabled
                        onTrackChoice(subtitleChoice(enabled, language, null))
                    },
                    onAudioSelected = { format -> onTrackChoice(audioChoice(format.language, format.label)) },
                    onDismiss = { trackPanel = null },
                )
            }
            }
            }
        }
        if (syncByEarOpen) {
            BackHandler { syncByEarOpen = false }
            SubtitleSyncByEarCard(
                delayMs = subtitleDelayMs,
                onDelayChange = onSubtitleDelayChanged,
                positionMs = {
                    if (activeEngine == NativePlaybackEngine.Libmpv) mpvView?.currentPositionMs() ?: 0L
                    else player.currentPosition.coerceAtLeast(0L)
                },
                onClose = { syncByEarOpen = false },
                modifier = Modifier.align(Alignment.TopCenter).safeDrawingPadding().padding(top = 16.dp, start = 16.dp, end = 16.dp),
                focusOnOpen = engineBridge != null,
            )
        }

        DoubleTapSeekOverlay(
            feedback = seekFeedback,
            modifier = Modifier.matchParentSize(),
        )
    }
}

private fun media3SubtitleConfigurations(subtitles: List<SubtitleItem>) = subtitles.map { subtitle ->
    val lower = subtitle.url.substringBefore('?').lowercase()
    val mime = when {
        lower.endsWith(".vtt") -> MimeTypes.TEXT_VTT
        lower.endsWith(".ass") || lower.endsWith(".ssa") -> MimeTypes.TEXT_SSA
        lower.endsWith(".ttml") || lower.endsWith(".xml") -> MimeTypes.APPLICATION_TTML
        else -> MimeTypes.APPLICATION_SUBRIP
    }
    val language = subtitle.lang?.let { java.util.Locale.forLanguageTag(it.replace('_', '-')).displayLanguage } ?: "Subtitle"
    MediaItem.SubtitleConfiguration.Builder(Uri.parse(subtitle.url))
        .setId(subtitleSelectionKey(subtitle)).setMimeType(mime).setLanguage(subtitle.lang)
        .setLabel("$language · ${subtitle.addonName ?: "Add-on"}").build()
}

/** Language a stored preference asks for on this device. */
internal fun devicePreferredLanguageCode(preference: String): String? =
    preferredLanguageCode(preference, java.util.Locale.getDefault().language)

private fun audioTrackScore(format: androidx.media3.common.Format, preferredLanguage: String?): Int {
    val language = trackLanguageCode(format.language)
    val label = format.label.orEmpty().lowercase()
    val commentary = format.roleFlags and C.ROLE_FLAG_COMMENTARY != 0 || "commentary" in label || "description" in label
    return (if (preferredLanguage != null && language == preferredLanguage) 1_000 else 0) +
        (if (!commentary) 200 else -500) +
        (if (format.selectionFlags and C.SELECTION_FLAG_DEFAULT != 0) 40 else 0) +
        (format.channelCount.takeIf { it > 0 } ?: 0)
}

private fun androidAudioLanguageName(format: androidx.media3.common.Format): String {
    format.language?.takeIf(String::isNotBlank)?.let { language ->
        return java.util.Locale.forLanguageTag(language.replace('_', '-'))
            .displayLanguage
            .replaceFirstChar(Char::uppercase)
    }
    val code = trackLanguageCode(null, format.label)
    return code?.let { java.util.Locale.forLanguageTag(it).displayLanguage.replaceFirstChar(Char::uppercase) }
        ?: "Unknown language"
}

private fun androidAudioTrackDisplay(format: androidx.media3.common.Format, index: Int): AudioTrackDisplay = audioTrackDisplay(
    AudioTrackDisplayInfo(
        title = format.label.orEmpty(),
        languageCode = format.language,
        languageName = androidAudioLanguageName(format),
        codec = format.codecs ?: format.sampleMimeType,
        channelCount = format.channelCount.takeIf { it > 0 },
        sampleRate = format.sampleRate.takeIf { it > 0 },
        bitrate = (format.averageBitrate.takeIf { it > 0 } ?: format.peakBitrate.takeIf { it > 0 })?.toLong(),
    ),
    fallback = "Audio track ${index + 1}",
)

@Composable
private fun PlayerTimePill(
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
    Surface(modifier = interactionModifier, color = Color.Black.copy(.65f), shape = RoundedCornerShape(18.dp), border = androidx.compose.foundation.BorderStroke(1.dp, Color.White.copy(.22f))) {
        Text(value, color = Color.White, modifier = Modifier.padding(horizontal = 12.dp, vertical = 5.dp), style = MaterialTheme.typography.labelLarge)
    }
}

/** Subtitle offset, as a percentage of the video height, that clears the title, timeline, and buttons on TV. */
private const val TvControlsSubtitleOffset = 26

/**
 * Matches the mpv players on iOS, desktop, and Android: white text with no
 * background box and an optional black outline. libass sizes mpv's 54 scaled
 * pixels by the font's full line height, so its glyphs match Media3 text at 6%
 * of the video height rather than 54/720. mpv's `sub-pos` 95 plus its default
 * bottom margin lands at about 9% padding here. The inline player keeps text
 * proportionally smaller.
 */
@OptIn(UnstableApi::class)
private fun SubtitleView.applySubtitleStyle(style: SubtitleStyle, fullScreen: Boolean) {
    setFractionalTextSize((if (fullScreen) .06f else .039f) * style.scale)
    setBottomPaddingFraction(.09f + style.offsetPercent / 100f)
    setStyle(
        CaptionStyleCompat(
            android.graphics.Color.WHITE,
            android.graphics.Color.TRANSPARENT,
            android.graphics.Color.TRANSPARENT,
            if (style.outline) CaptionStyleCompat.EDGE_TYPE_OUTLINE else CaptionStyleCompat.EDGE_TYPE_NONE,
            android.graphics.Color.BLACK,
            null,
        ),
    )
}

private fun nextAndroidResizeMode(mode: Int): Int = when (mode) {
    AspectRatioFrameLayout.RESIZE_MODE_FIT -> AspectRatioFrameLayout.RESIZE_MODE_ZOOM
    AspectRatioFrameLayout.RESIZE_MODE_ZOOM -> ANDROID_RESIZE_MODE_ZOOM
    else -> AspectRatioFrameLayout.RESIZE_MODE_FIT
}

private fun androidResizeModeLabel(mode: Int): String = when (mode) {
    AspectRatioFrameLayout.RESIZE_MODE_ZOOM -> "Fill"
    ANDROID_RESIZE_MODE_ZOOM -> "Zoom"
    else -> "Fit"
}

@Composable
private fun BoxScope.PlayerTrackPanel(
    player: ExoPlayer,
    tracks: Tracks,
    type: Int,
    preferredSubtitleLanguage: String?,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    onSyncByEar: () -> Unit,
    onAutoSync: suspend () -> SubtitleAutoSyncResult,
    onBeforeSelection: () -> Unit,
    onSubtitleSelectionChanged: (String?, String?, Boolean) -> Unit,
    onAudioSelected: (Format) -> Unit,
    onDismiss: () -> Unit,
) {
    val groups = tracks.groups.filter { it.type == type }
    val context = androidx.compose.ui.platform.LocalContext.current
    val options = groups.flatMap { group -> (0 until group.length).map { index -> PlayerTrackOption(group, index) } }
    val selectedOption = options.firstOrNull { it.group.isTrackSelected(it.index) }
    var subtitlePage by remember { mutableStateOf("overview") }
    var chosenLanguage by remember(selectedOption?.languageKey) { mutableStateOf(selectedOption?.languageKey ?: options.firstOrNull { it.supported }?.languageKey) }
    fun select(option: PlayerTrackOption, close: Boolean) {
        onBeforeSelection()
        if (type == C.TRACK_TYPE_TEXT) onSubtitleSelectionChanged(option.trackId, option.languageKey, true)
        if (type == C.TRACK_TYPE_AUDIO) onAudioSelected(option.group.getTrackFormat(option.index))
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().setTrackTypeDisabled(type, false).clearOverridesOfType(type).addOverride(TrackSelectionOverride(option.group.mediaTrackGroup, option.index)).build()
        chosenLanguage = option.languageKey
        if (close) onDismiss() else subtitlePage = "overview"
    }
    fun turnSubtitlesOff() {
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverridesOfType(type).setTrackTypeDisabled(type, true).build()
        onSubtitleSelectionChanged(null, null, false)
    }
    if (LocalPlayerEngineBridge.current != null) {
        if (type == C.TRACK_TYPE_AUDIO) {
            TvAudioDrawer(
                options.mapIndexed { index, option ->
                    val display = androidAudioTrackDisplay(option.group.getTrackFormat(option.index), index)
                    TvTrack(option.key, option.languageKey, option.languageName, display.primary, display.secondary, option.selected, option.supported) { select(option, false) }
                },
                onDismiss,
            )
        } else {
            TvSubtitleDrawer(
                options.map { option ->
                    TvTrack(option.key, option.languageKey, option.languageName, option.variantName, null, option.selected, option.supported) { select(option, false) }
                },
                preferredLanguage = preferredSubtitleLanguage,
                onOff = ::turnSubtitlesOff,
            ) {
                SubtitleStyleControls(
                    subtitleStyle, onSubtitleStyleChanged, Modifier.verticalScroll(rememberScrollState()), contentColor = Color.White,
                    delayMs = subtitleDelayMs, onDelayChange = onSubtitleDelayChanged, onSyncByEar = onSyncByEar, onAutoSync = onAutoSync,
                )
            }
        }
        return
    }
    if (type == C.TRACK_TYPE_TEXT) {
        FullscreenSubtitlePanel(player, options, selectedOption, subtitleStyle, onSubtitleStyleChanged, subtitleDelayMs, onSubtitleDelayChanged, onSyncByEar, onAutoSync, onBeforeSelection, onSubtitleSelectionChanged, onDismiss)
        return
    }
    Surface(modifier = Modifier.align(Alignment.CenterEnd).fillMaxHeight().fillMaxWidth(.48f), color = Color(0xF21A1A1D), shape = RoundedCornerShape(topStart = 28.dp, bottomStart = 28.dp), shadowElevation = 18.dp) {
        Column(Modifier.padding(20.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (type == C.TRACK_TYPE_TEXT && subtitlePage != "overview") IconButton(onClick = { subtitlePage = "overview" }) { Icon(Icons.Rounded.ArrowBack, "Back", tint = Color.White) }
                Text(if (type == C.TRACK_TYPE_AUDIO) "Audio" else when (subtitlePage) { "language" -> "Subtitle language"; "variant" -> "Subtitle variant"; else -> "Subtitles" }, color = Color.White, style = MaterialTheme.typography.headlineSmall)
                Spacer(Modifier.weight(1f)); IconButton(onClick = onDismiss, modifier = Modifier.focusRing(CircleShape, Color.White)) { Icon(Icons.Rounded.Close, "Close", tint = Color.White) }
            }
            Text(if (type == C.TRACK_TYPE_AUDIO) "Choose an audio language" else when (subtitlePage) { "language" -> "A compatible variant is selected automatically"; "variant" -> "Override the selected variant"; else -> "Language, variant, and appearance" }, color = Color.White.copy(.6f))
            Spacer(Modifier.height(14.dp))
            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (type == C.TRACK_TYPE_TEXT && subtitlePage == "overview") {
                    item { PlayerTrackRow("Off", selectedOption == null) { turnSubtitlesOff(); onDismiss() } }
                    item { PlayerTrackRow("Language  ·  ${selectedOption?.languageName ?: "Choose"}", false) { subtitlePage = "language" } }
                    item { PlayerTrackRow("Variant  ·  ${selectedOption?.variantName ?: "Automatic"}", false, selectedOption != null) { subtitlePage = "variant" } }
                    item { PlayerTrackRow("Subtitle settings  ·  Managed by Android", false) { Toast.makeText(context, "Subtitle appearance follows your Android caption preferences.", Toast.LENGTH_LONG).show() } }
                } else if (type == C.TRACK_TYPE_TEXT && subtitlePage == "language") {
                    options.distinctBy(PlayerTrackOption::languageKey).forEach { option ->
                        item(option.languageKey) { PlayerTrackRow(option.languageName, option.languageKey == selectedOption?.languageKey, option.supported) { select(options.firstOrNull { it.languageKey == option.languageKey && it.supported } ?: option, false) } }
                    }
                } else if (type == C.TRACK_TYPE_TEXT && subtitlePage == "variant") {
                    options.filter { it.languageKey == chosenLanguage }.forEach { option ->
                        item("${option.languageKey}:${option.index}:${option.group.mediaTrackGroup.id}") { PlayerTrackRow(listOf(option.variantName, if (!option.supported) "Unsupported on this device" else "").filter { it.isNotBlank() }.joinToString(" · "), option.selected, option.supported) { select(option, false) } }
                    }
                } else groups.forEach { group ->
                    items((0 until group.length).toList()) { index ->
                        val format = group.getTrackFormat(index)
                        val supported = group.isTrackSupported(index)
                        val display = androidAudioTrackDisplay(format, index)
                        PlayerAudioTrackRow(display, group.isTrackSelected(index), supported) {
                            select(PlayerTrackOption(group, index), true)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun BoxScope.FullscreenSubtitlePanel(
    player: ExoPlayer,
    options: List<PlayerTrackOption>,
    selected: PlayerTrackOption?,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    onSyncByEar: () -> Unit,
    onAutoSync: suspend () -> SubtitleAutoSyncResult,
    onBeforeSelection: () -> Unit,
    onSubtitleSelectionChanged: (String?, String?, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    var language by remember(selected?.languageKey) { mutableStateOf(selected?.languageKey ?: options.firstOrNull { it.supported }?.languageKey) }
    var selectedTrackKey by remember(selected?.key) { mutableStateOf(selected?.key) }
    LaunchedEffect(selected?.key) { selectedTrackKey = selected?.key }
    fun choose(option: PlayerTrackOption) { onBeforeSelection(); onSubtitleSelectionChanged(option.trackId, option.languageKey, true); language = option.languageKey; selectedTrackKey = option.key; player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false).clearOverridesOfType(C.TRACK_TYPE_TEXT).addOverride(TrackSelectionOverride(option.group.mediaTrackGroup, option.index)).build() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = maxWidth >= 700.dp && maxHeight >= 500.dp
        if (expanded) Box(Modifier.fillMaxSize().background(Color.Black.copy(.52f)).onTap(onDismiss))
        Surface(
            modifier = if (expanded) {
                Modifier.align(Alignment.Center).fillMaxWidth(.9f).fillMaxHeight(.8f)
                    .widthIn(max = 1_100.dp).heightIn(max = 760.dp).onTap {}
            } else Modifier.fillMaxSize(),
            color = Color(0xFA0D0C22),
            shape = if (expanded) RoundedCornerShape(24.dp) else RoundedCornerShape(0.dp),
            shadowElevation = if (expanded) 24.dp else 0.dp,
        ) {
          Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text("Subtitles", color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = androidx.compose.ui.text.font.FontWeight.Bold)
                Spacer(Modifier.weight(1f))
                IconButton(onClick = onDismiss, modifier = Modifier.focusRing(CircleShape, Color.White)) { Icon(Icons.Rounded.Close, "Close", tint = Color.White, modifier = Modifier.size(30.dp)) }
            }
            Row(Modifier.fillMaxWidth().weight(1f).padding(horizontal = 18.dp, vertical = 10.dp), horizontalArrangement = Arrangement.spacedBy(30.dp)) {
                Column(Modifier.weight(1f)) { Text("Subtitle Languages", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = androidx.compose.ui.text.font.FontWeight.Bold); Spacer(Modifier.height(18.dp)); LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) { item { PlayerTrackRow("Disabled", selectedTrackKey == null) { selectedTrackKey = null; onSubtitleSelectionChanged(null, null, false); player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverridesOfType(C.TRACK_TYPE_TEXT).setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build() } }; options.distinctBy(PlayerTrackOption::languageKey).forEach { option -> item(option.languageKey) { PlayerTrackRow(option.languageName, selectedTrackKey != null && language == option.languageKey, option.supported) { val best = options.firstOrNull { it.languageKey == option.languageKey && it.supported } ?: option; choose(best) } } } } }
                Column(Modifier.weight(1f)) { Text("Subtitle Variants", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = androidx.compose.ui.text.font.FontWeight.Bold); Spacer(Modifier.height(18.dp)); LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) { options.filter { it.languageKey == language }.forEach { option -> item(option.key) { PlayerTrackRow(option.variantName, option.key == selectedTrackKey, option.supported) { choose(option) } } } } }
                Column(Modifier.weight(1f)) { Text("Subtitle Settings", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = androidx.compose.ui.text.font.FontWeight.Bold); Spacer(Modifier.height(18.dp)); SubtitleStyleControls(subtitleStyle, onSubtitleStyleChanged, Modifier.verticalScroll(rememberScrollState()), contentColor = Color.White, delayMs = subtitleDelayMs, onDelayChange = onSubtitleDelayChanged, onSyncByEar = onSyncByEar, onAutoSync = onAutoSync) }
            }
          }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PlayerBottomAction(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    showLabel: Boolean,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = if (showLabel) 10.dp else 6.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, label, tint = Color.White)
        if (showLabel) { Spacer(Modifier.width(6.dp)); Text(label, color = Color.White) }
    }
}

private data class PlayerTrackOption(val group: Tracks.Group, val index: Int) {
    private val format get() = group.getTrackFormat(index)
    val supported get() = group.isTrackSupported(index)
    val selected get() = group.isTrackSelected(index)
    val key get() = "${group.mediaTrackGroup.id}:$index"
    val trackId get() = format.id
    private val labelLanguage get() = format.label?.substringBefore('(')?.substringBefore('[')?.trim()?.lowercase()
    val languageKey get() = format.language?.takeIf { it.isNotBlank() }?.substringBefore('-') ?: when (labelLanguage) { "english" -> "en"; "spanish", "español" -> "es"; "german", "deutsch" -> "de"; "arabic", "العربية" -> "ar"; "japanese", "日本語" -> "ja"; "indonesian", "bahasa indonesia" -> "id"; "french", "français" -> "fr"; "italian", "italiano" -> "it"; "portuguese", "português" -> "pt"; else -> labelLanguage ?: "und" }
    val languageName get() = languageKey.takeUnless { it == "und" }?.let { java.util.Locale.forLanguageTag(it).displayLanguage.replaceFirstChar(Char::uppercase) } ?: format.label ?: "Unknown language"
    val variantName get(): String {
        val label = format.label?.trim().orEmpty()
        if ('·' in label) return label.substringAfter('·').trim().ifBlank { "Add-on subtitle" }
        val normalizedLabel = label.substringBefore('(').trim().lowercase()
        val languageOnly = normalizedLabel in setOf("english", "spanish", "español", "german", "deutsch", "arabic", "japanese", "turkish", "zh", "chinese", "indonesian", "french", "italian", "portuguese")
        return if (label.isBlank() || languageOnly) "Embedded" else "$label · Embedded"
    }
}

@Composable
private fun PlayerTrackRow(label: String, selected: Boolean, enabled: Boolean = true, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Surface(onClick = onClick, enabled = enabled, modifier = modifier.focusRing(RoundedCornerShape(14.dp), Color.White).initialFocus(selected), color = if (selected) MaterialTheme.colorScheme.primary.copy(.18f) else Color.White.copy(.06f), shape = RoundedCornerShape(14.dp), border = if (selected) androidx.compose.foundation.BorderStroke(1.dp, MaterialTheme.colorScheme.primary) else null) {
        Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.CenterVertically) { Text(label, color = Color.White.copy(if (enabled) 1f else .38f), modifier = Modifier.weight(1f)); if (selected) Icon(Icons.Rounded.CheckCircle, null, tint = MaterialTheme.colorScheme.primary) else if (!enabled) Icon(Icons.Rounded.Block, null, tint = Color.White.copy(.35f)) }
    }
}

@Composable
private fun PlayerAudioTrackRow(
    display: AudioTrackDisplay,
    selected: Boolean,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Surface(onClick = onClick, enabled = enabled, modifier = modifier.focusRing(RoundedCornerShape(14.dp), Color.White).initialFocus(selected), color = if (selected) MaterialTheme.colorScheme.primary.copy(.18f) else Color.White.copy(.06f), shape = RoundedCornerShape(14.dp), border = if (selected) androidx.compose.foundation.BorderStroke(1.dp, MaterialTheme.colorScheme.primary) else null) {
        Row(Modifier.fillMaxWidth().padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(display.primary, color = Color.White.copy(if (enabled) 1f else .38f), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                Text(display.secondary, color = Color.White.copy(if (enabled) .6f else .3f), style = MaterialTheme.typography.bodySmall, maxLines = 1)
            }
            if (selected) Icon(Icons.Rounded.CheckCircle, null, tint = MaterialTheme.colorScheme.primary) else if (!enabled) Icon(Icons.Rounded.Block, null, tint = Color.White.copy(.35f))
        }
    }
}

private fun formatPlayerTime(milliseconds: Long): String {
    val seconds = milliseconds.coerceAtLeast(0) / 1_000
    val hours = seconds / 3_600
    val minutes = seconds % 3_600 / 60
    val remainder = seconds % 60
    return if (hours > 0) "$hours:${minutes.toString().padStart(2, '0')}:${remainder.toString().padStart(2, '0')}" else "$minutes:${remainder.toString().padStart(2, '0')}"
}
