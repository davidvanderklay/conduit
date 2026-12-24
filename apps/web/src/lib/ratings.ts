import { createContext, useContext, useMemo } from "react"
import { keepPreviousData, useQuery } from "@tanstack/react-query"
import { api, type Profile } from "./api"
import { coreValue } from "./core"

interface Title {
  id: string
  type: string
}

interface Certification extends Title {
  /** Null when the title has no rating. A title the server could not check is left out. */
  rating: string | null
}

/** What a kids profile is limited to when nothing else is chosen. The server uses it too. */
export const KIDS_RATING_LIMIT = 10

/** The oldest age the open profile may see titles for, or null without a limit. */
export const RatingLimitContext = createContext<number | null>(null)

/** Whether this server can limit profiles. An older one, or one without TMDB, shows everything. */
export function canLimitRatings(profile: Profile | undefined, tmdbEnabled: boolean | undefined) {
  return Boolean(tmdbEnabled) && profile?.ratingLimit !== undefined
}

/** What to send for a chosen limit. A kids profile without its own limit follows the default. */
export function ratingLimitFields(
  { isKids, limit }: { isKids: boolean; limit: number | null },
  saved?: Profile | null,
): { ratingLimit?: number | null } {
  if (saved && isKids === saved.isKids && limit === saved.ratingLimit) return {}
  return { ratingLimit: isKids && limit === KIDS_RATING_LIMIT ? null : limit }
}

const MAX_TITLES = 100
/** The server looks up only so many new titles at once, so the rest are asked for again. */
const RETRIES = 5
const RETRY_DELAY = 3_000
/** Ratings hardly change, so they are kept until the app is reloaded. */
const known = new Map<string, string | null>()

/**
 * Leaves out what the open profile may not see. It filters what is shown, not what is loaded, because
 * profiles can share loaded lists, and Discover counts titles to ask for the next page. A title stays
 * out until its rating is known.
 */
export function useAllowedTitles<T>(items: T[], titleOf: (item: T) => Title) {
  const limit = useContext(RatingLimitContext)
  const titles = useMemo(() => items.map(titleOf), [items, titleOf])
  const keys = useMemo(() => [...new Set(titles.map(titleKey))].sort(), [titles])
  const ratings = useQuery({
    queryKey: ["ratings", keys],
    enabled: limit !== null && keys.length > 0,
    placeholderData: keepPreviousData,
    refetchInterval: ({ state }) =>
      state.data && !state.data.complete && state.dataUpdateCount <= RETRIES ? RETRY_DELAY : false,
    queryFn: async () => {
      await loadRatings(titles)
      return {
        ratings: new Map(keys.map((key) => [key, known.get(key) ?? null])),
        complete: titles.every((title) => !needsCheck(title)),
      }
    },
  })
  const data = ratings.data?.ratings
  const allowed = useMemo(() => {
    if (limit === null) return items
    const allowed = coreValue<boolean[]>({
      type: "allowedRatings",
      maxAge: limit,
      ratings: titles.map((title) => data?.get(titleKey(title)) ?? null),
    })
    return items.filter((_, index) => allowed[index])
  }, [limit, items, titles, data])
  return {
    items: allowed,
    limited: limit !== null,
    checking: limit !== null && (ratings.isFetching || ratings.isPlaceholderData),
    error: limit === null ? null : ratings.error,
  }
}

export function catalogTitle(item: Title) {
  return item
}

async function loadRatings(titles: Title[]) {
  const missing = new Map(
    titles.filter(needsCheck).map(({ type, id }) => [
      titleKey({ type, id }),
      { type: ratedType(type), id },
    ]),
  )
  const items = [...missing.values()]
  const batches = Array.from({ length: Math.ceil(items.length / MAX_TITLES) }, (_, index) =>
    items.slice(index * MAX_TITLES, (index + 1) * MAX_TITLES),
  )
  const answers = await Promise.all(
    batches.map((batch) =>
      api<{ certifications: Certification[] }>("/v1/metadata/certifications", {
        method: "POST",
        body: JSON.stringify({ items: batch }),
      }),
    ),
  )
  for (const { certifications } of answers) {
    for (const title of certifications) known.set(titleKey(title), title.rating)
  }
}

/** Only titles with an IMDb or TMDB id can be looked up. The others have no known rating. */
function needsCheck(title: Title) {
  return (
    /^(tt|tmdb:)\d{1,12}$/.test(title.id) &&
    ["movie", "series"].includes(ratedType(title.type)) &&
    !known.has(titleKey(title))
  )
}

function ratedType(type: string) {
  return type === "tv" ? "series" : type
}

function titleKey({ type, id }: Title) {
  return `${ratedType(type)}:${id}`
}
