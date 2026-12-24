import { useEffect, useMemo, useRef } from "react"
import { useInfiniteQuery } from "@tanstack/react-query"
import { Compass, Film, LoaderCircle } from "lucide-react"
import type { InstalledAddon, MediaCollection } from "../lib/api"
import {
  COLLECTION_TYPE,
  collectionFor,
  loadCollection,
  withCollections,
  type CollectionCursor,
} from "../lib/collections"
import { loadCatalog, type CatalogItem } from "../lib/core"
import { genreFilterOptions } from "../lib/discover"
import { catalogTitle, useAllowedTitles } from "../lib/ratings"
import {
  posterCaptionButtonClass,
  posterCaptionClass,
  posterCoverClass,
  posterTitleClass,
} from "../lib/poster-layout"
import { trailerOf } from "../lib/trailers"
import { RatingLimitNotice } from "./rating-limit"
import { Button } from "./ui/button"
import { Card } from "./ui/card"
import { BrowsePosterMenu } from "./browse-poster-menu"
import { PosterRating } from "./poster-rating"
import { PosterWatchStatus } from "./poster-watch-status"
import { VirtualPosterGrid } from "./virtual-poster-grid"
import { PageHeader, pageClassName } from "./ui/page"
import { Select } from "./ui/select"
import { EmptyState } from "./ui/empty-state"
import { mediaTypeLabel } from "../lib/catalog-title"

export interface DiscoverSelection {
  addonId?: string
  type?: string
  catalogId?: string
  genre?: string
}

const MAX_EMPTY_PAGES = 3

export function DiscoverView({
  profileId,
  addons,
  collections,
  selection,
  onChange,
  onSelect,
}: {
  profileId: string
  addons: InstalledAddon[]
  collections?: MediaCollection[]
  selection: DiscoverSelection
  onChange: (selection: DiscoverSelection) => void
  onSelect: (item: CatalogItem) => void
}) {
  const catalogs = useMemo(
    () =>
      withCollections(addons, collections)
        .filter((addon) => addon.enabled)
        .flatMap((addon) =>
          addon.manifest.catalogs
            .filter((catalog) =>
              (catalog.extra ?? []).every((extra) => !extra.isRequired || extra.name === "genre"),
            )
            .map((catalog) => ({ addon, catalog })),
        ),
    [addons, collections],
  )
  const types = [...new Set(catalogs.map(({ catalog }) => catalog.type))]
  const type = types.includes(selection.type ?? "") ? selection.type! : (types[0] ?? "")
  const typeCatalogs = catalogs.filter(({ catalog }) => catalog.type === type)
  const explicitlySelected = typeCatalogs.find(
    ({ addon, catalog }) => addon.id === selection.addonId && catalog.id === selection.catalogId,
  )
  const genreSelected = selection.genre
    ? typeCatalogs.find(({ catalog }) => {
        const extra = catalog.extra?.find((candidate) => candidate.name === "genre")
        const options = extra?.options ?? []
        return Boolean(extra) && (options.length === 0 || options.includes(selection.genre!))
      })
    : undefined
  const selected = explicitlySelected ?? genreSelected ?? typeCatalogs[0]
  const genreExtra = selected?.catalog.extra?.find((extra) => extra.name === "genre")
  const genres = genreExtra?.options ?? []
  const genre = genres.includes(selection.genre ?? "")
    ? selection.genre
    : genreExtra?.isRequired
      ? genres[0]
      : undefined

  useEffect(() => {
    if (!selected) return
    if (
      selection.type !== type ||
      selection.addonId !== selected.addon.id ||
      selection.catalogId !== selected.catalog.id ||
      selection.genre !== genre
    ) {
      onChange({
        type,
        addonId: selected.addon.id,
        catalogId: selected.catalog.id,
        genre,
      })
    }
  }, [genre, onChange, selected, selection, type])

  const collection =
    selected && collectionFor(selected.addon.id, selected.catalog.id, collections)
  const results = useInfiniteQuery({
    queryKey: [
      "discover",
      selected?.addon.id,
      selected?.catalog.type,
      selected?.catalog.id,
      genre,
      // A collection can have titles of every add-on, and profiles can share its id.
      collection && [
        collection.sources,
        addons.filter((addon) => addon.enabled).map((addon) => addon.manifestUrl),
      ],
    ],
    enabled: Boolean(selected),
    initialPageParam: undefined as number | CollectionCursor | undefined,
    queryFn: async ({
      pageParam,
    }): Promise<{ items: CatalogItem[]; next?: number | CollectionCursor }> => {
      if (collection) {
        return loadCollection(collection, addons, pageParam as CollectionCursor | undefined)
      }
      const skip = (pageParam as number | undefined) ?? 0
      const items = await loadCatalog(
        selected!.addon.manifestUrl,
        selected!.catalog.type,
        selected!.catalog.id,
        [
          ...(genre ? [{ name: "genre", value: genre }] : []),
          ...(skip > 0 ? [{ name: "skip", value: String(skip) }] : []),
        ],
      )
      return { items, next: skip + items.length }
    },
    getNextPageParam: ({ items: lastPage, next }, pages) => {
      // A collection knows which of its sources go on, even after a page of titles it already had.
      if (collection) return next
      if (lastPage.length === 0) return undefined
      const previousIds = new Set(
        pages
          .slice(0, -1)
          .flatMap((page) => page.items)
          .map((item) => `${item.type}:${item.id}`),
      )
      if (
        previousIds.size > 0 &&
        lastPage.every((item) => previousIds.has(`${item.type}:${item.id}`))
      ) {
        return undefined
      }
      return next
    },
  })
  const items = useMemo(
    () => deduplicate(results.data?.pages.flatMap((page) => page.items) ?? []),
    [results.data?.pages],
  )
  const allowed = useAllowedTitles(items, catalogTitle)
  // Stops looking on its own when several pages in a row had nothing for this profile.
  const lastAllowed = allowed.items.at(-1)
  const emptyPages = lastAllowed
    ? [...(results.data?.pages ?? [])]
        .reverse()
        .findIndex((page) => page.items.includes(lastAllowed))
    : (results.data?.pages.length ?? 0)
  const paused = allowed.checking || (allowed.limited && emptyPages >= MAX_EMPTY_PAGES)
  const loadMoreRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const target = loadMoreRef.current
    if (!target || !results.hasNextPage) return
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry?.isIntersecting && !results.isFetchingNextPage && !paused) {
          void results.fetchNextPage()
        }
      },
      { rootMargin: "600px 0px" },
    )
    observer.observe(target)
    return () => observer.disconnect()
  }, [results.fetchNextPage, results.hasNextPage, results.isFetchingNextPage, paused])

  return (
    <main className={pageClassName}>
      <PageHeader title="Discover" description="Browse catalogs from your add-ons." />

      <div className="flex flex-wrap gap-3">
        <Select
          label="Media type"
          value={type}
          disabled={types.length === 0}
          onChange={(nextType) => onChange({ type: nextType })}
          options={types.map((value) => [value, mediaTypeLabel(value)])}
        />
        <Select
          label="Content"
          value={selected ? `${selected.addon.id}:${selected.catalog.id}` : ""}
          disabled={typeCatalogs.length === 0}
          onChange={(value) => {
            const [addonId, ...catalogParts] = value.split(":")
            onChange({ type, addonId, catalogId: catalogParts.join(":") })
          }}
          options={typeCatalogs.map(({ addon, catalog }) => [
            `${addon.id}:${catalog.id}`,
            catalog.type === COLLECTION_TYPE && catalog.name
              ? catalog.name
              : `${catalog.name ?? formatLabel(catalog.id)} · ${addon.manifest.name}`,
          ])}
        />
        <Select
          label="Genre"
          value={genre ?? ""}
          disabled={!genreExtra}
          onChange={(nextGenre) =>
            onChange({
              type,
              addonId: selected?.addon.id,
              catalogId: selected?.catalog.id,
              genre: nextGenre || undefined,
            })
          }
          options={genreFilterOptions(genreExtra)}
        />
      </div>

      <section className="mt-9">
        {results.isLoading && (
          <div className="flex items-center justify-center gap-3 py-24 text-zinc-400">
            <LoaderCircle className="animate-spin text-amber-400" /> Loading catalog…
          </div>
        )}
        {results.isError && (
          <Card className="border-red-900/70 bg-red-950/30 p-5 text-sm text-red-200">
            {results.error.message}
          </Card>
        )}
        {!selected && (
          <EmptyState icon={Compass} title="No catalogs yet" description="Install an add-on with catalogs to start discovering." />
        )}
        {results.data && items.length === 0 && !results.isFetching && (
          <EmptyState icon={Film} title="No titles" description="This catalog returned no titles." />
        )}
        {items.length > 0 && (
          <>
            {allowed.items.length === 0 && <RatingLimitNotice {...allowed} />}
            <VirtualPosterGrid
              items={allowed.items}
              itemKey={(item) => `${item.type}:${item.id}`}
              renderItem={(item) => (
                <>
                  <button
                    className="w-full text-left"
                    aria-label={`View ${item.name}`}
                    onClick={() => onSelect(item)}
                  >
                    <div className={posterCoverClass} data-trailer={trailerOf(item)}>
                      {item.poster ? (
                        <img
                          className="h-full w-full object-cover"
                          src={item.poster}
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
                    </div>
                  </button>
                  <div className={posterCaptionClass}>
                    <button className={posterCaptionButtonClass} onClick={() => onSelect(item)}>
                      <p className={posterTitleClass}>{item.name}</p>
                    </button>
                    <BrowsePosterMenu
                      profileId={profileId}
                      item={item}
                      addons={addons}
                      onSelect={() => onSelect(item)}
                    />
                  </div>
                  <PosterRating item={item} />
                  <div className="pointer-events-none absolute right-2 top-2">
                    <PosterWatchStatus item={item} addons={addons} />
                  </div>
                </>
              )}
            />
            <div ref={loadMoreRef} className="flex min-h-28 items-center justify-center">
              {(results.isFetchingNextPage || (results.hasNextPage && allowed.checking)) && (
                <span className="flex items-center gap-2 text-sm text-zinc-400">
                  <LoaderCircle className="animate-spin text-amber-400" size={18} />
                  {results.isFetchingNextPage ? "Loading more…" : "Checking age ratings…"}
                </span>
              )}
              {results.hasNextPage && !results.isFetchingNextPage && paused && !allowed.checking && (
                <Button variant="secondary" onClick={() => void results.fetchNextPage()}>
                  Look further
                </Button>
              )}
              {!results.hasNextPage && (
                <span className="text-xs text-zinc-600">You’ve reached the end</span>
              )}
            </div>
          </>
        )}
      </section>
    </main>
  )
}


function formatLabel(value: string) {
  return value.replaceAll("-", " ").replace(/\b\w/g, (character) => character.toUpperCase())
}

function deduplicate(items: CatalogItem[]): CatalogItem[] {
  const seen = new Set<string>()
  return items.filter((item) => {
    const key = `${item.type}:${item.id}`
    if (seen.has(key)) return false
    seen.add(key)
    return true
  })
}
