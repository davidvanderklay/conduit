import { useEffect, useMemo, useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { AlertCircle, Check, Film, Info, LoaderCircle, Play, Trash2 } from "lucide-react"
import { api, type InstalledAddon, type LibraryItem, type WatchProgress } from "../lib/api"
import { addonsForResource } from "../lib/addons"
import { loadMeta, type CatalogItem, type MetaItem } from "../lib/core"
import {
  posterCaptionButtonClass,
  posterCaptionClass,
  posterCoverClass,
  posterTitleSlotClass,
} from "../lib/poster-layout"
import { orderLibraryItems, type LibrarySort } from "../lib/library-order"
import { useLibrary, useLibraryToggle } from "../lib/library"
import { catalogTitle, useAllowedTitles } from "../lib/ratings"
import { completionEpisodeIds, seriesWatchVideos } from "../lib/watch-status"
import { mediaForWatchActions, setEpisodeWatched, setVideosWatched } from "../lib/watch-actions"
import { PosterRating } from "./poster-rating"
import { PosterWatchStatus } from "./poster-watch-status"
import { useAddToCollectionAction } from "./add-to-collection"
import { PosterActionMenu } from "./poster-action-menu"
import { queueMenuActions } from "./queue"
import { queueItemFor } from "../lib/queue"
import { useQueueControls } from "../lib/use-queue"
import { PaginationControls } from "./pagination-controls"
import { PosterResumeButton } from "./poster-resume-button"
import { RatingLimitNotice } from "./rating-limit"
import { VirtualPosterGrid } from "./virtual-poster-grid"
import { Button } from "./ui/button"
import { Card } from "./ui/card"
import { PageHeader, pageClassName } from "./ui/page"
import { Select } from "./ui/select"
import { EmptyState } from "./ui/empty-state"

type Filter = "all" | "movie" | "series"

interface DisplayItem {
  item: LibraryItem
  catalogItem: CatalogItem | MetaItem
  metadataAvailable: boolean
}

const PAGE_SIZE = 48

const NO_ITEMS: LibraryItem[] = []

export function LibraryView({
  profileId,
  addons,
  onSelect,
  onMigrate,
  onBrowse,
}: {
  profileId: string
  addons: InstalledAddon[]
  onSelect: (item: CatalogItem, progress?: WatchProgress) => void
  onMigrate?: () => void
  /** Offered from the empty library so there is always a next step. */
  onBrowse?: () => void
}) {
  const [filter, setFilter] = useState<Filter>("all")
  const [sort, setSort] = useState<LibrarySort>("last-watched")
  const [page, setPage] = useState(0)
  const library = useLibrary(profileId)
  const progress = useQuery({
    queryKey: ["progress", profileId, "status"],
    queryFn: () =>
      api<{ items: WatchProgress[] }>(
        `/v1/profiles/${profileId}/progress?view=status&limit=1000`,
      ).then((result) => result.items),
  })
  const latestProgress = useMemo(() => {
    const latest = new Map<string, WatchProgress>()
    for (const entry of progress.data ?? []) {
      if (entry.videoId.startsWith("conduit:completion:")) continue
      const key = `${entry.mediaType}:${entry.mediaId}`
      const current = latest.get(key)
      if (!current || Date.parse(entry.updatedAt) > Date.parse(current.updatedAt)) {
        latest.set(key, entry)
      }
    }
    return latest
  }, [progress.data])
  const resumeProgress = useMemo(() => {
    const latest = new Map<string, WatchProgress>()
    for (const entry of progress.data ?? []) {
      if (
        entry.videoId.startsWith("conduit:completion:") ||
        entry.watched ||
        entry.positionMs < 1_000
      ) continue
      const key = `${entry.mediaType}:${entry.mediaId}`
      const current = latest.get(key)
      if (!current || Date.parse(entry.updatedAt) > Date.parse(current.updatedAt)) {
        latest.set(key, entry)
      }
    }
    return latest
  }, [progress.data])
  const allowed = useAllowedTitles(library.data?.items ?? NO_ITEMS, catalogTitle)
  const hidesAll = allowed.items.length === 0 && Boolean(library.data?.items.length)
  const filteredItems = useMemo(
    () => allowed.items.filter((item) => filter === "all" || item.type === filter),
    [filter, allowed.items],
  )
  const statusSort = sort === "watched" || sort === "not-watched"
  const statusMetadata = useQuery({
    queryKey: [
      "library-status-metadata",
      profileId,
      filteredItems
        .filter((item) => item.type === "series")
        .map((item) => `${item.type}:${item.id}:${item.updatedAt}`),
      addons.map((addon) => [addon.id, addon.enabled]),
    ],
    enabled: statusSort && Boolean(library.data),
    queryFn: () => resolveLibraryItems(
      filteredItems.filter((item) => item.type === "series"),
      addons,
    ),
  })
  const statusMetadataByMedia = useMemo(
    () => new Map((statusMetadata.data ?? []).map((entry) => [
      `${entry.item.type}:${entry.item.id}`,
      entry,
    ])),
    [statusMetadata.data],
  )
  const episodeIdsByMedia = useMemo(
    () => new Map((statusMetadata.data ?? []).map(({ item, catalogItem }) => [
      `${item.type}:${item.id}`,
      completionEpisodeIds("videos" in catalogItem ? (catalogItem.videos ?? []) : []),
    ])),
    [statusMetadata.data],
  )
  const orderingReady = !statusSort || statusMetadata.isSuccess
  const orderedItems = useMemo(() => {
    if (!orderingReady) return []
    return orderLibraryItems(filteredItems, progress.data ?? [], sort, episodeIdsByMedia)
  }, [episodeIdsByMedia, filteredItems, orderingReady, progress.data, sort])
  const pageItems = orderedItems.slice(page * PAGE_SIZE, (page + 1) * PAGE_SIZE)
  useEffect(() => setPage(0), [filter, sort])

  const resolved = useQuery({
    queryKey: [
      "library-metadata",
      profileId,
      pageItems.map((item) => `${item.type}:${item.id}:${item.updatedAt}`),
      addons.map((addon) => [addon.id, addon.enabled]),
      statusMetadata.dataUpdatedAt,
    ],
    enabled: Boolean(library.data) && orderingReady,
    queryFn: (): Promise<DisplayItem[]> =>
      resolveLibraryItems(pageItems, addons, statusMetadataByMedia),
  })
  const items = resolved.data ?? []

  return (
    <main className={pageClassName}>
      <PageHeader title="Library" description="Movies and series saved to this profile." />

      <div className="flex flex-wrap gap-3">
        <Select
          label="Media type"
          value={filter}
          options={[
            ["all", "All types"],
            ["movie", "Movies"],
            ["series", "Series"],
          ]}
          onChange={(value) => setFilter(value as Filter)}
        />
        <Select
          label="Sort library"
          value={sort}
          options={[
            ["last-watched", "By last watched"],
            ["name", "By name"],
            ["name-desc", "By name descending"],
            ["watched", "By watched"],
            ["not-watched", "By not watched"],
          ]}
          onChange={(value) => setSort(value as LibrarySort)}
        />
      </div>

      {(library.isLoading || resolved.isLoading || progress.isLoading || statusMetadata.isLoading) && (
        <div className="flex items-center justify-center gap-3 py-24 text-zinc-400">
          <LoaderCircle className="animate-spin text-amber-400" /> Loading your library…
        </div>
      )}
      {(library.isError || resolved.isError || progress.isError || statusMetadata.isError) && (
        <Card className="mt-8 border-red-900/70 bg-red-950/30 p-5 text-red-200">
          <AlertCircle className="mr-2 inline" size={18} />
          {library.error?.message ?? resolved.error?.message ?? statusMetadata.error?.message}
        </Card>
      )}
      {hidesAll && <RatingLimitNotice {...allowed} />}
      {orderingReady && resolved.data && items.length === 0 && !hidesAll && (
        <EmptyState
          className="mt-6"
          icon={Film}
          title={library.data?.items.length ? "No titles match this filter" : "Nothing saved yet"}
          description={
            library.data?.items.length ? undefined : "Titles you add to your library show up here."
          }
          actions={
            !library.data?.items.length && (
              <>
                {onBrowse && <Button onClick={onBrowse}>Browse titles</Button>}
                {onMigrate && (
                  <Button variant="secondary" onClick={onMigrate}>
                    Import from Stremio or Nuvio
                  </Button>
                )}
              </>
            )
          }
        />
      )}
      {items.length > 0 && (
        <div className="mt-9">
          <VirtualPosterGrid
            items={items}
            itemKey={({ item }) => `${item.type}:${item.id}`}
            renderItem={({ item, catalogItem, metadataAvailable }) => {
            const latest = latestProgress.get(`${item.type}:${item.id}`)
            const resume = resumeProgress.get(`${item.type}:${item.id}`)
            const percent =
              latest && latest.durationMs > 0
                ? Math.min(100, (latest.positionMs / latest.durationMs) * 100)
                : 0
            return (
              <div>
                <div className={`relative ${posterCoverClass}`}>
                  <button
                    className="absolute inset-0 w-full text-left"
                    aria-label={`View ${catalogItem.name}`}
                    onClick={() => onSelect(catalogItem, resume)}
                  >
                    {catalogItem.poster ? (
                      <img
                        className="h-full w-full object-cover"
                        src={catalogItem.poster}
                        alt=""
                        loading="lazy"
                        decoding="async"
                        width={300}
                        height={450}
                      />
                    ) : (
                      <div className="grid h-full place-items-center text-zinc-600">
                        <Film />
                      </div>
                    )}
                  </button>
                  {percent > 0 && (
                    <span className="pointer-events-none absolute inset-x-0 bottom-0 h-1 bg-zinc-700/90">
                      <span
                        className="block h-full bg-amber-400"
                        style={{ width: `${percent}%` }}
                      />
                    </span>
                  )}
                  <PosterResumeButton
                    title={catalogItem.name}
                    progress={latest}
                    onResume={() => onSelect(catalogItem, resume)}
                  />
                </div>
                <div className={posterCaptionClass}>
                  <button
                    className={posterCaptionButtonClass}
                    onClick={() => onSelect(catalogItem, resume)}
                  >
                    <p className={posterTitleSlotClass}>{catalogItem.name}</p>
                    {!metadataAvailable && (
                      <p className="mt-1 text-xs text-warning-400">
                        Using saved details · source unavailable
                      </p>
                    )}
                  </button>
                  <LibraryPosterMenu
                    profileId={profileId}
                    item={catalogItem}
                    progress={progress.data ?? []}
                    onSelect={() => onSelect(catalogItem, resume)}
                  />
                </div>
                <PosterRating item={catalogItem} />
                <div className="pointer-events-none absolute right-2 top-2">
                  <PosterWatchStatus item={catalogItem} addons={addons} />
                </div>
              </div>
            )
          }}
          />
        </div>
      )}
      <PaginationControls
        page={page}
        pageSize={PAGE_SIZE}
        total={orderedItems.length}
        onChange={setPage}
      />
    </main>
  )
}

function LibraryPosterMenu({
  profileId,
  item,
  progress,
  onSelect,
}: {
  profileId: string
  item: CatalogItem | MetaItem
  progress: WatchProgress[]
  onSelect: () => void
}) {
  const library = useLibraryToggle(profileId, item)
  const queue = useQueueControls(profileId)
  const addToCollection = useAddToCollectionAction(item)
  const queryClient = useQueryClient()
  const videos = "videos" in item ? item.videos ?? [] : []
  const seriesVideos = item.type === "series" ? seriesWatchVideos(videos) : []
  const mediaProgress = progress.filter(
    (entry) => entry.mediaType === item.type && entry.mediaId === item.id,
  )
  const complete = item.type === "series"
    ? seriesVideos.length > 0 && seriesVideos.every((video) =>
        mediaProgress.some((entry) => entry.videoId === video.id && entry.watched),
      )
    : mediaProgress.some((entry) => entry.videoId === item.id && entry.watched)
  const watched = useMutation({
    mutationFn: () => item.type === "series"
      ? setVideosWatched(profileId, mediaForWatchActions(item), seriesVideos, mediaProgress, !complete)
      : setEpisodeWatched(
          profileId,
          mediaForWatchActions(item),
          { id: item.id, title: item.name },
          mediaProgress.find((entry) => entry.videoId === item.id),
          !complete,
        ),
    onSettled: () => queryClient.invalidateQueries({ queryKey: ["progress", profileId] }),
  })
  return (
    <PosterActionMenu
      title={item.name}
      actions={[
        { label: "Play", icon: <Play size={16} />, onSelect },
        { label: "Details", icon: <Info size={16} />, onSelect },
        {
          label: item.type === "series"
            ? seriesVideos.length === 0
              ? "Series episodes unavailable"
              : complete ? "Mark series unwatched" : "Mark series watched"
            : complete ? "Mark unwatched" : "Mark watched",
          icon: <Check size={16} />,
          onSelect: () => watched.mutate(),
          disabled: watched.isPending || (item.type === "series" && seriesVideos.length === 0),
        },
        ...addToCollection,
        ...queueMenuActions(queue, queueItemFor(item)),
        {
          label: "Remove from library",
          icon: <Trash2 size={16} />,
          onSelect: () => library.toggle(),
          destructive: true,
          disabled: library.loading,
        },
      ]}
    />
  )
}


async function resolveLibraryItem(
  item: LibraryItem,
  addons: InstalledAddon[],
): Promise<DisplayItem> {
  const candidates = addonsForResource(addons, "meta", item.type, item.id)
  const attempts = await Promise.allSettled(
    candidates.map((addon) => loadMeta(addon.manifestUrl, item.type, item.id)),
  )
  const match = attempts.find(
    (result): result is PromiseFulfilledResult<Awaited<ReturnType<typeof loadMeta>>> =>
      result.status === "fulfilled",
  )
  return {
    item,
    catalogItem: match?.value ?? item,
    metadataAvailable: Boolean(match),
  }
}

async function resolveLibraryItems(
  items: LibraryItem[],
  addons: InstalledAddon[],
  cached: ReadonlyMap<string, DisplayItem> = new Map(),
): Promise<DisplayItem[]> {
  const resolved: DisplayItem[] = []
  let nextIndex = 0
  const workers = Array.from({ length: Math.min(6, items.length) }, async () => {
    while (nextIndex < items.length) {
      const index = nextIndex++
      const item = items[index]!
      resolved[index] = cached.get(`${item.type}:${item.id}`) ??
        await resolveLibraryItem(item, addons)
    }
  })
  await Promise.all(workers)
  return resolved
}
