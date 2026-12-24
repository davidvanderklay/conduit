import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import Fastify from "fastify"
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import type { Auth } from "./auth.js"
import { createDatabase } from "./db/index.js"
import { tmdbCache } from "./db/schema.js"
import type { RouteContext } from "./route-modules/context.js"
import { registerMetadataRoutes } from "./route-modules/metadata-routes.js"
import { Tmdb, type MediaKey } from "./tmdb.js"

vi.mock("./route-modules/helpers.js", () => ({ requireUser: async () => ({ id: "owner" }) }))

const movie = (id: string): MediaKey => ({ type: "movie", id })
const log = { warn: vi.fn() }

/** Stands in for api.themoviedb.org: every movie is rated PG-13 unless `answer` says otherwise. */
class FakeTmdb {
  requests: Array<{ path: string; at: number }> = []
  answer: (path: string) => Response | undefined = () => undefined

  fetch = (async (input: string, init?: RequestInit) => {
    const path = input.replace("https://api.themoviedb.org/3", "")
    this.requests.push({ path, at: Date.now() })
    expect(new Headers(init?.headers).get("authorization")).toBe("Bearer secret-token")
    expect(path).not.toContain("secret-token")
    return this.answer(path) ?? Response.json(defaultAnswer(path))
  }) as typeof fetch

  paths() {
    return this.requests.map(({ path }) => path)
  }
}

function defaultAnswer(path: string) {
  if (path.startsWith("/find/")) return { movie_results: [{ id: 7 }], tv_results: [{ id: 8 }] }
  return releases({ US: [[3, "PG-13"]] })
}

function releases(countries: Record<string, Array<[type: number, certification: string]>>) {
  return {
    results: Object.entries(countries).map(([iso_3166_1, dates]) => ({
      iso_3166_1,
      release_dates: dates.map(([type, certification]) => ({ type, certification })),
    })),
  }
}

describe("TMDB", () => {
  let container: StartedPostgreSqlContainer
  let database: ReturnType<typeof createDatabase>
  let fake: FakeTmdb
  let tmdb: Tmdb

  beforeAll(async () => {
    container = await new PostgreSqlContainer("postgres:16-alpine").start()
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
  }, 120_000)

  beforeEach(async () => {
    log.warn.mockReset()
    await database.db.delete(tmdbCache)
    fake = new FakeTmdb()
    tmdb = new Tmdb(database.db, "secret-token", log, fake.fetch)
  })

  afterAll(async () => {
    await database?.pool.end()
    await container?.stop()
  })

  const expire = (daysAgo: number) =>
    database.db.update(tmdbCache).set({ expiresAt: new Date(Date.now() - daysAgo * 86_400_000) })

  it("prefers the US rating of the cinema release, then another country", async () => {
    const ratings: Record<string, object> = {
      "/movie/1/release_dates": releases({
        DE: [[3, "12"]],
        US: [
          [5, "NR"],
          [3, "R"],
        ],
      }),
      "/movie/2/release_dates": releases({ US: [[3, ""]], GB: [[3, "15"]] }),
      "/movie/3/release_dates": releases({ US: [[3, ""]] }),
      "/tv/8/content_ratings": { results: [{ iso_3166_1: "US", rating: "TV-MA" }] },
    }
    fake.answer = (path) => (ratings[path] ? Response.json(ratings[path]) : undefined)
    const items: MediaKey[] = [
      movie("tmdb:1"),
      movie("tmdb:2"),
      movie("tmdb:3"),
      { type: "series", id: "tt0903747" },
      movie("kitsu:1"),
    ]
    expect(await tmdb.certifications(items)).toEqual([
      { type: "movie", id: "tmdb:1", country: "US", rating: "R" },
      { type: "movie", id: "tmdb:2", country: "GB", rating: "15" },
      { type: "movie", id: "tmdb:3", country: null, rating: null },
      { type: "series", id: "tt0903747", country: "US", rating: "TV-MA" },
    ])
  })

  it("shares one request between equal lookups and keeps the answer for everyone", async () => {
    const both = [tmdb.certifications([movie("tt1")]), tmdb.certifications([movie("tt1")])]
    const [first, second] = await Promise.all(both)
    expect(first).toEqual(second)
    expect(fake.paths()).toEqual(["/find/tt1?external_source=imdb_id", "/movie/7/release_dates"])

    const restarted = new Tmdb(database.db, "secret-token", log, fake.fetch)
    expect(await restarted.certifications([movie("tt1")])).toEqual(first)
    expect(fake.requests).toHaveLength(2)
  })

  it("spaces out requests, also after the server was busy", async () => {
    fake.answer = () => {
      const busyUntil = Date.now() + (fake.requests.length === 5 ? 300 : 0)
      while (Date.now() < busyUntil);
      return undefined
    }
    await tmdb.certifications(Array.from({ length: 15 }, (_, index) => movie(`tmdb:${index}`)))
    const starts = fake.requests.map(({ at }) => at)
    expect(starts).toHaveLength(15)
    expect(Math.min(...starts.slice(1).map((at, index) => at - starts[index]!))).toBeGreaterThan(35)
  })

  it("waits after a 429, also with requests that were already in line", async () => {
    let limited = true
    fake.answer = () => {
      if (!limited) return undefined
      limited = false
      return new Response(null, { status: 429, headers: { "retry-after": "1" } })
    }
    const items = [movie("tmdb:1"), movie("tmdb:2"), movie("tmdb:3")]
    expect(await tmdb.certifications(items)).toHaveLength(3)
    const [refused, ...later] = fake.requests
    expect(later).toHaveLength(3)
    expect(later.every(({ at }) => at - refused!.at >= 990)).toBe(true)
  })

  it("gives up at once on a long pause, and uses an old answer when there is one", async () => {
    await tmdb.certifications([movie("tmdb:1")])
    await expire(1)
    fake.answer = () => new Response(null, { status: 429, headers: { "retry-after": "60" } })
    expect(await tmdb.certifications([movie("tmdb:1"), movie("tmdb:2")])).toEqual([
      { type: "movie", id: "tmdb:1", country: "US", rating: "PG-13" },
    ])
    expect(fake.requests).toHaveLength(2)
    expect(JSON.stringify(log.warn.mock.calls)).not.toContain("secret-token")
  })

  it("leaves out only the title that fails", async () => {
    fake.answer = (path) => (path.includes("/1/") ? new Response(null, { status: 500 }) : undefined)
    const found = await tmdb.certifications([movie("tmdb:1"), movie("tmdb:2")])
    expect(found.map(({ id }) => id)).toEqual(["tmdb:2"])
  })

  it("deletes old answers, and all of them without a token", async () => {
    await tmdb.certifications([movie("tmdb:1")])
    await expire(29)
    await tmdb.clean()
    expect(await database.db.select().from(tmdbCache)).toHaveLength(1)
    await expire(31)
    await tmdb.clean()
    expect(await database.db.select().from(tmdbCache)).toHaveLength(0)

    await tmdb.certifications([movie("tmdb:1")])
    await new Tmdb(database.db, undefined, log).clean()
    expect(await database.db.select().from(tmdbCache)).toHaveLength(0)
  })

  it("has a route only with a token", async () => {
    const ask = async (context: Partial<RouteContext>) => {
      const app = Fastify()
      registerMetadataRoutes(app, { auth: {} as Auth, ...context } as RouteContext)
      const payload = { items: [movie("tmdb:1")] }
      return app.inject({ method: "POST", url: "/v1/metadata/certifications", payload })
    }
    expect((await ask({ tmdb })).json()).toEqual({
      certifications: [{ type: "movie", id: "tmdb:1", country: "US", rating: "PG-13" }],
    })
    expect((await ask({})).statusCode).toBe(404)
  })
})
