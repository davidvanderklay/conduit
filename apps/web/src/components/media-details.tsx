import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  ArrowLeft,
  Calendar,
  Check,
  Captions,
  CirclePlay,
  Clock3,
  ExternalLink,
  Languages,
  LoaderCircle,
  MonitorPlay,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  Scaling,
  SkipForward,
  Star,
  Volume2,
} from "lucide-react"
import {
  api,
  type InstalledAddon,
  type PlayerArtwork,
  type QueueItem,
  type WatchProgress,
} from "../lib/api"
import { addonsForResource } from "../lib/addons"
import { fillCinemetaGaps, hasCinemetaGaps, loadLiveDetails } from "../lib/cinemeta"
import {
  loadMeta,
  loadStreams,
  type CatalogItem,
  type MetaItem,
  type Stream,
  type Video,
} from "../lib/core"
import {
  adjacentSeriesVideo,
  displayDate,
  episodeLabel,
  normalizeMetaItem,
  playbackSourceForMediaVideo,
  progressForMediaVideo,
  safeExternalUrl,
  selectSeriesVideo,
  sortSeasons,
  trailerUrl,
} from "../lib/metadata"
import { readPreferences, writePreferences } from "../lib/preferences"
import {
  episodeUpNext,
  nextQueuedItem,
  queueAfterPlaybackStarted,
  queuedUpNext,
  queueItemFor,
  type PlayerUpNext,
} from "../lib/queue"
import { useQueueControls } from "../lib/use-queue"
import { applyProgressOperation, progressIdentity } from "../lib/progress"
import {
  AUTO_SELECTION_STARTUP_TIMEOUT_MS,
  isPlayableStreamUrl,
  playbackSourceForStream,
  rankAutomaticStreams,
  selectSavedStream,
  selectSingleAutoStream,
  streamPlaybackUrl,
} from "../lib/stream-selection"
import { nativeFullscreen, onNativeFullscreenChange } from "../lib/desktop"
import { openInExternalPlayer } from "../lib/external-player"
import { nativeMediaTitle } from "../lib/player-title"
import { mediaForWatchActions, setEpisodeWatched, setVideosWatched } from "../lib/watch-actions"
import {
  episodeProgressPercent,
  episodeWatchState,
  isReleasedEpisode,
  resumePositionLabel,
} from "../lib/watch-status"
import { joinWatchParty, updateWatchPartyMedia } from "../lib/watch-party-api"
import { Button } from "./ui/button"
import { Player } from "./player"
import { LibraryToggle } from "./library-toggle"
import { EpisodeSelector } from "./episode-selector"
import { QueueToggle } from "./queue"
import { usesExpandedPlayerControls } from "./desktop-player"
import { DesktopPlayerChrome, DesktopPlayerControl } from "./desktop-player-chrome"
import { DesktopPlayerOpeningOverlay } from "./desktop-player-overlays"
import { createWatchPartySession, WatchPartyDialog, mediaForParty } from "./watch-party-dialog"
import {
  type WatchPartyMedia,
  type WatchPartySession,
  type WatchPartySummary,
} from "../lib/watch-party"
import type { WatchPartySessionResponse } from "../lib/watch-party-api"
import { EmptyState } from "./ui/empty-state"
import { useDarkLogo } from "../lib/logo-contrast"
import { cn } from "../lib/utils"

interface ResolvedStream extends Stream {
  key: string
  addonId: string
  addonName: string
}

type AutoResumeStage = "inactive" | "resolving" | "starting" | "picker"

export type MetadataBrowseTarget =
  | { kind: "genre"; value: string; mediaType: string }
  | { kind: "search"; value: string }

export function MediaDetails({
  accountId,
  item,
  addons,
  profileId,
  initialVideoId,
  initialProgress,
  initialWatchPartyParty,
  initialWatchPartySession,
  onWatchPartySessionChange,
  onExternalWatchPartyJoined,
  onWatchPartyJoined,
  onWatchPartyMediaChange,
  onBrowse,
  onManageAddons,
  onClose,
  onPlayQueued,
  streamSelectionReturnToHome = false,
  autoResumeOnOpen = true,
  startQueued = false,
}: {
  accountId?: string
  item: CatalogItem
  addons: InstalledAddon[]
  profileId: string
  initialVideoId?: string
  initialProgress?: WatchProgress
  initialWatchPartyParty?: WatchPartySummary
  initialWatchPartySession?: WatchPartySession
  onWatchPartySessionChange?: (session: WatchPartySession | undefined) => void
  onExternalWatchPartyJoined?: (response: WatchPartySessionResponse) => void
  onWatchPartyJoined?: (party: WatchPartySummary, session: WatchPartySession) => void
  onWatchPartyMediaChange?: (media: WatchPartyMedia | undefined, session: WatchPartySession) => void
  onBrowse?: (target: MetadataBrowseTarget) => void
  /** Leaves details for the Add-ons page, offered when no add-on returns a stream. */
  onManageAddons?: () => void
  onClose: () => void
  /** Hands playback to a queued item that belongs to a different title. */
  onPlayQueued: (item: QueueItem) => void
  streamSelectionReturnToHome?: boolean
  autoResumeOnOpen?: boolean
  /** Opened from the queue: start the target video on an automatic source right away. */
  startQueued?: boolean
}) {
  const [selectedVideoId, setSelectedVideoId] = useState<string | undefined>(
    initialVideoId && initialVideoId !== item.id ? initialVideoId : undefined,
  )
  const [selectedSeason, setSelectedSeason] = useState<number>()
  const [playing, setPlaying] = useState<ResolvedStream>()
  const [streamResolutionError, setStreamResolutionError] = useState<string>()
  const [streamAddonId, setStreamAddonId] = useState<string | undefined>(
    () => readPreferences().lastStreamAddonId,
  )
  const [watchPartyOpen, setWatchPartyOpen] = useState(false)
  const [watchPartySession, setWatchPartySession] = useState<WatchPartySession | undefined>(
    initialWatchPartySession,
  )
  const [partyConnectionVersion, setPartyConnectionVersion] = useState(0)
  const [queueStarting, setQueueStarting] = useState(startQueued)
  const queueStartRequested = useRef(false)
  const consumedPlayback = useRef<string | undefined>(undefined)
  const queue = useQueueControls(profileId)
  const queryClient = useQueryClient()
  const episodeTransition = useRef(0)
  const partyStreamHandoffKey = useRef<string | undefined>(undefined)
  const publishedPartyMediaKey = useRef<string | undefined>(undefined)
  const initialSeriesVideoResolved = useRef(false)
  const seriesSeasonManuallySelected = useRef(false)
  const episodeRailScrollTop = useRef<number | undefined>(undefined)
  // On phones the whole page scrolls instead of the rail, so its position is kept separately.
  const pageRef = useRef<HTMLElement>(null)
  const seriesPageScrollTop = useRef(0)
  const autoResumeAttemptedKey = useRef<string | undefined>(undefined)
  const autoResumeRequestVersion = useRef(0)
  const autoFallbackStream = useRef<ResolvedStream | undefined>(undefined)
  const autoRecoveryCandidate = useRef<ResolvedStream | undefined>(undefined)
  const autoRecoveryFailedStream = useRef<ResolvedStream | undefined>(undefined)
  const autoRecoveryUsedSavedSource = useRef(false)
  const autoResolutionPending = useRef(false)
  const autoRecoveryFailurePending = useRef(false)
  const seriesReturnVideoId = useRef<string | undefined>(
    initialVideoId && initialVideoId !== item.id ? initialVideoId : undefined,
  )
  const metadata = useQuery({
    queryKey: ["meta", item.type, item.id, addons.map((addon) => addon.id)],
    queryFn: () => resolveMetadata(addons, item),
  })
  // Fills in after the title is shown, which never waits for it.
  const liveDetails = useQuery({
    queryKey: ["cinemeta-live", item.type, item.id],
    enabled: metadata.data != null && hasCinemetaGaps(metadata.data),
    queryFn: () => loadLiveDetails(item.type, item.id),
    staleTime: Infinity,
    retry: false,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  })
  const meta = useMemo(
    () => fillCinemetaGaps(metadata.data ?? normalizeMetaItem(item, item), liveDetails.data),
    [item, liveDetails.data, metadata.data],
  )
  const autoSelectSavedStreams = readPreferences().autoSelectSavedStreams
  const videos = meta.videos ?? []
  const selectedVideo = videos.find((video) => video.id === selectedVideoId)
  const nextEpisode = selectedVideo ? adjacentSeriesVideo(videos, selectedVideo.id, 1) : undefined
  const episodeMode = item.type === "series" && Boolean(selectedVideo)
  const activeVideoId = episodeMode ? selectedVideoId : item.id
  const watchPartyMedia = useMemo(
    () =>
      mediaForParty(
        {
          mediaType: item.type,
          mediaId: item.id,
          name: meta.name,
          poster: meta.poster,
          videoTitle: selectedVideo?.title,
          season: selectedVideo?.season,
          episode: selectedVideo?.episode,
        },
        activeVideoId ?? item.id,
      ),
    [
      activeVideoId,
      item.id,
      item.type,
      meta.name,
      meta.poster,
      selectedVideo?.episode,
      selectedVideo?.season,
      selectedVideo?.title,
    ],
  )
  const addonIds = addons.map((addon) => addon.id)
  const streamAddons = activeVideoId
    ? addonsForResource(addons, "stream", item.type, activeVideoId)
    : []
  const progress = useQuery({
    queryKey: ["series-progress", profileId, item.type, item.id],
    refetchOnMount: "always",
    queryFn: () =>
      api<{ items: WatchProgress[] }>(
        `/v1/profiles/${profileId}/progress?view=status&limit=1000`,
      ).then((result) => result.items),
  })
  const mediaProgress = [
    ...(initialProgress &&
    initialProgress.mediaType === item.type &&
    initialProgress.mediaId === item.id
      ? [initialProgress]
      : []),
    ...(progress.data ?? []).filter(
      (entry) => entry.mediaType === item.type && entry.mediaId === item.id,
    ),
  ]
  const savedProgress = activeVideoId
    ? progressForMediaVideo(mediaProgress, item.type, item.id, activeVideoId, selectedVideo)
    : undefined
  const savedPlaybackSource = activeVideoId
    ? playbackSourceForMediaVideo(mediaProgress, item.type, item.id, activeVideoId, selectedVideo)
    : undefined
  const autoResumeEligible =
    autoResumeOnOpen &&
    !startQueued &&
    autoSelectSavedStreams &&
    Boolean(savedPlaybackSource) &&
    Boolean(activeVideoId)
  const effectiveStreamAddonId =
    streamAddonId &&
    streamAddons.length > 1 &&
    streamAddons.some((addon) => addon.id === streamAddonId)
      ? streamAddonId
      : undefined
  const requestedStreamAddons = effectiveStreamAddonId
    ? streamAddons.filter((addon) => addon.id === effectiveStreamAddonId)
    : streamAddons
  const autoResumeAttemptKey = [
    item.type,
    activeVideoId ?? item.id,
    savedPlaybackSource?.addonId ?? "",
    savedPlaybackSource?.sourceKey ?? "",
    effectiveStreamAddonId ?? "all",
  ].join(":")
  const [autoResumeStage, setAutoResumeStage] = useState<AutoResumeStage>(() =>
    autoResumeEligible ? "resolving" : "inactive",
  )
  const shouldWaitForSavedPlayback =
    autoResumeStage === "resolving" || autoResumeStage === "starting"
  const streamSelectionLoading =
    queueStarting || (shouldWaitForSavedPlayback && (item.type !== "series" || episodeMode))
  // Phones: an opened episode starts at the top, and going back returns to where the list was.
  useLayoutEffect(() => {
    if (pageRef.current) {
      pageRef.current.scrollTop =
        episodeMode || streamSelectionLoading ? 0 : seriesPageScrollTop.current
    }
  }, [episodeMode, streamSelectionLoading])
  const seriesProgressReady = progress.isSuccess || progress.isError
  const seriesProgress = [...mediaProgress]
  const seriesSelectorTarget = useMemo(() => {
    if (item.type !== "series" || selectedVideoId || !videos.length || !seriesProgressReady)
      return undefined
    return selectSeriesVideo(videos, seriesProgress, undefined, undefined, meta.defaultVideoId)
  }, [item.type, meta.defaultVideoId, selectedVideoId, seriesProgress, seriesProgressReady, videos])
  const activeProgress = savedProgress
  const resumeFrom = resumePositionLabel(activeProgress)
  const streams = useQuery({
    queryKey: ["streams", item.type, activeVideoId, addonIds, effectiveStreamAddonId ?? "all"],
    enabled: item.type !== "series" || episodeMode,
    queryFn: () => resolveStreams(requestedStreamAddons, item.type, activeVideoId!),
    staleTime: 5 * 60 * 1000,
  })
  useQuery({
    queryKey: ["streams", item.type, nextEpisode?.id, addonIds, "automatic"],
    enabled: Boolean(playing && nextEpisode),
    queryFn: () => resolveStreams(addons, item.type, nextEpisode!.id),
    staleTime: 5 * 60 * 1000,
  })

  useEffect(() => {
    if (streamAddonId && streamAddons.some((addon) => addon.id === streamAddonId)) return
    const rememberedAddonId = readPreferences().lastStreamAddonId
    const nextAddonId =
      rememberedAddonId && streamAddons.some((addon) => addon.id === rememberedAddonId)
        ? rememberedAddonId
        : undefined
    if (streamAddonId !== nextAddonId) setStreamAddonId(nextAddonId)
  }, [activeVideoId, streamAddonId, streamAddons])

  useEffect(() => {
    if (
      initialSeriesVideoResolved.current ||
      item.type !== "series" ||
      !initialVideoId ||
      initialVideoId === item.id ||
      !metadata.isSuccess ||
      (!progress.isSuccess && !progress.isError && !initialProgress) ||
      !videos.length
    )
      return
    initialSeriesVideoResolved.current = true
    const target = selectSeriesVideo(videos, seriesProgress, initialVideoId)
    setSelectedVideoId(target?.id)
    seriesReturnVideoId.current = target?.id
  }, [
    initialProgress,
    initialVideoId,
    item.type,
    metadata.isSuccess,
    progress.isError,
    progress.isSuccess,
    seriesProgress,
    videos,
  ])

  useEffect(() => {
    const finishWithoutAutoResume = () => {
      autoResumeAttemptedKey.current = autoResumeAttemptKey
      autoFallbackStream.current = undefined
      setAutoResumeStage("inactive")
    }

    if (!autoResumeEligible) {
      finishWithoutAutoResume()
      return
    }
    if (autoResumeAttemptedKey.current === autoResumeAttemptKey) return
    if (item.type === "series" && metadata.isError) {
      finishWithoutAutoResume()
      return
    }
    if (item.type === "series" && progress.isError && !initialProgress) {
      finishWithoutAutoResume()
      return
    }
    if (
      item.type === "series" &&
      (!metadata.isSuccess || (!progress.isSuccess && !initialProgress))
    )
      return
    if (item.type === "series" && !activeVideoId) {
      if (initialSeriesVideoResolved.current) finishWithoutAutoResume()
      return
    }
    if (!activeVideoId) return
    if (!savedPlaybackSource) {
      finishWithoutAutoResume()
      return
    }
    autoResumeAttemptedKey.current = autoResumeAttemptKey
    autoFallbackStream.current = undefined
    autoRecoveryCandidate.current = undefined
    autoRecoveryFailedStream.current = undefined
    autoRecoveryUsedSavedSource.current = false
    autoRecoveryFailurePending.current = false
    autoResolutionPending.current = true
    setAutoResumeStage("resolving")
    const requestVersion = ++autoResumeRequestVersion.current
    void resolveStreamsProgressively(streamAddons, item.type, activeVideoId, (partial) => {
      if (
        requestVersion !== autoResumeRequestVersion.current ||
        autoRecoveryCandidate.current ||
        autoRecoveryFailurePending.current
      )
        return
      const saved = selectSavedStream(partial, savedPlaybackSource)
      // A partial result can safely win early only when the saved provider has
      // answered. Otherwise a later provider could make a cross-provider group
      // match ambiguous.
      if (!saved || saved.addonId !== savedPlaybackSource.addonId) return
      autoRecoveryCandidate.current = saved
      autoRecoveryUsedSavedSource.current = true
      autoFallbackStream.current = selectSingleAutoStream(partial, saved)
      setStreamResolutionError(undefined)
      setPlaying(saved)
      setAutoResumeStage("starting")
    })
      .then((resolved) => {
        if (requestVersion !== autoResumeRequestVersion.current) return
        autoResolutionPending.current = false
        queryClient.setQueryData(["streams", item.type, activeVideoId, addonIds, "all"], resolved)
        if (autoRecoveryFailurePending.current) {
          autoRecoveryFailurePending.current = false
          const fallback = selectSingleAutoStream(resolved, autoRecoveryFailedStream.current)
          autoRecoveryFailedStream.current = undefined
          if (fallback) {
            setStreamResolutionError(undefined)
            setPlaying(fallback)
            setAutoResumeStage("starting")
          } else {
            setPlaying(undefined)
            setAutoResumeStage("picker")
            setStreamResolutionError(
              "The source could not be started. Choose another source below.",
            )
          }
          return
        }
        if (autoRecoveryCandidate.current) {
          autoFallbackStream.current = selectSingleAutoStream(
            resolved,
            autoRecoveryCandidate.current,
          )
          return
        }
        const saved = selectSavedStream(resolved, savedPlaybackSource)
        autoRecoveryUsedSavedSource.current = Boolean(saved)
        const candidate = saved ?? selectSingleAutoStream(resolved)
        autoFallbackStream.current = saved ? selectSingleAutoStream(resolved, saved) : undefined
        if (!candidate) {
          setPlaying(undefined)
          setAutoResumeStage("picker")
          setStreamResolutionError(
            resolved.length
              ? "Saved source unavailable. Choose another source below."
              : "No sources were returned. Choose another source below.",
          )
          return
        }
        setStreamResolutionError(undefined)
        setPlaying(candidate)
        setAutoResumeStage("starting")
      })
      .catch(() => {
        if (requestVersion !== autoResumeRequestVersion.current) return
        autoResolutionPending.current = false
        setPlaying(undefined)
        setAutoResumeStage("picker")
        setStreamResolutionError("Saved source could not be loaded. Choose another source below.")
      })
  }, [
    activeVideoId,
    addonIds,
    autoResumeAttemptKey,
    autoResumeEligible,
    autoResumeOnOpen,
    effectiveStreamAddonId,
    initialProgress,
    item.type,
    metadata.isError,
    metadata.isSuccess,
    progress.isError,
    progress.isSuccess,
    queryClient,
    savedPlaybackSource,
    streamAddons,
  ])

  useEffect(() => {
    setWatchPartySession(initialWatchPartySession)
  }, [initialWatchPartySession])

  useEffect(() => {
    if (selectedVideo && selectedSeason == null) {
      setSelectedSeason(selectedVideo.season ?? 1)
      return
    }
    if (selectedVideo || videos.length === 0) return
    const fallbackSeason = sortSeasons(videos.map((video) => video.season ?? 1))[0] ?? 1
    const returnedVideo = videos.find((video) => video.id === seriesReturnVideoId.current)
    const targetSeason = seriesProgressReady
      ? (returnedVideo?.season ?? seriesSelectorTarget?.season ?? fallbackSeason)
      : fallbackSeason
    if (
      selectedSeason == null ||
      (seriesProgressReady &&
        !seriesSeasonManuallySelected.current &&
        selectedSeason !== targetSeason)
    ) {
      setSelectedSeason(targetSeason)
    }
  }, [selectedSeason, selectedVideo, seriesProgressReady, seriesSelectorTarget, videos])

  useEffect(() => {
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = "hidden"
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !playing) onClose()
    }
    window.addEventListener("keydown", closeOnEscape)
    return () => {
      document.body.style.overflow = previousOverflow
      window.removeEventListener("keydown", closeOnEscape)
    }
  }, [onClose, playing])

  const playingUrl = playing && streamPlaybackUrl(playing)
  const activePartyMedia = playingUrl ? watchPartyMedia : undefined

  useEffect(() => {
    if (watchPartySession?.role !== "host") return
    return watchPartySession.subscribe((event) => {
      if (event.type !== "connected") return
      publishedPartyMediaKey.current = undefined
      setPartyConnectionVersion((version) => version + 1)
    })
  }, [watchPartySession])

  useEffect(() => {
    if (watchPartySession?.role !== "host") return
    const mediaKey = activePartyMedia ? partyMediaKey(activePartyMedia) : "none"
    const publicationKey = `${watchPartySession.partyId}:${mediaKey}`
    if (publishedPartyMediaKey.current === publicationKey) return
    publishedPartyMediaKey.current = publicationKey
    void updateWatchPartyMedia(
      watchPartySession.partyId,
      initialWatchPartyParty?.hostProfileId ?? profileId,
      activePartyMedia,
    ).catch(() => undefined)
    onWatchPartyMediaChange?.(activePartyMedia, watchPartySession)
  }, [
    activePartyMedia,
    initialWatchPartyParty?.hostProfileId,
    onWatchPartyMediaChange,
    partyConnectionVersion,
    profileId,
    watchPartySession,
  ])

  useEffect(() => {
    const partyMedia = initialWatchPartyParty?.media
    if (initialWatchPartySession?.role !== "guest" || !partyMedia) return
    const key = `${initialWatchPartyParty.id}:${partyMedia.videoId}`
    if (
      partyStreamHandoffKey.current === key ||
      activeVideoId !== partyMedia.videoId ||
      !streams.isSuccess
    )
      return
    partyStreamHandoffKey.current = key
    const firstPlayableStream = streams.data.find((stream) => streamPlaybackUrl(stream))
    setStreamResolutionError(
      firstPlayableStream ? undefined : "No playable source found. Choose a source below.",
    )
    if (firstPlayableStream) setPlaying(firstPlayableStream)
  }, [
    activeVideoId,
    initialWatchPartyParty,
    initialWatchPartySession,
    streams.data,
    streams.isSuccess,
  ])

  useEffect(() => {
    const electron = window.__CONDUIT_ELECTRON__
    if (!electron) return
    const unsubscribeOpen = electron.onPlayerOverlayWatchParty?.(() => setWatchPartyOpen(true))
    const unsubscribeJoined = electron.onPlayerOverlayWatchPartyJoined?.((handoff) => {
      void joinWatchParty(handoff.party.id, profileId)
        .then((response) => {
          const next = createWatchPartySession(profileId, response)
          const isCurrentMedia =
            (response.party.isHost && !response.party.media) ||
            (response.party.media?.mediaId === item.id &&
              (item.type !== "series" || response.party.media?.videoId === activeVideoId))
          if (isCurrentMedia) {
            setWatchPartySession(next)
            onWatchPartySessionChange?.(next)
            onWatchPartyJoined?.(response.party, next)
          } else {
            onExternalWatchPartyJoined?.(response)
            onClose()
          }
        })
        .catch(() => setWatchPartyOpen(true))
    })
    const unsubscribeLeft = electron.onPlayerOverlayWatchPartyLeft?.((partyId) => {
      if (watchPartySession?.partyId !== partyId) return
      watchPartySession.close()
      setWatchPartySession(undefined)
      onWatchPartySessionChange?.(undefined)
    })
    return () => {
      unsubscribeOpen?.()
      unsubscribeJoined?.()
      unsubscribeLeft?.()
    }
  }, [
    activeVideoId,
    item.id,
    item.type,
    onClose,
    onExternalWatchPartyJoined,
    onWatchPartyJoined,
    onWatchPartySessionChange,
    profileId,
    watchPartySession,
  ])

  useEffect(
    () => () => {
      if (!onWatchPartyJoined) watchPartySession?.close()
    },
    [onWatchPartyJoined, watchPartySession],
  )

  const browse = (target: MetadataBrowseTarget) => {
    onClose()
    onBrowse?.(target)
  }
  const manageAddons = onManageAddons
    ? () => {
        onClose()
        onManageAddons()
      }
    : undefined

  const selectStreamAddon = (addonId?: string) => {
    setStreamAddonId(addonId)
    writePreferences({ ...readPreferences(), lastStreamAddonId: addonId })
  }

  const continueAfterEnd = (allowAutoplay = true) => {
    if (!allowAutoplay || !upNext || !readPreferences().autoplay) {
      setPlaying(undefined)
      return
    }
    void playUpNext()
  }

  const cancelPendingAutoResume = useCallback(() => {
    autoResumeRequestVersion.current += 1
    autoResolutionPending.current = false
    autoRecoveryFailurePending.current = false
    autoRecoveryCandidate.current = undefined
    autoRecoveryFailedStream.current = undefined
    autoRecoveryUsedSavedSource.current = false
    autoResumeAttemptedKey.current = autoResumeAttemptKey
    autoFallbackStream.current = undefined
    setAutoResumeStage("inactive")
    setStreamResolutionError(undefined)
  }, [autoResumeAttemptKey])

  const clearSavedPlaybackSource = useCallback(() => {
    const progressToClear = activeProgress?.playbackSource
      ? activeProgress
      : initialProgress?.playbackSource
        ? initialProgress
        : undefined
    if (!progressToClear?.playbackSource || !activeVideoId) return
    void applyProgressOperation(profileId, {
      type: "upsert",
      identity: { ...progressIdentity(progressToClear), videoId: activeVideoId },
      name: progressToClear.name,
      ...(progressToClear.poster ? { poster: progressToClear.poster } : {}),
      ...(progressToClear.videoTitle ? { videoTitle: progressToClear.videoTitle } : {}),
      positionMs: progressToClear.positionMs,
      durationMs: progressToClear.durationMs,
      watched: progressToClear.watched,
      playbackSource: null,
      checkpointSessionId: crypto.randomUUID(),
      checkpointSequence: 1,
    })
      .then(() =>
        Promise.all([
          queryClient.invalidateQueries({ queryKey: ["progress", profileId] }),
          queryClient.invalidateQueries({ queryKey: ["series-progress", profileId] }),
        ]),
      )
      .catch(() => undefined)
  }, [activeProgress, activeVideoId, initialProgress, profileId, queryClient])

  const handleAutoRecoveryStarted = useCallback(() => {
    autoFallbackStream.current = undefined
    setAutoResumeStage("inactive")
  }, [])

  const handleAutoRecoveryFailed = useCallback(() => {
    const savedSourceWasUsed = autoRecoveryUsedSavedSource.current
    autoRecoveryUsedSavedSource.current = false
    if (savedSourceWasUsed) clearSavedPlaybackSource()
    autoRecoveryFailedStream.current = autoRecoveryCandidate.current
    autoRecoveryCandidate.current = undefined
    const fallback = autoFallbackStream.current
    autoFallbackStream.current = undefined
    if (autoResolutionPending.current) {
      autoRecoveryFailurePending.current = true
      setPlaying(undefined)
      setAutoResumeStage("resolving")
      return
    }
    if (fallback) {
      setPlaying(fallback)
      setAutoResumeStage("starting")
      return
    }
    setPlaying(undefined)
    setAutoResumeStage("picker")
    setStreamResolutionError("The source could not be started. Choose another source below.")
  }, [clearSavedPlaybackSource])

  const openEpisodeSources = (video: Video) => {
    episodeTransition.current += 1
    cancelPendingAutoResume()
    setStreamResolutionError(undefined)
    setPlaying(undefined)
    setSelectedVideoId(video.id)
    setSelectedSeason(video.season ?? 1)
    seriesReturnVideoId.current = video.id
  }

  /**
   * Starts a video of this title on the best automatic source, or lands on its
   * source list when none qualifies. Omit [video] for a movie.
   */
  const playAutomatically = async (video?: Video) => {
    const videoId = video?.id ?? item.id
    const transition = ++episodeTransition.current
    cancelPendingAutoResume()
    setStreamResolutionError(undefined)
    const showSources = (message: string) => {
      if (video) openEpisodeSources(video)
      else setPlaying(undefined)
      setStreamResolutionError(message)
    }
    try {
      const resolved = await queryClient.fetchQuery({
        queryKey: ["streams", item.type, videoId, addonIds, "automatic"],
        queryFn: () => resolveStreams(addons, item.type, videoId),
        staleTime: 5 * 60 * 1000,
      })
      if (transition !== episodeTransition.current) return
      const savedSource = playbackSourceForMediaVideo(
        mediaProgress,
        item.type,
        item.id,
        videoId,
        video,
      )
      const candidate = rankAutomaticStreams(
        resolved,
        playing ? playbackSourceForStream(playing) : undefined,
        savedSource,
      )[0]
      if (!candidate) {
        showSources("No automatic source was available. Choose a source below.")
        return
      }
      if (video) {
        setSelectedVideoId(video.id)
        setSelectedSeason(video.season ?? 1)
        seriesReturnVideoId.current = video.id
      }
      setPlaying(candidate)
    } catch {
      if (transition !== episodeTransition.current) return
      showSources("The next source could not be resolved. Choose a source below.")
    }
  }
  const updateWatchPartySession = useCallback(
    (next: WatchPartySession | undefined) => {
      setWatchPartySession(next)
      onWatchPartySessionChange?.(next)
    },
    [onWatchPartySessionChange],
  )

  const handleRemoteMedia = useCallback(
    (media?: WatchPartyMedia) => {
      if (watchPartySession?.role !== "guest") return
      onWatchPartyMediaChange?.(media, watchPartySession)
    },
    [onWatchPartyMediaChange, watchPartySession],
  )

  /** Queued episodes of this title play in place; anything else reopens under its own title. */
  const playQueued = (queued: QueueItem) => {
    const video =
      queued.mediaType === item.type && queued.mediaId === item.id
        ? videos.find((candidate) => candidate.id === queued.videoId)
        : undefined
    if (!video) {
      onPlayQueued(queued)
      return
    }
    return playAutomatically(video)
  }

  const queuedNext = activeVideoId ? nextQueuedItem(queue.items, item.id, activeVideoId) : undefined
  const upNext: PlayerUpNext | undefined = queuedNext
    ? queuedUpNext(queuedNext)
    : nextEpisode && episodeUpNext(meta.name, nextEpisode)
  const playUpNext = () => {
    if (queuedNext) return playQueued(queuedNext)
    if (nextEpisode) return playAutomatically(nextEpisode)
  }

  useEffect(() => {
    if (!queueStarting || queueStartRequested.current) return
    if (item.type === "series" && metadata.isPending) return
    queueStartRequested.current = true
    if (item.type === "series" && !selectedVideo) {
      setQueueStarting(false)
      return
    }
    void playAutomatically(selectedVideo).finally(() => setQueueStarting(false))
  })

  // A queued item leaves the queue once its playback starts, however it was
  // opened. The guard keeps a failed write from being retried in a loop.
  const playingKey = playing?.key
  useEffect(() => {
    if (!playingKey || !activeVideoId) return
    const remaining = queueAfterPlaybackStarted(queue.items, item.id, activeVideoId)
    if (remaining.length === queue.items.length) return
    const playbackKey = `${activeVideoId}:${playingKey}`
    if (consumedPlayback.current === playbackKey) return
    consumedPlayback.current = playbackKey
    queue.set(remaining)
  }, [activeVideoId, item.id, playingKey, queue])

  return (
    <>
      <div
        className="media-details fixed inset-0 z-30 overflow-hidden bg-zinc-950"
        role="dialog"
        aria-modal="true"
        aria-label={`${meta.name} details`}
      >
        <nav
          className="absolute inset-x-0 top-0 z-20 flex items-center justify-between p-3 sm:p-5"
          aria-label="Media details"
        >
          <Button
            variant="ghost"
            size="icon"
            className="bg-black/25 backdrop-blur-md max-md:bg-black/70 max-md:backdrop-blur-none"
            aria-label="Back"
            onClick={onClose}
          >
            <ArrowLeft size={19} />
          </Button>
        </nav>

        {/* Phones scroll one page: artwork, summary, then sources or episodes. From md up, two fixed columns. */}
        <main
          ref={pageRef}
          className={cn(
            "relative h-dvh overscroll-contain px-4 md:grid md:min-h-0 md:grid-cols-[minmax(0,1fr)_minmax(390px,36vw)] md:grid-rows-1 md:gap-5 md:overflow-visible md:p-5",
            streamSelectionLoading ? "overflow-hidden" : "overflow-y-auto",
          )}
        >
          <div className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-56 overflow-hidden md:h-full">
            <Backdrop
              src={episodeMode ? selectedVideo?.thumbnail : meta.background}
              fallback={meta.poster}
            />
            {/* Phones: fade out before the text starts. Wider: dark behind the text column, open top right. */}
            <div className="absolute inset-0 bg-[linear-gradient(0deg,rgba(9,9,11,1)_0%,rgba(9,9,11,.72)_26%,rgba(9,9,11,0)_64%)] md:hidden" />
            <div className="absolute inset-0 hidden bg-[linear-gradient(90deg,rgba(9,9,11,.82)_0%,rgba(9,9,11,.6)_min(30%,28rem),rgba(9,9,11,.42)_min(58%,54rem),rgba(9,9,11,0)_min(85%,78rem))] md:block" />
            <div className="absolute inset-0 hidden bg-[linear-gradient(0deg,rgba(9,9,11,.9)_0%,rgba(9,9,11,.5)_45%,rgba(9,9,11,0)_85%)] md:block" />
          </div>
          {/* mt-auto rather than items-end: a summary taller than the window scrolls instead of losing its top. */}
          <div className="md:flex md:min-h-0 md:overflow-y-auto md:px-5 md:pb-[clamp(1rem,5vh,3.5rem)] md:pr-[clamp(1rem,4vw,5rem)] md:pt-12">
            <div className="w-full max-w-5xl md:mt-auto">
              {episodeMode && selectedVideo ? (
                <EpisodeSummary
                  meta={meta}
                  video={selectedVideo}
                  profileId={profileId}
                  progress={progress.data ?? []}
                />
              ) : (
                <MediaSummary
                  meta={meta}
                  profileId={profileId}
                  onBrowse={onBrowse ? browse : undefined}
                />
              )}
            </div>
          </div>

          {!queueStarting && item.type === "series" && !episodeMode ? (
            <EpisodeSelector
              stacked
              queue={queue}
              queueMedia={meta}
              videos={videos}
              loading={metadata.isLoading}
              progress={progress.data ?? []}
              media={mediaForWatchActions(meta)}
              show={{
                name: meta.name,
                logo: meta.logo,
                poster: meta.poster,
                description: meta.description,
                releaseInfo: meta.releaseInfo,
              }}
              onWatchAction={async (targets, watched) => {
                try {
                  await setVideosWatched(
                    profileId,
                    mediaForWatchActions(meta),
                    targets,
                    progress.data ?? [],
                    watched,
                  )
                } finally {
                  await Promise.all([
                    queryClient.invalidateQueries({ queryKey: ["progress", profileId] }),
                    queryClient.invalidateQueries({ queryKey: ["series-progress", profileId] }),
                  ])
                }
              }}
              season={selectedSeason}
              restoreScrollTop={episodeRailScrollTop.current}
              focusVideoId={seriesReturnVideoId.current}
              autoPositionVideoId={seriesSelectorTarget?.id}
              onSeasonChange={(season) => {
                episodeRailScrollTop.current = 0
                seriesReturnVideoId.current = undefined
                seriesSeasonManuallySelected.current = true
                setSelectedSeason(season)
              }}
              onScroll={(scrollTop) => {
                episodeRailScrollTop.current = scrollTop
              }}
              onSelect={(video) => {
                cancelPendingAutoResume()
                seriesReturnVideoId.current = video.id
                seriesPageScrollTop.current = pageRef.current?.scrollTop ?? 0
                setSelectedVideoId(video.id)
              }}
            />
          ) : streamSelectionLoading ? (
            <StreamSelectionLoading
              artwork={{
                background: meta.background,
                logo: meta.logo,
                poster: meta.poster,
              }}
              title={selectedVideo?.title ?? meta.name}
              hasNextEpisode={Boolean(nextEpisode)}
              onBack={() => {
                cancelPendingAutoResume()
                onClose()
              }}
            />
          ) : (
            <StreamRail
              streams={streams.data ?? []}
              loading={streams.isFetching}
              error={streamResolutionError}
              videoTitle={selectedVideo?.title ?? meta.name}
              resumeFrom={resumeFrom}
              addons={streamAddons}
              selectedAddonId={streamAddonId}
              onSelectAddon={selectStreamAddon}
              onRefresh={() => {
                setStreamResolutionError(undefined)
                void streams.refetch()
              }}
              onPlay={(stream) => {
                cancelPendingAutoResume()
                setStreamResolutionError(undefined)
                setPlaying(stream)
              }}
              onOpenExternally={(url) => {
                setStreamResolutionError(undefined)
                void openInExternalPlayer(
                  url,
                  nativeMediaTitle({
                    mediaType: item.type,
                    mediaId: item.id,
                    name: meta.name,
                    videoTitle: selectedVideo?.title,
                    season: selectedVideo?.season,
                    episode: selectedVideo?.episode,
                  }),
                ).catch(() =>
                  setStreamResolutionError("No external player could open this source."),
                )
              }}
              onBackToSeries={
                episodeMode && selectedVideo
                  ? () => {
                      setSelectedSeason(selectedVideo.season ?? 1)
                      seriesReturnVideoId.current = selectedVideo.id
                      setSelectedVideoId(undefined)
                    }
                  : undefined
              }
              onBack={streamSelectionReturnToHome ? onClose : undefined}
              onManageAddons={manageAddons}
            />
          )}
        </main>
      </div>

      {playing && playingUrl && (
        <Player
          accountId={accountId}
          url={playingUrl}
          type={item.type}
          videoId={activeVideoId!}
          profileId={profileId}
          playbackSource={playbackSourceForStream(playing)}
          progressMetadata={{
            mediaType: item.type,
            mediaId: item.id,
            name: meta.name,
            poster: meta.poster,
            videoTitle: selectedVideo?.title,
            season: selectedVideo?.season,
            episode: selectedVideo?.episode,
          }}
          artwork={{
            background: meta.background,
            logo: meta.logo,
            poster: meta.poster,
          }}
          addons={addons}
          seriesContext={
            selectedVideo
              ? {
                  name: meta.name,
                  show: {
                    name: meta.name,
                    logo: meta.logo,
                    poster: meta.poster,
                    description: meta.description,
                    releaseInfo: meta.releaseInfo,
                  },
                  media: mediaForWatchActions(meta),
                  onWatchAction: async (targets, watched) => {
                    try {
                      await setVideosWatched(
                        profileId,
                        mediaForWatchActions(meta),
                        targets,
                        progress.data ?? [],
                        watched,
                      )
                    } finally {
                      await Promise.all([
                        queryClient.invalidateQueries({ queryKey: ["progress", profileId] }),
                        queryClient.invalidateQueries({ queryKey: ["series-progress", profileId] }),
                      ])
                    }
                  },
                  videos,
                  progress: progress.data ?? [],
                  currentVideoId: selectedVideo.id,
                }
              : undefined
          }
          upNext={upNext}
          queue={{
            controls: queue,
            media:
              item.type === "series"
                ? { id: meta.id, type: meta.type, name: meta.name, poster: meta.poster }
                : undefined,
            onPlay: playQueued,
          }}
          onSelectEpisode={openEpisodeSources}
          onNextEpisode={upNext ? playUpNext : undefined}
          onEnded={continueAfterEnd}
          autoRecoveryAttempt={autoResumeStage === "starting"}
          onAutoRecoveryStarted={handleAutoRecoveryStarted}
          onAutoRecoveryFailed={handleAutoRecoveryFailed}
          onClose={() => {
            episodeTransition.current += 1
            cancelPendingAutoResume()
            setPlaying(undefined)
          }}
          partySession={watchPartySession}
          onWatchParty={() => setWatchPartyOpen(true)}
          onRemoteMedia={handleRemoteMedia}
        />
      )}
      <WatchPartyDialog
        presentation={playingUrl ? "sidebar" : "modal"}
        open={watchPartyOpen}
        onOpenChange={setWatchPartyOpen}
        profile={{ id: profileId, name: "", isKids: false }}
        media={activePartyMedia}
        initialParty={initialWatchPartyParty}
        initialSession={initialWatchPartySession}
        onPartyJoined={(party, session) => {
          onWatchPartyJoined?.(party, session)
          setWatchPartyOpen(false)
        }}
        onPartyMediaChange={onWatchPartyMediaChange}
        onSessionChange={updateWatchPartySession}
      />
    </>
  )
}

/** Title block. On phones it fills the artwork strip and sits at its bottom edge, below the back button. */
const summaryTitleClass = "max-md:flex max-md:min-h-52 max-md:flex-col max-md:items-start max-md:justify-end max-md:pt-16"

/** Action row. On phones it moves above the synopsis and its buttons share the full width. */
const summaryActionsClass =
  "flex flex-wrap items-center gap-3 max-md:mt-4 max-md:gap-2 max-md:*:grow max-md:[&_button]:px-2 md:mt-[clamp(1rem,2.6vh,1.75rem)]"

/** Whether a synopsis can run past the two lines phones show. */
function isLongSynopsis(text: string | undefined): boolean {
  return (text?.length ?? 0) > 80
}

/** Phones only: expands the synopsis and credits, which wider layouts always show. */
function MoreToggle({ expanded, onToggle }: { expanded: boolean; onToggle: () => void }) {
  return (
    <button
      type="button"
      className="order-1 self-start rounded py-2 text-sm font-semibold text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-400 md:hidden"
      aria-expanded={expanded}
      onClick={onToggle}
    >
      {expanded ? "Less" : "More"}
    </button>
  )
}

function MediaSummary({
  meta,
  profileId,
  onBrowse,
}: {
  meta: MetaItem
  profileId: string
  onBrowse?: (target: MetadataBrowseTarget) => void
}) {
  const queue = useQueueControls(profileId)
  const trailer = trailerUrl(meta)
  const description = meta.description?.trim()
  const awards = meta.awards?.trim()
  const facts = [meta.runtime, meta.releaseInfo ?? displayDate(meta.released), meta.contentRating]
    .map((fact) => fact?.trim())
    .filter((fact): fact is string => Boolean(fact))
  const imdbRating = meta.imdbRating?.trim()
  const darkLogo = useDarkLogo(meta.logo)
  const [expanded, setExpanded] = useState(false)
  const hasCredits = Boolean(
    meta.genres?.length || meta.director?.length || meta.cast?.length || meta.writer?.length || meta.country || awards,
  )
  return (
    <section className="max-md:flex max-md:flex-col" aria-labelledby="media-title">
      <div className={summaryTitleClass}>
        {meta.logo ? (
          <button
            type="button"
            className="block rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-400"
            aria-label={`Search for ${meta.name}`}
            disabled={!onBrowse}
            onClick={() => onBrowse?.({ kind: "search", value: meta.name })}
          >
            <Artwork
              // min-w gives wide wordmarks presence; object-contain keeps tall logos inside max-h.
              className={cn(
                "mb-1 max-h-[clamp(3.5rem,12vh,7rem)] w-auto min-w-[min(22rem,60vw)] max-w-[min(28rem,75vw)] object-contain object-left-bottom drop-shadow-[0_2px_18px_rgba(0,0,0,.7)]",
                darkLogo && "brightness-0 invert",
              )}
              src={meta.logo}
              alt={meta.name}
            />
          </button>
        ) : (
          <button
            type="button"
            className="block max-w-4xl rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-400"
            disabled={!onBrowse}
            onClick={() => onBrowse?.({ kind: "search", value: meta.name })}
          >
            <h1
              id="media-title"
              className="font-display text-[clamp(2.25rem,5vw,5rem)] font-semibold leading-[.96] tracking-tight"
            >
              {meta.name}
            </h1>
          </button>
        )}
        {meta.logo && (
          <h1 id="media-title" className="sr-only">
            {meta.name}
          </h1>
        )}
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-sm font-medium text-zinc-200">
        {facts.map((fact) => (
          <span key={fact}>{fact}</span>
        ))}
        {imdbRating && (
          <span className="flex items-center gap-1.5">
            <Star className="fill-warning-400 text-warning-400" size={14} />
            {imdbRating}
            <span className="rounded bg-warning-400 px-1 py-0.5 text-[9px] font-black text-zinc-950">
              IMDb
            </span>
          </span>
        )}
      </div>

      {description ? (
        <p
          className={cn(
            "mt-[clamp(.75rem,2vh,1.35rem)] max-w-3xl text-[15px] leading-6 text-zinc-200 max-md:order-1 md:line-clamp-4",
            !expanded && "max-md:line-clamp-2",
          )}
        >
          {description}
        </p>
      ) : (
        <p className="mt-4 text-sm italic text-zinc-400 max-md:order-1">No synopsis was supplied.</p>
      )}
      {(hasCredits || isLongSynopsis(description)) && (
        <MoreToggle expanded={expanded} onToggle={() => setExpanded((current) => !current)} />
      )}
      <dl
        className={cn(
          "mt-[clamp(.75rem,2.2vh,1.5rem)] max-w-3xl max-md:order-2 max-md:mt-1 md:grid",
          expanded ? "grid" : "hidden",
          "grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-4 gap-y-2 max-md:items-start",
        )}
      >
        <MetadataChips
          label="Genres"
          values={meta.genres}
          onSelect={
            onBrowse ? (value) => onBrowse({ kind: "genre", value, mediaType: meta.type }) : undefined
          }
        />
        <Credits label="Directors" values={meta.director} onSelect={onBrowse} />
        <Credits label="Cast" values={meta.cast} onSelect={onBrowse} />
        <Credits label="Writers" values={meta.writer} onSelect={onBrowse} />
        {meta.country && <Credits label="Country" values={[meta.country]} onSelect={onBrowse} />}
        {awards && <MetadataText label="Awards" value={awards} />}
      </dl>

      <div className={summaryActionsClass}>
        {trailer && (
          <Button
            className="max-md:bg-zinc-800 max-md:text-zinc-100 max-md:hover:bg-zinc-700"
            onClick={() => window.open(trailer, "_blank", "noopener,noreferrer")}
          >
            <CirclePlay size={17} />
            Trailer
          </Button>
        )}
        <LibraryToggle profileId={profileId} item={meta} />
        <QueueToggle queue={queue} item={queueItemFor(meta)} />
      </div>
    </section>
  )
}

function EpisodeSummary({
  meta,
  video,
  profileId,
  progress,
}: {
  meta: MetaItem
  video: Video
  profileId: string
  progress: WatchProgress[]
}) {
  const queue = useQueueControls(profileId)
  const state = progress.find((item) => item.videoId === video.id)
  const watchState = episodeWatchState(state)
  const percent = episodeProgressPercent(state)
  const visiblePercent = watchState === "in-progress" ? `${percent}%` : undefined
  const description = video.overview ?? video.description
  const [expanded, setExpanded] = useState(false)
  return (
    <section className="max-md:flex max-md:flex-col" aria-labelledby="episode-title">
      <div className={summaryTitleClass}>
        <p className="mb-2 text-xs font-semibold uppercase tracking-[0.2em] text-amber-300">
          {meta.name} · {episodeLabel(video)}
        </p>
        <h1
          id="episode-title"
          className="max-w-4xl font-display text-[clamp(2.25rem,5vw,4.5rem)] font-semibold leading-[.98] tracking-tight"
        >
          {video.title ?? episodeLabel(video)}
        </h1>
      </div>
      <div className="mt-[clamp(.75rem,2vh,1.25rem)] flex flex-wrap gap-x-5 gap-y-2 text-sm text-zinc-300">
        {video.released && (
          <span className="flex items-center gap-2">
            <Calendar size={15} />
            {displayDate(video.released)}
          </span>
        )}
        {video.runtime && (
          <span className="flex items-center gap-2">
            <Clock3 size={15} />
            {video.runtime}
          </span>
        )}
        {video.available != null && (
          <span className={video.available ? "text-emerald-300" : "text-zinc-400"}>
            {video.available ? "Available" : "Not yet available"}
          </span>
        )}
      </div>
      <p
        className={cn(
          "mt-[clamp(.75rem,2vh,1.35rem)] max-w-4xl text-sm leading-6 text-zinc-300 max-md:order-1 md:line-clamp-5",
          !expanded && "max-md:line-clamp-2",
        )}
      >
        {description ?? "No episode overview was supplied."}
      </p>
      {isLongSynopsis(description) && (
        <MoreToggle expanded={expanded} onToggle={() => setExpanded((current) => !current)} />
      )}
      <p className="mt-3 flex items-center gap-2 text-sm text-zinc-400">
        <span className="inline-block h-1.5 w-24 overflow-hidden rounded-full bg-white/10">
          <span
            className="block h-full bg-amber-400"
            style={{ width: `${watchState === "watched" ? 100 : percent}%` }}
          />
        </span>
        {visiblePercent}
      </p>
      <div className={summaryActionsClass}>
        <EpisodeWatchAction
          profileId={profileId}
          item={state}
          video={video}
          media={{ type: meta.type, id: meta.id, name: meta.name, poster: meta.poster }}
        />
        <LibraryToggle profileId={profileId} item={meta} />
        <QueueToggle
          queue={queue}
          item={queueItemFor(meta, video)}
          canQueue={isReleasedEpisode(video)}
        />
      </div>
    </section>
  )
}

function StreamRail({
  streams,
  loading,
  error,
  videoTitle,
  resumeFrom,
  addons,
  selectedAddonId,
  onSelectAddon,
  onRefresh,
  onPlay,
  onOpenExternally,
  onBackToSeries,
  onBack,
  onManageAddons,
}: {
  streams: ResolvedStream[]
  loading: boolean
  error?: string
  videoTitle: string
  resumeFrom?: string
  addons: InstalledAddon[]
  selectedAddonId?: string
  onSelectAddon: (addonId?: string) => void
  onRefresh: () => void
  onPlay: (stream: ResolvedStream) => void
  onOpenExternally: (url: string) => void
  onBackToSeries?: () => void
  onBack?: () => void
  onManageAddons?: () => void
}) {
  const back = onBackToSeries ?? onBack
  const empty = !loading && streams.length === 0
  const refresh = (
    <Button
      size="icon"
      variant="ghost"
      className="size-8 shrink-0 rounded-full"
      aria-label="Refresh sources"
      disabled={loading}
      onClick={onRefresh}
    >
      <RefreshCw className={loading ? "animate-spin" : ""} size={15} />
    </Button>
  )
  return (
    <aside className="flex flex-col bg-zinc-950 max-md:-mx-4 max-md:mt-4 max-md:border-t max-md:border-white/10 max-md:pb-6 md:min-h-0 md:overflow-y-auto md:rounded-2xl md:border md:border-white/10 md:shadow-2xl md:shadow-black/40">
      <div className="z-10 flex items-center gap-2 bg-zinc-950/95 px-4 py-4 max-md:pb-2 md:sticky md:top-0 md:rounded-t-2xl md:border-b md:border-white/8 md:backdrop-blur">
        {back && (
          <Button
            size="icon"
            variant="ghost"
            className="shrink-0"
            aria-label={onBackToSeries ? "Back to series episodes" : "Back"}
            onClick={back}
          >
            <ArrowLeft size={17} />
          </Button>
        )}
        <div className="min-w-0 flex-1">
          {/* On phones the title is already right above, so "Sources" is the heading. */}
          <p className="text-xs font-medium text-zinc-400 max-md:font-display max-md:text-lg max-md:font-semibold max-md:text-white">Sources</p>
          <h2 className="mt-0.5 line-clamp-1 font-display text-lg font-semibold max-md:sr-only">{videoTitle}</h2>
        </div>
        {addons.length === 0 && refresh}
      </div>
      {resumeFrom && (
        <p
          aria-label={`Resume from ${resumeFrom}`}
          className="mx-2 mt-3 mb-2 w-fit max-w-[calc(100%-1rem)] rounded-full bg-zinc-800 px-4 py-2.5 text-sm font-semibold text-zinc-100"
        >
          Resume from <span className="tabular-nums">{resumeFrom}</span>
        </p>
      )}
      {addons.length > 0 && (
      <div className="flex shrink-0 items-center gap-2 overflow-x-auto px-4 py-3 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {refresh}
        <Button
          size="sm"
          variant={selectedAddonId == null ? "default" : "secondary"}
          className="shrink-0 rounded-full"
          aria-pressed={selectedAddonId == null}
          onClick={() => onSelectAddon(undefined)}
        >
          All
        </Button>
        {addons.map((addon) => (
          <Button
            key={addon.id}
            size="sm"
            variant={selectedAddonId === addon.id ? "default" : "secondary"}
            className="shrink-0 rounded-full"
            aria-pressed={selectedAddonId === addon.id}
            onClick={() => onSelectAddon(addon.id)}
          >
            {addon.manifest.name}
          </Button>
        ))}
      </div>
      )}
      {error && (
        <p
          role="alert"
          className="m-2 rounded-xl border border-warning-400/25 bg-warning-400/8 p-3 text-xs leading-5 text-warning-100"
        >
          {error}
        </p>
      )}
      {loading && (
        <p className="flex items-center gap-2 bg-black/65 px-3 py-6 text-sm text-zinc-300">
          <LoaderCircle className="animate-spin" size={16} />
          Asking installed add-ons…
        </p>
      )}
      {empty && (
        <EmptyState
          className="flex-1 py-10"
          icon={CirclePlay}
          title="No streams found"
          description="None of your add-ons returned a source for this title."
          actions={onManageAddons && <Button onClick={onManageAddons}>Manage add-ons</Button>}
        />
      )}
      <div className="space-y-2 px-2 pb-2">
        {streams.map((stream) => {
          const title = stream.name ?? stream.title ?? stream.addonName
          const description =
            stream.description ?? stream.title ?? `Provided by ${stream.addonName}`
          const directUrl = isPlayableStreamUrl(stream.url) ? stream.url : undefined
          return (
            <div
              className="rounded-xl border border-white/8 bg-white/[0.035] p-3.5 transition hover:border-white/20 hover:bg-white/[0.065]"
              key={stream.key}
            >
              <div className="flex items-start gap-3">
                <div className="min-w-0 flex-1">
                  <p className="whitespace-pre-wrap text-sm font-semibold [overflow-wrap:anywhere]">
                    {title}
                  </p>
                  <p className="mt-1 whitespace-pre-wrap text-xs leading-5 text-zinc-400 [overflow-wrap:anywhere]">
                    {description}
                  </p>
                  <p className="mt-1.5 text-[11px] font-medium text-zinc-400">{stream.addonName}</p>
                </div>
                {streamPlaybackUrl(stream) ? (
                  <div className="flex shrink-0 gap-1.5">
                    {directUrl && (
                      <Button
                        size="icon"
                        variant="secondary"
                        aria-label={`Open ${title} in external player`}
                        title="Open in external player"
                        onClick={() => onOpenExternally(directUrl)}
                      >
                        <MonitorPlay size={16} />
                      </Button>
                    )}
                    <Button size="icon" aria-label={`Play ${title}`} onClick={() => onPlay(stream)}>
                      <Play size={16} />
                    </Button>
                  </div>
                ) : stream.externalUrl ? (
                  <Button
                    size="icon"
                    variant="secondary"
                    aria-label={`Open ${title}`}
                    onClick={() => window.open(stream.externalUrl, "_blank", "noopener,noreferrer")}
                  >
                    <ExternalLink size={16} />
                  </Button>
                ) : (
                  <span className="mt-2 text-[10px] text-zinc-500" title="Native playback required">
                    Native
                  </span>
                )}
              </div>
            </div>
          )
        })}
      </div>
    </aside>
  )
}

function StreamSelectionLoading({
  artwork,
  title,
  hasNextEpisode,
  onBack,
}: {
  artwork: PlayerArtwork
  title: string
  hasNextEpisode: boolean
  onBack: () => void
}) {
  const [fullscreen, setFullscreen] = useState(false)
  const [spaciousViewport, setSpaciousViewport] = useState(() =>
    usesExpandedPlayerControls(window.innerWidth, window.innerHeight),
  )
  const expandedControls = fullscreen || spaciousViewport

  useEffect(() => {
    let cancelled = false
    let unsubscribe: (() => void) | undefined

    const syncLayout = () => {
      setSpaciousViewport(usesExpandedPlayerControls(window.innerWidth, window.innerHeight))
      void nativeFullscreen()
        .then((value) => {
          if (!cancelled) setFullscreen(value)
        })
        .catch(() => undefined)
    }

    syncLayout()
    window.addEventListener("resize", syncLayout)
    if (window.__CONDUIT_ELECTRON__) {
      void onNativeFullscreenChange((value) => {
        if (!cancelled) setFullscreen(value)
      })
        .then((removeListener) => {
          if (cancelled) removeListener()
          else unsubscribe = removeListener
        })
        .catch(() => undefined)
    }

    return () => {
      cancelled = true
      window.removeEventListener("resize", syncLayout)
      unsubscribe?.()
    }
  }, [])

  return (
    <div className="saved-stream-loading-overlay absolute inset-0 z-40 overflow-hidden bg-black">
      <DesktopPlayerOpeningOverlay artwork={artwork} title={title} />
      <DesktopPlayerChrome
        expandedControls={expandedControls}
        visible
        fullscreen={fullscreen}
        fullscreenDisabled
        heading={
          <div className="min-w-0 drop-shadow-lg">
            <h2
              className={`truncate font-display font-semibold ${
                expandedControls ? "text-2xl" : "text-lg"
              }`}
            >
              {title}
            </h2>
          </div>
        }
        description={
          <p className={`mt-1 truncate text-zinc-400 ${expandedControls ? "text-sm" : "text-xs"}`}>
            Loading saved stream…
          </p>
        }
        onBack={onBack}
        bottom={
          <>
            <div className="flex items-center gap-3" data-native-overlay>
              <span
                className={`player-time player-time-elapsed tabular-nums text-zinc-300 ${
                  expandedControls ? "text-base" : "text-sm"
                }`}
                aria-label="Elapsed time"
              >
                --:--:--
              </span>
              <input
                className={`player-seek block min-w-0 flex-1 cursor-pointer ${
                  expandedControls ? "h-2" : "h-1.5"
                }`}
                style={{ "--player-progress": "0%", "--player-buffered": "0%" } as CSSProperties}
                type="range"
                min={0}
                max={0}
                step={0.1}
                value={0}
                aria-label="Seek"
                disabled
              />
              <button
                className={`player-time player-time-duration cursor-pointer border-0 p-0 tabular-nums text-zinc-300 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-300 ${
                  expandedControls ? "text-base" : "text-sm"
                }`}
                type="button"
                aria-label="End time. Click to show time remaining."
                title="Click to show time remaining"
                disabled
              >
                --:--:--
              </button>
            </div>

            <div
              className={`flex items-center ${
                expandedControls ? "mt-5 gap-3" : "mt-3 gap-1 sm:gap-2"
              }`}
              data-native-overlay
            >
              <DesktopPlayerControl label="Pause" expanded={expandedControls} disabled>
                <Pause size={22} />
              </DesktopPlayerControl>
              {hasNextEpisode && (
                <DesktopPlayerControl label="Next episode" expanded={expandedControls} disabled>
                  <SkipForward size={21} />
                </DesktopPlayerControl>
              )}
              <DesktopPlayerControl label="Mute" expanded={expandedControls} disabled>
                <Volume2 size={21} />
              </DesktopPlayerControl>
              <input
                className={`player-volume hidden sm:block ${expandedControls ? "w-32" : "w-20"}`}
                style={{ "--player-volume": "0%" } as CSSProperties}
                type="range"
                min={0}
                max={100}
                value={0}
                aria-label="Volume"
                disabled
              />
              <div className="flex-1" />
              <DesktopPlayerControl label="Audio" expanded={expandedControls} disabled>
                <Languages size={21} />
              </DesktopPlayerControl>
              <DesktopPlayerControl label="Subtitles" expanded={expandedControls} disabled>
                <Captions size={22} />
              </DesktopPlayerControl>
              <DesktopPlayerControl label="Video scale" expanded={expandedControls} disabled>
                <Scaling size={21} />
              </DesktopPlayerControl>
            </div>
          </>
        }
      />
    </div>
  )
}

function partyMediaKey(media: WatchPartyMedia): string {
  return [media.type, media.mediaId, media.videoId, media.season ?? "", media.episode ?? ""].join(
    ":",
  )
}

function EpisodeWatchAction({
  profileId,
  item,
  video,
  media,
}: {
  profileId: string
  item?: WatchProgress
  video: Video
  media: { type: string; id: string; name: string; poster?: string }
}) {
  const queryClient = useQueryClient()
  const mutation = useMutation({
    mutationFn: () => setEpisodeWatched(profileId, media, video, item, !item?.watched),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["progress", profileId] }),
        queryClient.invalidateQueries({ queryKey: ["series-progress", profileId] }),
      ])
    },
  })
  return (
    <Button variant="secondary" disabled={mutation.isPending} onClick={() => mutation.mutate()}>
      {item?.watched ? <RotateCcw size={16} /> : <Check size={16} />}
      Mark {item?.watched ? "unwatched" : "watched"}
    </Button>
  )
}

const metadataChipClass =
  "inline-flex h-7 items-center rounded-full bg-white/8 px-3 text-xs text-zinc-200"
const metadataChipButtonClass = `${metadataChipClass} transition hover:bg-amber-400 hover:text-zinc-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-400`

/** One `dt`/`dd` row of the details metadata grid. Renders nothing when there are no values. */
function MetadataChips({
  label,
  values,
  onSelect,
}: {
  label: string
  values?: string[]
  onSelect?: (value: string) => void
}) {
  const visibleValues = [...new Set(values?.map((value) => value.trim()).filter(Boolean) ?? [])]
  if (!visibleValues.length) return null
  return (
    <>
      <dt className="text-xs font-medium leading-7 text-zinc-400">{label}</dt>
      <dd className="flex min-w-0 flex-wrap gap-1.5 md:max-h-7 md:overflow-hidden">
        {visibleValues.map((value) =>
          onSelect ? (
            <button
              key={value}
              type="button"
              className={metadataChipButtonClass}
              onClick={() => onSelect(value)}
            >
              {value}
            </button>
          ) : (
            <span key={value} className={metadataChipClass}>
              {value}
            </span>
          ),
        )}
      </dd>
    </>
  )
}

/** Plain-text metadata row for facts that are not browsable. */
function MetadataText({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="text-xs font-medium leading-7 text-zinc-400">{label}</dt>
      <dd className="min-w-0 text-sm leading-7 text-zinc-300 md:line-clamp-1">{value}</dd>
    </>
  )
}

/** Credit row whose chips search for the person or value they name. */
function Credits({
  label,
  values,
  onSelect,
}: {
  label: string
  values?: string[]
  onSelect?: (target: MetadataBrowseTarget) => void
}) {
  return (
    <MetadataChips
      label={label}
      values={values}
      onSelect={onSelect ? (value) => onSelect({ kind: "search", value }) : undefined}
    />
  )
}

function Backdrop({ src, fallback }: { src?: string; fallback?: string }) {
  const image = src ?? fallback
  if (!image) return <div className="absolute inset-0 bg-zinc-950" />
  return <Artwork className="absolute inset-0 h-full w-full object-cover" src={image} alt="" />
}

function Artwork({
  src,
  className,
  alt,
  loading,
}: {
  src?: string
  className?: string
  alt: string
  loading?: "eager" | "lazy"
}) {
  const [failed, setFailed] = useState(false)
  useEffect(() => setFailed(false), [src])
  if (!src || failed) return null
  return (
    <img
      className={className}
      src={src}
      alt={alt}
      loading={loading}
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  )
}

async function resolveMetadata(addons: InstalledAddon[], item: CatalogItem): Promise<MetaItem> {
  const candidates = addonsForResource(addons, "meta", item.type, item.id)
  const results = await Promise.allSettled(
    candidates.map((addon) => loadMeta(addon.manifestUrl, item.type, item.id)),
  )
  const match = results.find(
    (result): result is PromiseFulfilledResult<MetaItem> => result.status === "fulfilled",
  )
  return normalizeMetaItem(match?.value, item)
}

async function resolveStreams(
  addons: InstalledAddon[],
  type: string,
  videoId: string,
): Promise<ResolvedStream[]> {
  return resolveStreamsProgressively(addons, type, videoId, () => undefined)
}

async function resolveStreamsProgressively(
  addons: InstalledAddon[],
  type: string,
  videoId: string,
  onUpdate: (streams: ResolvedStream[], pendingAddons: number) => void,
): Promise<ResolvedStream[]> {
  const candidates = addonsForResource(addons, "stream", type, videoId)
  const pending = candidates.map((addon, index) => ({
    index,
    promise: withTimeout(
      loadStreams(addon.manifestUrl, type, videoId),
      AUTO_SELECTION_STARTUP_TIMEOUT_MS,
    )
      .then((streams) => ({ addon, streams }))
      .catch(() => ({ addon, streams: [] })),
  }))
  const resolved: ResolvedStream[] = []

  while (pending.length) {
    const result = await Promise.race(
      pending.map(({ index, promise }) =>
        promise.then(({ addon, streams }) => ({ index, addon, streams })),
      ),
    )
    const resultIndex = pending.findIndex((entry) => entry.index === result.index)
    if (resultIndex >= 0) pending.splice(resultIndex, 1)
    resolved.push(...resolvedStreamsForAddon(result.addon, result.streams))
    onUpdate(resolved, pending.length)
  }

  return resolved
}

function resolvedStreamsForAddon(addon: InstalledAddon, streams: Stream[]): ResolvedStream[] {
  return streams.map((stream, index) => ({
    ...stream,
    addonId: addon.id,
    externalUrl: safeExternalUrl(stream.externalUrl),
    key: `${addon.id}:${index}:${stream.url ?? stream.infoHash ?? stream.externalUrl ?? "stream"}`,
    addonName: addon.manifest.name,
  }))
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
  return new Promise((resolve, reject) => {
    const timeout = window.setTimeout(
      () => reject(new Error("Stream request timed out")),
      timeoutMs,
    )
    promise.then(
      (value) => {
        window.clearTimeout(timeout)
        resolve(value)
      },
      (error: unknown) => {
        window.clearTimeout(timeout)
        reject(error)
      },
    )
  })
}
