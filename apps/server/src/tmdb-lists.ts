import { DAY, type Lookup, type MediaKey, type Tmdb } from "./tmdb.js"

/** The lists of titles on TMDB that a collection can have. */
export type ListKind = "franchise" | "person" | "network"

export interface FoundList {
  id: string
  name: string
  /** Tells lists with the same name apart, such as a network's country. */
  detail?: string
  image?: string
}

/** A title in the shape of an add-on's catalog. */
export interface ListTitle extends MediaKey {
  name: string
  poster?: string
  releaseInfo?: string
}

interface Entry {
  type: MediaKey["type"]
  tmdbId: number
  name: string
  poster?: string
  year?: string
}

interface Page {
  titles: ListTitle[]
  /** Nothing comes after this page. */
  last: boolean
  /** Whether TMDB answered for every title. */
  complete: boolean
}

const PAGE = 20
const MAX_PAGES = 50
const FOUND = 8
/** Most logos are black, which cannot be seen in the clients. */
const WHITE_LOGO = "h50_filter(duotone,ffffff,bababa)"

/** Finds franchises, people, or networks by name. */
export async function findLists(tmdb: Tmdb, kind: ListKind, query: string): Promise<FoundList[]> {
  const name = query.trim().toLowerCase()
  if (kind === "network") return findNetworks(tmdb, name)
  const path = kind === "franchise" ? "collection" : "person"
  const { found } = await tmdb.one({
    key: `find:${kind}:${name}`,
    load: async () => {
      const answer = await tmdb.get<{ results: FoundItem[] }>(
        `/search/${path}?query=${encodeURIComponent(name)}`,
      )
      return {
        found: (answer?.results ?? []).slice(0, FOUND).map((item): FoundList => ({
          id: String(item.id),
          name: item.name,
          detail: item.known_for?.flatMap(({ title, name }) => title ?? name ?? []).join(", "),
          image: image("w185", item.poster_path ?? item.profile_path),
        })),
      }
    },
    keep: () => DAY,
  })
  return found
}

/**
 * The next titles of a list, or none at its end. `skip` is how many came
 * before, as with an add-on's catalog. Titles without an IMDb id are left
 * out, because add-ons could not show or play them.
 */
export async function listTitles(
  tmdb: Tmdb,
  kind: ListKind,
  id: number,
  skip: number,
): Promise<ListTitle[]> {
  let before = 0
  for (let page = 1; page <= MAX_PAGES; page++) {
    const { titles, last } = await tmdb.one(titlePage(tmdb, kind, id, page))
    // A page can have changed since it was sent, so this may start in the middle of one.
    if (before + titles.length > skip) return titles.slice(Math.max(0, skip - before))
    if (last) break
    before += titles.length
  }
  return []
}

function titlePage(tmdb: Tmdb, kind: ListKind, id: number, page: number): Lookup<Page> {
  return {
    key: `titles:${kind}:${id}:${page}`,
    load: async () => {
      const { entries, last } =
        kind === "network"
          ? await networkEntries(tmdb, id, page)
          : await wholeList(tmdb, kind, id, page)
      const ids = await tmdb.lookUp(entries.map((entry) => imdbId(tmdb, entry)))
      if (entries.length > 0 && ids.every((found) => !found)) {
        throw new Error("TMDB did not say which titles these are")
      }
      const titles = entries.flatMap(({ type, name, poster, year }, index): ListTitle[] => {
        const imdb = ids[index]?.imdb
        return imdb ? [{ type, id: imdb, name, poster, releaseInfo: year }] : []
      })
      return { titles, last, complete: ids.every(Boolean) }
    },
    keep: ({ complete }) => (complete ? DAY : DAY / 24),
  }
}

function imdbId(tmdb: Tmdb, { type, tmdbId }: Entry): Lookup<{ imdb: string | null }> {
  const path = type === "movie" ? "movie" : "tv"
  return {
    key: `imdb:${type}:${tmdbId}`,
    load: async () => {
      const answer = await tmdb.get<{ imdb_id?: string | null }>(`/${path}/${tmdbId}/external_ids`)
      return { imdb: answer?.imdb_id || null }
    },
    keep: ({ imdb }) => (imdb ? 90 : 7) * DAY,
  }
}

/** Networks have more shows than anyone scrolls through, so TMDB sorts and pages them. */
async function networkEntries(tmdb: Tmdb, id: number, page: number) {
  const answer = await tmdb.get<{ results: Item[]; total_pages: number }>(
    `/discover/tv?with_networks=${id}&sort_by=popularity.desc&page=${page}`,
  )
  return {
    entries: (answer?.results ?? []).filter(suitable).map((item) => entry("series", item)),
    last: page >= (answer?.total_pages ?? 0),
  }
}

/** TMDB sends every title of a franchise or a person at once. */
async function wholeList(tmdb: Tmdb, kind: "franchise" | "person", id: number, page: number) {
  const { entries } = await tmdb.one({
    key: `list:${kind}:${id}`,
    load: async () => ({
      entries: await (kind === "franchise" ? franchise(tmdb, id) : person(tmdb, id)),
    }),
    keep: () => 7 * DAY,
  })
  return {
    entries: entries.slice((page - 1) * PAGE, page * PAGE),
    last: page * PAGE >= entries.length,
  }
}

/** In the order they came out, with those that have no date yet at the end. */
async function franchise(tmdb: Tmdb, id: number): Promise<Entry[]> {
  const answer = await tmdb.get<{ parts: Item[] }>(`/collection/${id}`)
  const date = (item: Item) => item.release_date || "9999"
  return (answer?.parts ?? [])
    .filter(suitable)
    .sort((a, b) => date(a).localeCompare(date(b)))
    .map((item) => entry("movie", item))
}

/** What someone acted in, or directed, wrote and so on when that is what they do. Best known first. */
async function person(tmdb: Tmdb, id: number): Promise<Entry[]> {
  const answer = await tmdb.get<{
    known_for_department: string
    combined_credits: { cast: Credit[]; crew: Credit[] }
  }>(`/person/${id}?append_to_response=combined_credits`)
  if (!answer) return []
  const { known_for_department: work, combined_credits: credits } = answer
  const own =
    work === "Acting"
      ? credits.cast.filter((credit) => !isGuest(credit))
      : credits.crew.filter(({ department }) => department === work)
  const entries = own
    .filter(suitable)
    .sort((a, b) => b.vote_count - a.vote_count)
    .map((credit) => entry(credit.media_type === "movie" ? "movie" : "series", credit))
  const seen = new Set<string>()
  return entries.filter(({ type, tmdbId }) => {
    const key = `${type}:${tmdbId}`
    return !seen.has(key) && seen.add(key)
  })
}

/** Appearances as themselves, and one or two episodes of a show. */
function isGuest({ character, media_type, episode_count }: Credit): boolean {
  if (/^(self|himself|herself|themselves)\b/i.test(character ?? "")) return true
  return media_type === "tv" && (episode_count ?? 0) < 3
}

/**
 * TMDB cannot search networks, but publishes the names of all of them every
 * day. Many share a name, and the ones added first are the best known.
 */
async function findNetworks(tmdb: Tmdb, name: string): Promise<FoundList[]> {
  const { networks } = await tmdb.one({
    key: "networks",
    load: async () => ({ networks: await tmdb.networks() }),
    keep: () => 30 * DAY,
  })
  const rank = (network: string) => {
    if (network === name) return 0
    if (network.startsWith(name)) return 1
    return network.includes(` ${name}`) ? 2 : 3
  }
  const matches = networks
    .map(([id, title]) => ({ id, name: title, key: title.toLowerCase() }))
    .filter(({ key }) => key.includes(name))
    .sort((a, b) => rank(a.key) - rank(b.key) || a.id - b.id)
    .slice(0, FOUND)
  const details = await tmdb.lookUp(
    matches.map(({ id }) => ({
      key: `network:${id}`,
      load: async () => {
        const answer = await tmdb.get<{ origin_country?: string; logo_path?: string | null }>(
          `/network/${id}`,
        )
        return {
          detail: answer?.origin_country || undefined,
          image: image(WHITE_LOGO, answer?.logo_path),
        }
      },
      keep: () => 30 * DAY,
    })),
  )
  return matches.map(({ id, name }, index) => ({ id: String(id), name, ...details[index] }))
}

interface Item {
  id: number
  title?: string
  name?: string
  poster_path?: string | null
  release_date?: string
  first_air_date?: string
  adult?: boolean
  softcore?: boolean
}

interface Credit extends Item {
  media_type: "movie" | "tv"
  vote_count: number
  character?: string
  episode_count?: number
  department?: string
}

interface FoundItem {
  id: number
  name: string
  poster_path?: string | null
  profile_path?: string | null
  known_for?: Array<{ title?: string; name?: string }>
}

const suitable = ({ adult, softcore }: Item) => !adult && !softcore

function entry(type: MediaKey["type"], item: Item): Entry {
  return {
    type,
    tmdbId: item.id,
    name: item.title ?? item.name ?? "",
    poster: image("w342", item.poster_path),
    year: (item.release_date ?? item.first_air_date)?.slice(0, 4) || undefined,
  }
}

function image(size: string, path?: string | null): string | undefined {
  return path ? `https://image.tmdb.org/t/p/${size}${path}` : undefined
}
