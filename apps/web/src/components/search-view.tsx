import { useMemo } from "react"
import { useQuery } from "@tanstack/react-query"
import { AlertCircle, Film, LoaderCircle, Search } from "lucide-react"
import type { InstalledAddon } from "../lib/api"
import type { CatalogItem } from "../lib/core"
import {
  posterCaptionButtonClass,
  posterCaptionClass,
  posterCoverClass,
  posterGridClass,
  posterTitleClass,
} from "../lib/poster-layout"
import { catalogTitle, useAllowedTitles } from "../lib/ratings"
import { searchAddons, searchableCatalogs, type SearchResult } from "../lib/search"
import { trailerOf } from "../lib/trailers"
import { BrowsePosterMenu } from "./browse-poster-menu"
import { PosterRating } from "./poster-rating"
import { PosterWatchStatus } from "./poster-watch-status"
import { RatingLimitNotice } from "./rating-limit"
import { PageHeader, pageClassName } from "./ui/page"
import { EmptyState } from "./ui/empty-state"
import { mediaTypeLabel } from "../lib/catalog-title"

const NO_RESULTS: SearchResult[] = []

export function SearchView({
  profileId,
  addons,
  query,
  onSelect,
}: {
  profileId: string
  addons: InstalledAddon[]
  query: string
  onSelect: (item: CatalogItem) => void
}) {
  const capableCount = searchableCatalogs(addons).length
  const search = useQuery({
    queryKey: ["search", addons.map((addon) => [addon.id, addon.enabled]), query],
    enabled: query.length > 0 && capableCount > 0,
    queryFn: () => searchAddons(addons, query),
  })
  const allowed = useAllowedTitles(search.data?.results ?? NO_RESULTS, catalogTitle)
  const sections = useMemo(() => groupByPrimarySource(allowed.items), [allowed.items])
  const hidesAll = allowed.items.length === 0 && Boolean(search.data?.results.length)

  return (
    <main className={pageClassName}>
      <PageHeader
        title={<>Results for “{query}”</>}
        description={
          search.data
            ? `${allowed.items.length} ${allowed.items.length === 1 ? "title" : "titles"} from your add-ons`
            : "Searching your add-ons…"
        }
        actions={
          search.data?.failedSources ? (
            <p className="flex items-center gap-1.5 text-xs text-warning-300">
              <AlertCircle size={14} />
              {search.data.failedSources} source
              {search.data.failedSources === 1 ? "" : "s"} unavailable
            </p>
          ) : null
        }
      />

      <div aria-live="polite">
        {capableCount === 0 && (
          <SearchMessage
            title="No searchable add-ons"
            message="Install or enable an add-on that exposes a catalog with search support."
          />
        )}
        {search.isFetching && !search.data && (
          <div className="flex items-center justify-center gap-3 py-20 text-zinc-400">
            <LoaderCircle className="animate-spin text-amber-400" />
            Searching your add-ons…
          </div>
        )}
        {search.isError && (
          <SearchMessage title="Search could not start" message={search.error.message} error />
        )}
        {hidesAll && <RatingLimitNotice {...allowed} />}
        {search.data && sections.length === 0 && !hidesAll && (
          <SearchMessage
            title={`No results for “${query}”`}
            message={
              search.data.failedSources
                ? `${search.data.failedSources} source${search.data.failedSources === 1 ? "" : "s"} could not be reached.`
                : "Try another title or spelling."
            }
          />
        )}
        {sections.map((section) => (
          <section className="mb-12" key={section.key}>
            <div className="mb-4 flex items-baseline gap-2">
              <h2 className="font-display text-xl font-semibold">{section.title}</h2>
              <span className="text-sm text-zinc-400">{section.addonName}</span>
            </div>
            <div className={posterGridClass}>
              {section.items.map((item) => {
                const key = `${item.type}:${item.id}`
                return (
                  <div className="group relative" key={key}>
                    <button
                      className="w-full rounded-xl text-left outline-none"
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
                  </div>
                )
              })}
            </div>
          </section>
        ))}
      </div>
    </main>
  )
}

function groupByPrimarySource(results: SearchResult[]) {
  const groups = new Map<
    string,
    { key: string; title: string; addonName: string; items: SearchResult[] }
  >()
  for (const result of results) {
    const source = result.sources[0]
    if (!source) continue
    const key = `${source.addonId}:${source.type}:${source.catalogId}`
    const group = groups.get(key) ?? {
      key,
      // Search catalogs are usually named after a browse list ("Popular"), which misleads here.
      title: mediaTypeLabel(source.type),
      addonName: source.addonName,
      items: [],
    }
    group.items.push(result)
    groups.set(key, group)
  }
  return [...groups.values()]
}

function SearchMessage({
  title,
  message,
  error = false,
}: {
  title: string
  message: string
  error?: boolean
}) {
  return (
    <EmptyState
      icon={error ? AlertCircle : Search}
      iconClassName={error ? "text-red-400" : undefined}
      title={title}
      description={message}
    />
  )
}
