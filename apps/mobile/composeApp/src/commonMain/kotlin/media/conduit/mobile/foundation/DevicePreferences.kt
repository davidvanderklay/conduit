package media.conduit.mobile.foundation

import media.conduit.mobile.AndroidPlaybackEngine
import media.conduit.mobile.SystemLanguagePreference
import media.conduit.mobile.storedLanguagePreference

enum class NavigationStyle(val label: String, val description: String) {
    Adaptive("Adaptive", "Hide the full bar while scrolling on iOS; compact on Android phones"),
    Expanded("Always expanded", "Keep labels and the larger navigation treatment"),
    Compact("Always compact", "Use the smallest navigation treatment on Android"),
    Classic("Classic", "Use a conventional full-width bottom bar"),
}

enum class SkipButtonPosition(val label: String, val description: String) {
    Left("Left", "Keep skip prompts on the left side of the player"),
    Right("Right", "Place skip prompts on the right side of the player"),
}

/**
 * Subtitle appearance applied by every native renderer (Media3, Android
 * libmpv, and iOS mpv). [offsetPercent] raises the text from its default
 * bottom position by that share of the picture height.
 */
data class SubtitleStyle(
    val sizePercent: Int = 100,
    val offsetPercent: Int = 0,
    val outline: Boolean = true,
) {
    val scale: Float get() = sizePercent / 100f

    companion object {
        val SizeRange = 50..200
        val OffsetRange = 0..50
        const val SizeStep = 10
        const val OffsetStep = 2
    }
}

enum class ResumeBehavior(val label: String) {
    Ask("Ask every time"),
    Always("Always resume"),
    Restart("Start over"),
}

data class DevicePreferences(
    val amoledBlack: Boolean = false,
    val accentColor: AccentColor = AccentColor.Amber,
    /** Titles under posters. Continue Watching always has them, for the episode. */
    val posterTitles: Boolean = true,
    val posterRatings: Boolean = false,
    val homeHero: Boolean = false,
    /** Only the TV app has this one. */
    val trailers: Boolean = false,
    val navigationStyle: NavigationStyle = NavigationStyle.Adaptive,
    val railOnTablets: Boolean = false,
    val reduceAnimations: Boolean = false,
    /** Language code, or [SystemLanguagePreference]. */
    val preferredAudioLanguage: String = SystemLanguagePreference,
    val preferredSubtitleLanguage: String = "en",
    val secondarySubtitleLanguage: String? = null,
    /** Automatic selection only picks forced tracks, such as signs and foreign dialogue. */
    val forcedSubtitlesOnly: Boolean = false,
    val subtitleStyle: SubtitleStyle = SubtitleStyle(),
    val touchGestures: Boolean = true,
    val holdToSpeed: Boolean = true,
    val autoSelectSavedStreams: Boolean = false,
    val autoSelectNextStreams: Boolean = true,
    val lastStreamAddonId: String? = null,
    val miniplayerOnBack: Boolean = true,
    val autoplayNextEpisode: Boolean = false,
    /** Asks before autoplaying after a few episodes in a row with no input. */
    val askIfStillWatching: Boolean = false,
    val skipSegments: Boolean = true,
    val skipButtonPosition: SkipButtonPosition = SkipButtonPosition.Left,
    /** Only takes effect in builds that include the P2P engine; store builds exclude it. */
    val p2pEnabled: Boolean = true,
    val resumeBehavior: ResumeBehavior = ResumeBehavior.Ask,
    val readAheadSeconds: Int? = null,
    val hardwareDecoding: Boolean = true,
    val mixAudioWithOtherApps: Boolean = false,
    val androidPlaybackEngine: AndroidPlaybackEngine = AndroidPlaybackEngine.Automatic,
    /** Android hands direct HTTP sources to another installed player instead of playing them in Conduit. */
    val externalPlayer: Boolean = false,
    val rememberLastProfile: Boolean = true,
    /** The system can still block them. */
    val episodeNotifications: Boolean = false,
    val debugLogging: Boolean = false,
)

fun DevicePreferences.normalizedForPlatform(platformName: String): DevicePreferences =
    if (platformName.isIosPlatformName() && navigationStyle == NavigationStyle.Compact) {
        copy(navigationStyle = NavigationStyle.Adaptive)
    } else {
        this
    }

/**
 * [television] turns on reusing the last source by default, because picking one with a remote is slow.
 * A TV keeps that choice under its own key: every save writes all settings, so an older TV app has
 * already stored the phone default without anyone choosing it.
 */
class DevicePreferencesRepository(private val store: SettingsStore, private val television: Boolean = false) {
    private val prefix = "preferences.v1."
    private val savedStreamsKey = if (television) "tv-auto-select-saved-streams" else "auto-select-saved-streams"

    fun load() = DevicePreferences(
        amoledBlack = bool("amoled", false),
        accentColor = store.get(prefix + "accent-color")
            ?.let { runCatching { AccentColor.valueOf(it) }.getOrNull() }
            ?: AccentColor.Amber,
        posterTitles = bool("poster-titles", true),
        posterRatings = bool("poster-ratings", false),
        homeHero = bool("home-hero", false),
        trailers = bool("trailers", false),
        navigationStyle = store.get(prefix + "navigation")?.let { runCatching { NavigationStyle.valueOf(it) }.getOrNull() } ?: NavigationStyle.Adaptive,
        railOnTablets = bool("rail-on-tablets", false),
        reduceAnimations = bool("reduce-animations", false),
        preferredAudioLanguage = storedLanguagePreference(store.get(prefix + "audio-language"), SystemLanguagePreference),
        preferredSubtitleLanguage = storedLanguagePreference(store.get(prefix + "subtitle-language"), "en"),
        secondarySubtitleLanguage = store.get(prefix + "secondary-subtitle-language")?.takeIf(String::isNotBlank)?.let { storedLanguagePreference(it, "en") },
        forcedSubtitlesOnly = bool("forced-subtitles-only", false),
        subtitleStyle = SubtitleStyle(
            sizePercent = number("subtitle-size", 100).coerceIn(SubtitleStyle.SizeRange),
            offsetPercent = number("subtitle-offset", 0).coerceIn(SubtitleStyle.OffsetRange),
            outline = bool("subtitle-outline", true),
        ),
        touchGestures = bool("touch-gestures", true),
        holdToSpeed = bool("hold-to-speed", true),
        autoSelectSavedStreams = bool(savedStreamsKey, television),
        autoSelectNextStreams = bool("auto-select-next-streams", true),
        lastStreamAddonId = store.get(prefix + "last-stream-addon-id")?.takeIf(String::isNotBlank),
        miniplayerOnBack = bool("miniplayer-on-back", true),
        autoplayNextEpisode = bool("autoplay-next", false),
        askIfStillWatching = bool("ask-still-watching", false),
        skipSegments = bool("skip-segments", true),
        skipButtonPosition = store.get(prefix + "skip-button-position")
            ?.let { runCatching { SkipButtonPosition.valueOf(it) }.getOrNull() }
            ?: SkipButtonPosition.Left,
        // The old "p2p" key was saved as false while its switch was stuck disabled, so it never held a choice.
        p2pEnabled = bool("p2p-allowed", true),
        androidPlaybackEngine = store.get(prefix + "android-playback-engine")
            ?.let { runCatching { AndroidPlaybackEngine.valueOf(it) }.getOrNull() }
            ?: AndroidPlaybackEngine.Automatic,
        externalPlayer = bool("external-player", false),
        // Old installations resumed automatically. New installs can ask.
        resumeBehavior = store.get(prefix + "resume-behavior")
            ?.let { runCatching { ResumeBehavior.valueOf(it) }.getOrNull() }
            ?: if (store.get(prefix + "amoled") != null) ResumeBehavior.Always else ResumeBehavior.Ask,
        readAheadSeconds = store.get(prefix + "read-ahead-seconds")?.toIntOrNull()?.coerceIn(10, 120),
        hardwareDecoding = bool("hardware-decoding", true),
        mixAudioWithOtherApps = bool("mix-audio-with-other-apps", false),
        rememberLastProfile = bool("remember-profile", true),
        episodeNotifications = bool("episode-notifications", false),
        debugLogging = bool("debug-logging", false),
    )

    fun save(preferences: DevicePreferences): DevicePreferences {
        val value = preferences.copy(readAheadSeconds = preferences.readAheadSeconds?.coerceIn(10, 120))
        store.put(prefix + "amoled", value.amoledBlack.toString())
        store.put(prefix + "accent-color", value.accentColor.name)
        store.put(prefix + "poster-titles", value.posterTitles.toString())
        store.put(prefix + "poster-ratings", value.posterRatings.toString())
        store.put(prefix + "home-hero", value.homeHero.toString())
        store.put(prefix + "trailers", value.trailers.toString())
        store.put(prefix + "navigation", value.navigationStyle.name)
        store.put(prefix + "rail-on-tablets", value.railOnTablets.toString())
        store.put(prefix + "reduce-animations", value.reduceAnimations.toString())
        store.put(prefix + "audio-language", value.preferredAudioLanguage)
        store.put(prefix + "subtitle-language", value.preferredSubtitleLanguage)
        store.put(prefix + "secondary-subtitle-language", value.secondarySubtitleLanguage.orEmpty())
        store.put(prefix + "forced-subtitles-only", value.forcedSubtitlesOnly.toString())
        store.put(prefix + "subtitle-size", value.subtitleStyle.sizePercent.toString())
        store.put(prefix + "subtitle-offset", value.subtitleStyle.offsetPercent.toString())
        store.put(prefix + "subtitle-outline", value.subtitleStyle.outline.toString())
        store.put(prefix + "touch-gestures", value.touchGestures.toString())
        store.put(prefix + "hold-to-speed", value.holdToSpeed.toString())
        store.put(prefix + savedStreamsKey, value.autoSelectSavedStreams.toString())
        store.put(prefix + "auto-select-next-streams", value.autoSelectNextStreams.toString())
        store.put(prefix + "last-stream-addon-id", value.lastStreamAddonId.orEmpty())
        store.put(prefix + "miniplayer-on-back", value.miniplayerOnBack.toString())
        store.put(prefix + "autoplay-next", value.autoplayNextEpisode.toString())
        store.put(prefix + "ask-still-watching", value.askIfStillWatching.toString())
        store.put(prefix + "skip-segments", value.skipSegments.toString())
        store.put(prefix + "skip-button-position", value.skipButtonPosition.name)
        store.put(prefix + "p2p-allowed", value.p2pEnabled.toString())
        store.put(prefix + "android-playback-engine", value.androidPlaybackEngine.name)
        store.put(prefix + "external-player", value.externalPlayer.toString())
        store.put(prefix + "resume-behavior", value.resumeBehavior.name)
        store.put(prefix + "read-ahead-seconds", value.readAheadSeconds?.toString().orEmpty())
        store.put(prefix + "hardware-decoding", value.hardwareDecoding.toString())
        store.put(prefix + "mix-audio-with-other-apps", value.mixAudioWithOtherApps.toString())
        store.put(prefix + "remember-profile", value.rememberLastProfile.toString())
        store.put(prefix + "episode-notifications", value.episodeNotifications.toString())
        store.put(prefix + "debug-logging", value.debugLogging.toString())
        return value
    }

    private fun bool(key: String, fallback: Boolean) = store.get(prefix + key)?.toBooleanStrictOrNull() ?: fallback
    private fun number(key: String, fallback: Int) = store.get(prefix + key)?.toIntOrNull() ?: fallback
    private fun text(key: String, fallback: String) = store.get(prefix + key) ?: fallback
}
