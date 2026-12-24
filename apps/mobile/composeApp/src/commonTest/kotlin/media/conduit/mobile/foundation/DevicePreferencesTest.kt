package media.conduit.mobile.foundation

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class DevicePreferencesTest {
    @Test
    fun p2pDefaultsOnDespiteTheUnchosenLegacyValue() {
        val store = MemorySettingsStore()
        store.put("preferences.v1.p2p", "false")
        val repository = DevicePreferencesRepository(store)
        assertTrue(repository.load().p2pEnabled)
        repository.save(repository.load().copy(p2pEnabled = false))
        assertFalse(repository.load().p2pEnabled)
    }

    @Test
    fun accentColorFallsBackToAmberAndRoundTrips() {
        val store = MemorySettingsStore()
        store.put("preferences.v1.accent-color", "Chartreuse")
        val repository = DevicePreferencesRepository(store)
        assertEquals(AccentColor.Amber, repository.load().accentColor)
        val saved = repository.save(repository.load().copy(accentColor = AccentColor.Blue, posterTitles = false, posterRatings = true, homeHero = true, trailers = true))
        assertEquals(saved, repository.load())
    }

    @Test
    fun audioMixingIsOptInAndPersistsOnThisDevice() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)
        assertFalse(repository.load().mixAudioWithOtherApps)
        store.put("preferences.v1.mix-audio-with-other-apps", "invalid")
        assertFalse(repository.load().mixAudioWithOtherApps)
        repository.save(repository.load().copy(mixAudioWithOtherApps = true))
        assertTrue(DevicePreferencesRepository(store).load().mixAudioWithOtherApps)
        repository.save(repository.load().copy(mixAudioWithOtherApps = false))
        assertFalse(DevicePreferencesRepository(store).load().mixAudioWithOtherApps)
    }

    @Test
    fun secondarySubtitlePreferencePreservesLegacyPrimaryAndRoundTripsNone() {
        val store = MemorySettingsStore()
        store.put("preferences.v1.subtitle-language", "Japanese")
        val repository = DevicePreferencesRepository(store)
        assertEquals("ja", repository.load().preferredSubtitleLanguage)
        assertEquals(null, repository.load().secondarySubtitleLanguage)
        repository.save(repository.load().copy(secondarySubtitleLanguage = "es"))
        assertEquals("es", repository.load().secondarySubtitleLanguage)
        repository.save(repository.load().copy(secondarySubtitleLanguage = null))
        assertEquals(null, repository.load().secondarySubtitleLanguage)
        assertEquals("ja", repository.load().preferredSubtitleLanguage)
    }

    @Test
    fun playbackPreferencesMigrateAndRoundTrip() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)
        assertEquals(ResumeBehavior.Ask, repository.load().resumeBehavior)
        assertEquals(null, repository.load().readAheadSeconds)
        assertEquals(true, repository.load().hardwareDecoding)
        store.put("preferences.v1.amoled", "false")
        assertEquals(ResumeBehavior.Always, repository.load().resumeBehavior)
        val saved = repository.save(repository.load().copy(resumeBehavior = ResumeBehavior.Restart, readAheadSeconds = 45, hardwareDecoding = false))
        assertEquals(saved, repository.load())
        repository.save(saved.copy(readAheadSeconds = null))
        assertEquals(null, repository.load().readAheadSeconds)
    }

    @Test
    fun invalidPlaybackPreferencesUseSafeValues() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)
        store.put("preferences.v1.resume-behavior", "unknown")
        store.put("preferences.v1.hardware-decoding", "invalid")
        store.put("preferences.v1.read-ahead-seconds", "invalid")
        assertEquals(ResumeBehavior.Ask, repository.load().resumeBehavior)
        assertEquals(true, repository.load().hardwareDecoding)
        assertEquals(null, repository.load().readAheadSeconds)
        store.put("preferences.v1.read-ahead-seconds", "900")
        assertEquals(120, repository.load().readAheadSeconds)
        store.put("preferences.v1.read-ahead-seconds", "-4")
        assertEquals(10, repository.load().readAheadSeconds)
        assertEquals(120, repository.save(repository.load().copy(readAheadSeconds = 900)).readAheadSeconds)
        assertEquals(10, repository.save(repository.load().copy(readAheadSeconds = -4)).readAheadSeconds)
    }

    @Test
    fun savedStreamSelectionDefaultsToDisabled() {
        val preferences = DevicePreferencesRepository(MemorySettingsStore()).load()

        assertEquals(false, preferences.autoSelectSavedStreams)
    }

    @Test
    fun televisionsReuseTheLastSourceUntilItIsTurnedOffThere() {
        val store = MemorySettingsStore()
        // An older TV app stored the phone default along with every other setting.
        DevicePreferencesRepository(store).let { it.save(it.load()) }
        val television = DevicePreferencesRepository(store, television = true)

        assertEquals(true, television.load().autoSelectSavedStreams)
        television.save(television.load().copy(autoSelectSavedStreams = false))
        assertEquals(false, television.load().autoSelectSavedStreams)
    }

    @Test
    fun nextStreamSelectionDefaultsToEnabledAndRoundTrips() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        assertEquals(true, repository.load().autoSelectNextStreams)
        repository.save(repository.load().copy(autoSelectNextStreams = false))
        assertEquals(false, repository.load().autoSelectNextStreams)
    }

    @Test
    fun miniplayerOnBackDefaultsToEnabled() {
        val preferences = DevicePreferencesRepository(MemorySettingsStore()).load()

        assertEquals(true, preferences.miniplayerOnBack)
    }

    @Test
    fun skipSegmentsDefaultsToEnabledAndRoundTrips() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        assertEquals(true, repository.load().skipSegments)
        repository.save(repository.load().copy(skipSegments = false))
        assertEquals(false, repository.load().skipSegments)
    }

    @Test
    fun skipButtonPositionDefaultsLeftAndRoundTrips() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        assertEquals(SkipButtonPosition.Left, repository.load().skipButtonPosition)
        repository.save(repository.load().copy(skipButtonPosition = SkipButtonPosition.Right))

        assertEquals(SkipButtonPosition.Right, repository.load().skipButtonPosition)
    }

    @Test
    fun miniplayerOnBackRoundTripsAsADevicePreference() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        repository.save(repository.load().copy(miniplayerOnBack = false))

        assertEquals(false, repository.load().miniplayerOnBack)
    }

    @Test
    fun savedStreamSelectionRoundTripsAsADevicePreference() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        repository.save(repository.load().copy(autoSelectSavedStreams = true))

        assertEquals(true, repository.load().autoSelectSavedStreams)
    }

    @Test
    fun lastStreamAddonRoundTripsAsADevicePreference() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        repository.save(repository.load().copy(lastStreamAddonId = "torrentio"))

        assertEquals("torrentio", repository.load().lastStreamAddonId)
    }

    @Test
    fun compactNavigationMigratesToAdaptiveOnIos() {
        val preferences = DevicePreferences(navigationStyle = NavigationStyle.Compact)

        assertEquals(NavigationStyle.Adaptive, preferences.normalizedForPlatform("iOS").navigationStyle)
    }

    @Test
    fun ipadOsIsRecognizedAsAnIosTablet() {
        assertTrue("iPadOS".isIosPlatformName())
        assertTrue(PlatformInfo("iPadOS", "26.0", "iPad", isTablet = true).isIpad())
    }

    @Test
    fun androidTabletDetectionUsesTheSmallestWidthQualifier() {
        assertFalse(isTabletSmallestWidth(599))
        assertTrue(isTabletSmallestWidth(600))
    }

    @Test
    fun compactNavigationRemainsAvailableOnAndroid() {
        val preferences = DevicePreferences(navigationStyle = NavigationStyle.Compact)

        assertEquals(NavigationStyle.Compact, preferences.normalizedForPlatform("Android").navigationStyle)
    }

    @Test
    fun subtitleStyleRoundTripsAndClampsStoredValues() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)

        assertEquals(SubtitleStyle(), repository.load().subtitleStyle)
        val style = SubtitleStyle(sizePercent = 140, offsetPercent = 12, outline = false)
        repository.save(repository.load().copy(subtitleStyle = style))
        assertEquals(style, repository.load().subtitleStyle)

        store.put("preferences.v1.subtitle-size", "900")
        store.put("preferences.v1.subtitle-offset", "-4")
        assertEquals(
            SubtitleStyle(sizePercent = 200, offsetPercent = 0, outline = false),
            repository.load().subtitleStyle,
        )
    }

    @Test
    fun languagePreferencesMigrateFromDisplayNamesToCodes() {
        val store = MemorySettingsStore()
        val repository = DevicePreferencesRepository(store)
        assertEquals("auto", repository.load().preferredAudioLanguage)
        assertEquals("en", repository.load().preferredSubtitleLanguage)

        store.put("preferences.v1.audio-language", "Japanese")
        store.put("preferences.v1.subtitle-language", "System default")
        assertEquals("ja", repository.load().preferredAudioLanguage)
        assertEquals("auto", repository.load().preferredSubtitleLanguage)

        repository.save(repository.load().copy(preferredSubtitleLanguage = "sv"))
        assertEquals("ja", store.get("preferences.v1.audio-language"))
        assertEquals("sv", repository.load().preferredSubtitleLanguage)
    }
}
