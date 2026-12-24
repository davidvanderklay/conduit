import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import Fastify, { type FastifyInstance } from "fastify"
import { eq } from "drizzle-orm"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest"
import type { Auth } from "./auth.js"
import { createDatabase } from "./db/index.js"
import { households, profiles, watchProgress } from "./db/schema.js"
import type { RouteContext } from "./route-modules/context.js"
import { registerProgressRoutes } from "./route-modules/progress-routes.js"
import { registerProgressSyncRoutes } from "./route-modules/progress-sync-routes.js"

vi.mock("./route-modules/helpers.js", () => ({
  canAccessProfile: async () => true,
  requireUser: async () => ({ id: "owner", email: "owner@example.com" }),
  toProgressItem: (item: Record<string, unknown>) => ({
    videoId: item.videoId,
    mediaType: item.mediaType,
    mediaId: item.mediaId,
    name: item.name,
    poster: item.poster,
    videoTitle: item.videoTitle,
    season: item.season,
    episode: item.episode,
    positionMs: item.positionMs,
    durationMs: item.durationMs,
    watched: item.watched,
    dismissed: item.dismissed,
    continueWatching: item.continueWatching,
    playbackSource: item.playbackSource,
    updatedAt: (item.updatedAt as Date).toISOString(),
  }),
}))

const profileId = "00000000-0000-4000-8000-000000000001"
const householdId = "00000000-0000-4000-8000-000000000002"

describe("incremental progress protocol", () => {
  let container: StartedPostgreSqlContainer
  let database: ReturnType<typeof createDatabase>
  let app: FastifyInstance

  beforeAll(async () => {
    container = await new PostgreSqlContainer("postgres:16-alpine").start()
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
    await database.db.insert(households).values({ id: householdId, name: "Test" })
    await database.db.insert(profiles).values({ id: profileId, householdId, name: "Test" })
    app = Fastify()
    registerProgressSyncRoutes(app, { auth: {} as Auth, db: database.db } as RouteContext)
    registerProgressRoutes(app, { auth: {} as Auth, db: database.db } as RouteContext)
  }, 120_000)

  afterAll(async () => {
    await app?.close()
    await database?.pool.end()
    await container?.stop()
  })

  it("is idempotent, preserves snapshot boundaries, paginates deltas, and resolves aliases", async () => {
    const firstId = "10000000-0000-4000-8000-000000000001"
    const first = await operation(
      firstId,
      upsert("kitsu:13503", "kitsu:13503:1:1", 10_000, ["tt1234567"]),
    )
    const duplicate = await operation(
      firstId,
      upsert("kitsu:13503", "kitsu:13503:1:1", 10_000, ["tt1234567"]),
    )
    expect(duplicate.json()).toEqual(first.json())
    expect(first.json()).toMatchObject({ accepted: true, revision: 1 })

    await operation(
      "10000000-0000-4000-8000-000000000002",
      upsert("tt1234567", "tt1234567:1:1", 20_000),
    )

    const oldBoundary = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/snapshot?boundary=1&generation=1`,
    })
    expect(oldBoundary.statusCode).toBe(200)
    expect(oldBoundary.json().items).toHaveLength(0)

    const delta = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/changes?after=1&generation=1&limit=10`,
    })
    expect(delta.json()).toMatchObject({ nextCursor: 2, hasMore: false })
    expect(delta.json().events).toHaveLength(1)

    const currentSnapshot = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/snapshot`,
    })
    expect(currentSnapshot.json().items).toHaveLength(1)
    expect(currentSnapshot.json().items[0]).toMatchObject({ positionMs: 20_000, revision: 2 })

    await operation("10000000-0000-4000-8000-000000000003", upsert("tt7654321", "tt7654321", 5_000))
    const firstPage = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/changes?after=0&generation=1&limit=2`,
    })
    expect(firstPage.json()).toMatchObject({ nextCursor: 2, hasMore: true })
    const secondPage = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/changes?after=2&generation=1&limit=2`,
    })
    expect(secondPage.json()).toMatchObject({ nextCursor: 3, hasMore: false })
    expect(secondPage.json().events).toHaveLength(1)

    await operation("10000000-0000-4000-8000-000000000004", {
      type: "deleteEpisode",
      identity: { mediaType: "series", mediaId: "tt1234567", season: 1, episode: 1 },
    })
    const tombstone = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/changes?after=3&generation=1&limit=10`,
    })
    expect(tombstone.json().events[0]).toMatchObject({
      revision: 4,
      type: "deleteEpisode",
      payload: { kind: "deleteEpisode" },
    })

    const concurrent = await Promise.all([
      operation("10000000-0000-4000-8000-000000000005", {
        ...upsert("tt7654321", "tt7654321", 30_000),
        checkpointSessionId: "device-a",
      }),
      operation("10000000-0000-4000-8000-000000000006", {
        ...upsert("tt7654321", "tt7654321", 40_000),
        checkpointSessionId: "device-b",
      }),
    ])
    expect(concurrent.map((response) => response.json().revision).sort()).toEqual([5, 6])
    const concurrentEvents = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/changes?after=4&generation=1&limit=10`,
    })
    const lastEvent = concurrentEvents.json().events.at(-1)
    const finalSnapshot = await app.inject({
      method: "GET",
      url: `/v1/profiles/${profileId}/progress/snapshot`,
    })
    const movie = finalSnapshot
      .json()
      .items.find((item: { mediaId: string }) => item.mediaId === "tt7654321")
    expect(movie.positionMs).toBe(lastEvent.payload.item.positionMs)
  })

  it("pages retained completion candidates without losing older unfinished titles", async () => {
    const pagingProfileId = "00000000-0000-4000-8000-000000000003"
    await database.db.insert(profiles).values({ id: pagingProfileId, householdId, name: "Paging" })
    const completed = Array.from({ length: 51 }, (_, index) => ({
      profileId: pagingProfileId,
      videoId: `movie-${index}`,
      mediaType: "movie",
      mediaId: `movie-${index}`,
      name: "Completed movie",
      positionMs: 60_000,
      durationMs: 60_000,
      watched: true,
      continueWatching: true,
      updatedAt: new Date("2026-10-02T12:00:00Z"),
    }))
    await database.db.insert(watchProgress).values([
      ...completed,
      {
        ...completed[0]!,
        videoId: "old-resume",
        mediaId: "old-resume",
        watched: false,
        updatedAt: new Date("2020-01-01"),
      },
      { ...completed[0]!, videoId: "dismissed", mediaId: "dismissed", dismissed: true },
    ])
    const videoIds: string[] = []
    let offset: number | null = 0
    do {
      const response = await app.inject({
        method: "GET",
        url: `/v1/profiles/${pagingProfileId}/progress?view=continue&limit=10&offset=${offset}`,
      })
      expect(response.statusCode, response.body).toBe(200)
      const page: { items: Array<{ videoId: string }>; nextOffset: number | null } = response.json()
      videoIds.push(...page.items.map((item) => item.videoId))
      offset = page.nextOffset
    } while (offset !== null)
    expect(new Set(videoIds).size).toBe(52)
    expect(videoIds).toHaveLength(52)
    expect(videoIds.at(-1)).toBe("old-resume")
    expect(videoIds).not.toContain("dismissed")
    const invalid = await app.inject({
      method: "GET",
      url: `/v1/profiles/${pagingProfileId}/progress?view=continue&offset=-1`,
    })
    expect(invalid.statusCode).toBe(400)
  })

  it("removes titles that were saved through the older route", async () => {
    const save = async (videoId: string, episode: number) => {
      const response = await app.inject({
        method: "PUT",
        url: `/v1/profiles/${profileId}/progress/${encodeURIComponent(videoId)}`,
        payload: {
          mediaType: "series",
          mediaId: "phone-show",
          name: "Show",
          season: 1,
          episode,
          positionMs: 30_000,
          durationMs: 60_000,
          watched: false,
        },
      })
      expect(response.statusCode, response.body).toBeLessThan(300)
    }
    const videos = async (view: string) => {
      const response = await app.inject({
        method: "GET",
        url: `/v1/profiles/${profileId}/progress?view=${view}`,
      })
      const items: Array<{ mediaId: string; videoId: string }> = response.json().items
      return items.flatMap((item) => (item.mediaId === "phone-show" ? [item.videoId] : [])).sort()
    }
    const identity = {
      mediaType: "series",
      mediaId: "phone-show",
      videoId: "phone-show:1:1",
      season: 1,
      episode: 1,
    }
    await save("phone-show:1:1", 1)
    await save("phone-show:1:2", 2)
    expect(await videos("continue")).toHaveLength(1)
    await operation("20000000-0000-4000-8000-000000000001", { type: "dismissTitle", identity })
    expect(await videos("continue")).toEqual([])
    expect(await videos("status")).toEqual(["phone-show:1:1", "phone-show:1:2"])
    await operation("20000000-0000-4000-8000-000000000002", { type: "deleteEpisode", identity })
    expect(await videos("status")).toEqual(["phone-show:1:2"])
    await operation("20000000-0000-4000-8000-000000000003", { type: "deleteTitle", identity })
    expect(await videos("status")).toEqual([])
  })

  it("keeps newer progress when an offline device syncs late", async () => {
    const save = (id: number, session: string, positionMs: number, checkpointAgeMs?: number) =>
      operation(`30000000-0000-4000-8000-00000000000${id}`, {
        ...upsert("offline-movie", "offline-movie", positionMs),
        checkpointSessionId: session,
        checkpointSequence: id,
        ...(checkpointAgeMs === undefined ? {} : { checkpointAgeMs }),
      })
    const saved = async () => {
      const response = await app.inject({
        method: "GET",
        url: `/v1/profiles/${profileId}/progress/snapshot`,
      })
      return response
        .json()
        .items.find((item: { mediaId: string }) => item.mediaId === "offline-movie")
    }
    const hour = 3_600_000
    expect((await save(1, "phone", 10_000, 5 * hour)).json().accepted).toBe(true)
    // Shown at the time it was watched, not at the time it synced.
    expect(Date.now() - Date.parse((await saved()).updatedAt)).toBeGreaterThan(4 * hour)
    // Watched later than the row, although it also arrives late.
    expect((await save(2, "tablet", 20_000, 2 * hour)).json().accepted).toBe(true)
    expect((await save(3, "phone-2", 5_000, 3 * hour)).json()).toMatchObject({
      accepted: false,
      reason: "staleCheckpoint",
    })
    expect((await saved()).positionMs).toBe(20_000)
    // An older client saves without a session, which leaves the tablet's on the row.
    const watchedOnWeb = await app.inject({
      method: "PUT",
      url: `/v1/profiles/${profileId}/progress/offline-movie`,
      payload: {
        mediaType: "movie",
        mediaId: "offline-movie",
        name: "Fixture",
        positionMs: 40_000,
        durationMs: 100_000,
      },
    })
    expect(watchedOnWeb.statusCode).toBe(200)
    expect((await save(5, "tablet", 25_000, hour)).json()).toMatchObject({
      accepted: false,
      reason: "staleCheckpoint",
    })
    expect((await saved()).positionMs).toBe(40_000)
    // A row saved through the older route counts too, even without canonical keys.
    const put = await app.inject({
      method: "PUT",
      url: `/v1/profiles/${profileId}/progress/legacy-movie`,
      payload: {
        mediaType: "movie",
        mediaId: "legacy-movie",
        name: "Fixture",
        positionMs: 30_000,
        durationMs: 100_000,
      },
    })
    expect(put.statusCode).toBe(200)
    await database.db
      .update(watchProgress)
      .set({ canonicalTitleId: null, canonicalEpisodeKey: null })
      .where(eq(watchProgress.videoId, "legacy-movie"))
    const lateLegacy = await operation("30000000-0000-4000-8000-000000000009", {
      ...upsert("legacy-movie", "legacy-movie", 5_000),
      checkpointSessionId: "phone",
      checkpointSequence: 1,
      checkpointAgeMs: hour,
    })
    expect(lateLegacy.json()).toMatchObject({ accepted: false, reason: "staleCheckpoint" })
    // Older apps send no age and still save.
    expect((await save(6, "old-app", 15_000)).json().accepted).toBe(true)
  })

  async function operation(operationId: string, operation: Record<string, unknown>) {
    const response = await app.inject({
      method: "POST",
      url: `/v1/profiles/${profileId}/progress/operations`,
      payload: { operationId, operation },
    })
    expect(response.statusCode, response.body).toBe(200)
    return response
  }
})

function upsert(mediaId: string, videoId: string, positionMs: number, aliases: string[] = []) {
  return {
    type: "upsert",
    identity: {
      mediaType: videoId === mediaId ? "movie" : "series",
      mediaId,
      aliases,
      videoId,
      ...(videoId === mediaId ? {} : { season: 1, episode: 1 }),
    },
    name: "Title",
    positionMs,
    durationMs: 60_000,
    watched: false,
    checkpointSessionId: `session:${mediaId}`,
    checkpointSequence: 1,
  }
}
