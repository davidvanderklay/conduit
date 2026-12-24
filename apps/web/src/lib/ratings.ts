import { createContext, useContext, useMemo } from "react"
import { keepPreviousData, useQuery } from "@tanstack/react-query"
import { api } from "./api"
import { coreValue } from "./core"

interface Title {
  id: string
  type: string
}

interface Certification extends Title {
  /** Null when the title has no rating. A title the server could not check is left out. */
  rating: string | null
}

/** The oldest age the open profile may see titles for, or null without a limit. */
export const RatingLimitContext = createContext<number | null>(null)

const MAX_TITLES = 100
/** Ratings hardly change, so they are kept until the app is reloaded. */
const known = new Map<string, string | null>()

/**
 * Leaves out what the open profile may not see. It filters what is shown, not what is loaded, because
 * profiles can share loaded lists, and Discover counts titles to ask for the next page. A title stays
 * out until its rating is known.
 */
export function useAllowedTitles<T extends Title>(titles: T[]) {
  const limit = useContext(RatingLimitContext)
  const keys = useMemo(() => [...new Set(titles.map(titleKey))].sort(), [titles])
  const ratings = useQuery({
    queryKey: ["ratings", keys],
    enabled: limit !== null && keys.length > 0,
    placeholderData: keepPreviousData,
    queryFn: async () => {
      await loadRatings(titles)
      return new Map(keys.map((key) => [key, known.get(key) ?? null]))
    },
  })
  const allowed = useMemo(() => {
    if (limit === null) return titles
    const allowed = coreValue<boolean[]>({
      type: "allowedRatings",
      maxAge: limit,
      ratings: titles.map((title) => ratings.data?.get(titleKey(title)) ?? null),
    })
    return titles.filter((_, index) => allowed[index])
  }, [limit, titles, ratings.data])
  return {
    titles: allowed,
    checking: limit !== null && ratings.isFetching,
    error: limit === null ? null : ratings.error,
  }
}

async function loadRatings(titles: Title[]) {
  const missing = new Map<string, Title>()
  for (const title of titles) {
    const type = title.type === "tv" ? "series" : title.type
    const checkable = /^(tt\d+|tmdb:\d+)$/.test(title.id) && ["movie", "series"].includes(type)
    if (checkable && !known.has(titleKey(title))) missing.set(titleKey(title), { type, id: title.id })
  }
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

function titleKey({ type, id }: Title) {
  return `${type === "tv" ? "series" : type}:${id}`
}
