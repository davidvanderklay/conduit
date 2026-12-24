import { API_URL, DESKTOP_SESSION_TOKEN } from "./auth"
import type { PlaybackSource } from "./stream-selection"

export type { PlaybackSource } from "./stream-selection"

export interface Profile {
  id: string
  name: string
  isKids: boolean
  /** The profile whose add-ons this one uses. Missing on servers that can only link to the primary. */
  addonSourceProfileId?: string | null
  usesPrimaryAddons?: boolean
  avatarColor?: string | null
  avatarUrl?: string | null
  homeRows?: HomeRowSetting[]
  /** Missing on servers from before collections. */
  collections?: MediaCollection[]
  /** The oldest age it may see titles for, or null for all. Missing on servers without limits. */
  ratingLimit?: number | null
  /** Missing on servers without PINs. */
  hasPin?: boolean
  /** Set when a PIN is needed to open the profile. Changes whenever that PIN does. */
  lock?: string | null
}

/** A profile's saved choice for one home catalog row. Array order is display order. */
export interface HomeRowSetting {
  key: string
  enabled: boolean
  title?: string
}

/** A named list a profile puts together. Sources are add-on catalogs and single titles. */
export interface MediaCollection {
  id: string
  name: string
  sources: CollectionSource[]
}

export type CollectionSource =
  | { kind: "catalog"; addon: string; type: string; id: string; genre?: string }
  | { kind: "title"; type: string; id: string; name: string; poster?: string }
  /** A list on TMDB, which the server loads. The type is a `TmdbListType`. */
  | { kind: "tmdb"; type: string; id: string; name: string }

export interface Household {
  id: string
  name: string
  role: string
  /** Missing on servers without PINs. */
  hasParentalPin?: boolean
  profiles: Profile[]
}

export interface Bootstrap {
  households: Household[]
  /** Missing on servers without TMDB. */
  tmdbEnabled?: boolean
  /** Whether collections can have lists from TMDB. */
  tmdbListsEnabled?: boolean
}

export interface AddonManifest {
  id: string
  version: string
  name: string
  description?: string
  logo?: string
  resources: Array<
    | string
    | {
        name: string
        types?: string[]
        idPrefixes?: string[]
      }
  >
  types: string[]
  catalogs: Array<{
    id: string
    type: string
    name?: string
    extra?: Array<{
      name: string
      isRequired?: boolean
      options?: string[]
      optionsLimit?: number
    }>
  }>
}

export interface InstalledAddon {
  id: string
  manifestId: string
  manifestUrl: string
  manifest: AddonManifest
  position: number
  enabled: boolean
}

export interface LibraryItem {
  id: string
  type: "movie" | "series"
  name: string
  poster?: string
  background?: string
  description?: string
  releaseInfo?: string
  runtime?: string
  createdAt: string
  updatedAt: string
}

/** One entry of a profile's playback queue. Movies use their media id as the video id. */
export interface QueueItem {
  mediaType: "movie" | "series"
  mediaId: string
  videoId: string
  name: string
  poster?: string
  artwork?: string
  videoTitle?: string
  season?: number
  episode?: number
}

export interface WatchProgress {
  canonicalTitleId?: string
  canonicalEpisodeKey?: string
  revision?: number
  videoId: string
  mediaType: string
  mediaId: string
  name: string
  poster?: string
  videoTitle?: string
  season?: number
  episode?: number
  positionMs: number
  durationMs: number
  watched: boolean
  dismissed?: boolean
  continueWatching?: boolean
  playbackSource?: PlaybackSource
  updatedAt: string
}

export interface ProgressMetadata {
  mediaType: string
  mediaId: string
  name: string
  poster?: string
  videoTitle?: string
  season?: number
  episode?: number
}

export interface PlayerArtwork {
  background?: string
  logo?: string
  poster?: string
}

export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = requestHeaders(init)
  const response = await fetch(`${API_URL}${path}`, {
    ...init,
    credentials: "include",
    headers,
  })
  if (!response.ok) {
    const message = await response.text()
    throw new Error(message || `Request failed with ${response.status}`)
  }
  return response.status === 204 ? (undefined as T) : ((await response.json()) as T)
}

/** Pulls the server's `message` out of a failed `api` call. */
export function apiErrorMessage(cause: unknown, fallback: string): string {
  if (!(cause instanceof Error)) return fallback
  try {
    const payload = JSON.parse(cause.message) as { message?: unknown }
    if (typeof payload.message === "string") return payload.message
  } catch {
    // Fall through to the original message for non-JSON errors.
  }
  return cause.message
}

export function requestHeaders(init: RequestInit): Headers {
  const headers = new Headers(init.headers)
  if (DESKTOP_SESSION_TOKEN && !headers.has("authorization")) {
    headers.set("authorization", `Bearer ${DESKTOP_SESSION_TOKEN}`)
  }
  if (init.body != null && !headers.has("content-type")) {
    headers.set("content-type", "application/json")
  }
  return headers
}
