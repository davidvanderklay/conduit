import { gunzipSync } from "node:zlib"
import { inArray, lt, sql } from "drizzle-orm"
import type { FastifyBaseLogger } from "fastify"
import type { Database } from "./db/index.js"
import { tmdbCache } from "./db/schema.js"

const API = "https://api.themoviedb.org/3"
export const DAY = 24 * 60 * 60_000
/** TMDB allows about 40 requests a second. This stays at 25, also when several people browse at once. */
const REQUEST_SPACING = 40
/** A lookup that cannot start within this fails, so nobody waits for a long line. */
const MAX_WAIT = 10_000
const REQUEST_TIMEOUT = 10_000
/** How long an answer that ran out is still used when TMDB does not respond. */
const STALE = 30 * DAY

export interface MediaKey {
  type: "movie" | "series"
  /** An IMDb id, or `tmdb:` and a TMDB id. */
  id: string
}

export interface Certification extends MediaKey {
  /** Where the rating is from, as in "US". */
  country: string | null
  /** As TMDB has it, such as "PG-13" or "TV-MA", or null when it has none. */
  rating: string | null
}

type Rating = Pick<Certification, "country" | "rating">

export interface Lookup<T extends object> {
  key: string
  load: () => Promise<T>
  /** How long the answer is good for, in milliseconds. */
  keep: (value: T) => number
}

/**
 * Asks TMDB with the server's own token. Answers are kept in the database for
 * everyone, equal lookups share one request, and requests wait their turn.
 */
export class Tmdb {
  private readonly pending = new Map<string, Promise<object>>()
  /** Ends when the last request in line has started. */
  private line: Promise<void> = Promise.resolve()
  private nextStart = 0
  private pausedUntil = 0
  private timer?: ReturnType<typeof setInterval>

  constructor(
    private readonly db: Database,
    private readonly token: string | undefined,
    private readonly log: Pick<FastifyBaseLogger, "warn">,
    private readonly fetchImpl: typeof fetch = fetch,
  ) {}

  /** The age rating of each title, from the US where there is one. Leaves out titles that could not be checked. */
  async certifications(items: MediaKey[]): Promise<Certification[]> {
    const known = items.filter(({ id }) => /^(tt|tmdb:)\d{1,12}$/.test(id))
    const ratings = await this.lookUp(
      known.map((item) => ({
        key: `certification:${item.type}:${item.id}`,
        load: () => this.rating(item),
        keep: ({ rating }: Rating) => (rating ? 30 : 3) * DAY,
      })),
    )
    return known.flatMap(({ type, id }, index) => {
      const found = ratings[index]
      return found ? [{ type, id, country: found.country, rating: found.rating }] : []
    })
  }

  /** Keeps the saved answers within what the terms allow for as long as the server runs. */
  start() {
    const clean = () =>
      this.clean().catch(() => this.log.warn("Old TMDB answers could not be deleted"))
    void clean()
    this.timer = setInterval(clean, DAY)
    this.timer.unref()
  }

  stop() {
    clearInterval(this.timer)
  }

  /** Drops answers that are too old to use, or all of them once the token is gone. */
  async clean(): Promise<void> {
    await this.db
      .delete(tmdbCache)
      .where(this.token ? lt(tmdbCache.expiresAt, new Date(Date.now() - STALE)) : undefined)
  }

  private async rating({ type, id }: MediaKey): Promise<Rating> {
    const tmdbId = id.startsWith("tmdb:") ? id.slice(5) : await this.findId(type, id)
    if (!tmdbId) return { country: null, rating: null }
    if (type === "series") {
      const answer = await this.get<{ results?: SeriesRating[] }>(`/tv/${tmdbId}/content_ratings`)
      return firstRating(
        (answer?.results ?? []).map(({ iso_3166_1, rating }) => [iso_3166_1, rating]),
      )
    }
    const answer = await this.get<{ results?: MovieReleases[] }>(`/movie/${tmdbId}/release_dates`)
    return firstRating(
      (answer?.results ?? []).map(({ iso_3166_1, release_dates }) => {
        // The cut that was in cinemas, before an unrated one on disc.
        const releases = release_dates.filter(({ certification }) => certification.trim())
        const best =
          releases.find(({ type }) => type === THEATRICAL) ??
          releases.find(({ certification }) => certification !== "NR") ??
          releases[0]
        return [iso_3166_1, best?.certification ?? ""]
      }),
    )
  }

  private async findId(type: MediaKey["type"], imdbId: string): Promise<number | undefined> {
    const answer = await this.get<Record<"movie_results" | "tv_results", Array<{ id: number }>>>(
      `/find/${imdbId}?external_source=imdb_id`,
    )
    return answer?.[type === "movie" ? "movie_results" : "tv_results"]?.[0]?.id
  }

  /** The answer to each lookup, or undefined where TMDB could not say and there is no older one. */
  async lookUp<T extends object>(lookups: Lookup<T>[]): Promise<Array<T | undefined>> {
    if (lookups.length === 0) return []
    const rows = await this.db
      .select()
      .from(tmdbCache)
      .where(
        inArray(
          tmdbCache.key,
          lookups.map(({ key }) => key),
        ),
      )
    const saved = new Map(rows.map((row) => [row.key, row]))
    const failures: string[] = []
    const answers = await Promise.all(
      lookups.map(async (lookup) => {
        const row = saved.get(lookup.key)
        if (row && row.expiresAt.getTime() > Date.now()) return row.value as T
        try {
          return await this.shared(lookup)
        } catch (error) {
          failures.push(error instanceof Error ? error.message : "unknown")
          return row?.value as T | undefined
        }
      }),
    )
    if (failures.length > 0) {
      this.log.warn({ failed: failures.length, reason: failures[0] }, "TMDB lookup failed")
    }
    return answers
  }

  /** One lookup, which fails when there is no answer. */
  async one<T extends object>(lookup: Lookup<T>): Promise<T> {
    const [answer] = await this.lookUp([lookup])
    if (!answer) throw new Error("TMDB did not answer")
    return answer
  }

  /** Loads and saves an answer once, however many ask for it at the same time. */
  private shared<T extends object>({ key, load, keep }: Lookup<T>): Promise<T> {
    const running = this.pending.get(key)
    if (running) return running as Promise<T>
    const request = (async () => {
      const value = await load()
      const expiresAt = new Date(Date.now() + keep(value))
      await this.db
        .insert(tmdbCache)
        .values({ key, value, expiresAt })
        .onConflictDoUpdate({
          target: tmdbCache.key,
          set: { value: sql`excluded.value`, expiresAt },
        })
      return value
    })().finally(() => this.pending.delete(key))
    this.pending.set(key, request)
    return request
  }

  /** One request to TMDB, or undefined for something it does not have. */
  async get<T>(path: string): Promise<T | undefined> {
    const deadline = Date.now() + MAX_WAIT
    for (;;) {
      await this.turn(deadline)
      const response = await this.fetchImpl(`${API}${path}`, {
        headers: { accept: "application/json", authorization: `Bearer ${this.token}` },
        signal: AbortSignal.timeout(REQUEST_TIMEOUT),
      })
      if (response.ok) return (await response.json()) as T
      await response.body?.cancel()
      if (response.status === 404) return undefined
      if (response.status === 401) {
        throw new Error(
          "TMDB_READ_ACCESS_TOKEN was refused. It must be the API Read Access Token, not the API Key.",
        )
      }
      if (response.status !== 429) throw new Error(`TMDB answered HTTP ${response.status}`)
      const seconds = Number(response.headers.get("retry-after")) || 5
      this.pausedUntil = Math.max(this.pausedUntil, Date.now() + seconds * 1000)
    }
  }

  /**
   * The names of all networks, from a file TMDB publishes every morning. It
   * needs no token and does not count as a request.
   */
  async networks(): Promise<Array<[id: number, name: string]>> {
    const [year, month, day] = new Date(Date.now() - DAY).toISOString().split(/[-T]/)
    const file = `tv_network_ids_${month}_${day}_${year}.json.gz`
    const response = await this.fetchImpl(`https://files.tmdb.org/p/exports/${file}`, {
      signal: AbortSignal.timeout(REQUEST_TIMEOUT),
    })
    if (!response.ok) throw new Error(`TMDB's list of networks answered HTTP ${response.status}`)
    const lines = gunzipSync(await response.arrayBuffer())
      .toString()
      .trim()
      .split("\n")
    return lines.map((line) => {
      const { id, name } = JSON.parse(line) as { id: number; name: string }
      return [id, name]
    })
  }

  /** Lets requests start one at a time, with the spacing between them and none after a 429. */
  private turn(deadline: number): Promise<void> {
    const turn = this.line.then(async () => {
      for (;;) {
        const now = Date.now()
        const start = Math.max(now, this.nextStart, this.pausedUntil)
        if (start > deadline) throw new Error("Too many TMDB requests are waiting")
        if (start === now) break
        await new Promise((resolve) => setTimeout(resolve, start - now))
      }
      this.nextStart = Date.now() + REQUEST_SPACING
    })
    this.line = turn.catch(() => {})
    return turn
  }
}

const THEATRICAL = 3

interface MovieReleases {
  iso_3166_1: string
  release_dates: Array<{ certification: string; type: number }>
}

interface SeriesRating {
  iso_3166_1: string
  rating: string
}

/** The US rating, or that of the first other country that has one. */
function firstRating(ratings: Array<[country: string, rating: string]>): Rating {
  const rated = ratings.filter(([, rating]) => rating.trim())
  const [country, rating] = rated.find(([code]) => code === "US") ?? rated[0] ?? [null, null]
  return { country, rating }
}
