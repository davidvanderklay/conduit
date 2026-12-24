export type ThemePreference = "dark" | "system"
export type ResumeBehavior = "ask" | "always" | "restart"
export type SkipButtonPlacement = "left" | "right"

/** Their colors are in `styles.css`. */
export const accents = {
  amber: "Amber",
  blue: "Blue",
  purple: "Purple",
  pink: "Pink",
  green: "Green",
}
export type Accent = keyof typeof accents

export function isAccent(value: unknown): value is Accent {
  return typeof value === "string" && Object.hasOwn(accents, value)
}

export interface DevicePreferences {
  audioLanguage: string
  subtitleLanguage: string
  secondarySubtitleLanguage: string | null
  /** Automatic selection only picks forced tracks, such as signs and foreign dialogue. */
  forcedSubtitlesOnly: boolean
  subtitleSize: number
  subtitlePosition: number
  readAheadSeconds: number
  autoSelectSavedStreams: boolean
  skipSegments: boolean
  skipButtonPlacement: SkipButtonPlacement
  lastStreamAddonId?: string
  autoplay: boolean
  /** Asks before autoplaying after a few episodes in a row with no input. */
  askStillWatching: boolean
  volume: number
  hardwareAcceleration: boolean
  /** Experimental: play through the WebCodecs and WebGPU engine on the web instead of only `<video>`. */
  webEngine: boolean
  resumeBehavior: ResumeBehavior
  theme: ThemePreference
  reducedMotion: boolean
  amoledBlack: boolean
  accent: Accent
  /** Titles under posters. Continue Watching always has them, for the episode. */
  posterTitles: boolean
  /** IMDb ratings on posters, where the catalog has them. */
  posterRatings: boolean
  /** One large title at the top of Home. */
  homeHero: boolean
  /** A trailer from YouTube when the pointer rests on a poster. */
  posterTrailers: boolean
  subtitleOutline: boolean
  rememberLastProfile: boolean
  debugLogging: boolean
}

const KEY = "conduit.device-preferences.v1"

export const defaultPreferences: DevicePreferences = {
  audioLanguage: "en",
  subtitleLanguage: "en",
  secondarySubtitleLanguage: null,
  forcedSubtitlesOnly: false,
  subtitleSize: 100,
  subtitlePosition: 90,
  readAheadSeconds: 30,
  autoSelectSavedStreams: false,
  skipSegments: true,
  skipButtonPlacement: "left",
  autoplay: true,
  askStillWatching: false,
  volume: 100,
  hardwareAcceleration: true,
  webEngine: false,
  resumeBehavior: "ask",
  theme: "dark",
  reducedMotion: false,
  amoledBlack: false,
  accent: "amber",
  posterTitles: true,
  posterRatings: false,
  homeHero: false,
  posterTrailers: false,
  subtitleOutline: true,
  rememberLastProfile: true,
  debugLogging: false,
}

export function readPreferences(storage: Storage = localStorage): DevicePreferences {
  try {
    const value = JSON.parse(storage.getItem(KEY) ?? "{}") as Partial<DevicePreferences>
    return {
      ...defaultPreferences,
      ...value,
      secondarySubtitleLanguage:
        typeof value.secondarySubtitleLanguage === "string"
          ? value.secondarySubtitleLanguage || null
          : null,
      subtitleSize: clamp(Number(value.subtitleSize ?? defaultPreferences.subtitleSize), 75, 200),
      subtitlePosition: clamp(
        Number(value.subtitlePosition ?? defaultPreferences.subtitlePosition),
        10,
        100,
      ),
      readAheadSeconds: clamp(
        Number(value.readAheadSeconds ?? defaultPreferences.readAheadSeconds),
        10,
        120,
      ),
      accent: isAccent(value.accent) ? value.accent : defaultPreferences.accent,
      volume: clamp(Number(value.volume ?? defaultPreferences.volume), 0, 100),
    }
  } catch {
    return { ...defaultPreferences }
  }
}

export function writePreferences(
  preferences: DevicePreferences,
  storage: Storage = localStorage,
): void {
  storage.setItem(KEY, JSON.stringify(preferences))
  applyPreferences(preferences)
  window.dispatchEvent(new CustomEvent("conduit:preferences", { detail: preferences }))
}

export function applyPreferences(preferences: DevicePreferences): void {
  document.documentElement.style.setProperty(
    "--subtitle-scale",
    `${preferences.subtitleSize / 100}`,
  )
  document.documentElement.style.setProperty(
    "--subtitle-position",
    `${preferences.subtitlePosition}%`,
  )
  document.documentElement.classList.toggle("reduce-motion", preferences.reducedMotion)
  document.documentElement.classList.toggle("amoled-black", preferences.amoledBlack)
  document.documentElement.classList.toggle("hide-poster-titles", !preferences.posterTitles)
  document.documentElement.classList.toggle("show-poster-ratings", preferences.posterRatings)
  document.documentElement.classList.toggle("poster-trailers", preferences.posterTrailers)
  document.documentElement.dataset.accent = preferences.accent
  document.documentElement.classList.toggle("subtitle-outline", preferences.subtitleOutline)
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.max(minimum, Math.min(maximum, value))
}
