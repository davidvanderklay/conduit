import { randomBytes } from "node:crypto"
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { eq } from "drizzle-orm"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import Fastify, { type FastifyInstance } from "fastify"
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest"
import type { Auth } from "./auth.js"
import type { Config } from "./config.js"
import { encryptSecret, stableSecretHash } from "./crypto.js"
import { createDatabase } from "./db/index.js"
import {
  addonInstallations,
  households,
  libraryItems,
  profiles,
  watchProgress,
} from "./db/schema.js"
import type { RouteContext } from "./route-modules/context.js"
import { registerCollectionRoutes } from "./route-modules/collection-routes.js"
import { registerProfileRoutes } from "./route-modules/profile-routes.js"

vi.mock("./route-modules/helpers.js", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./route-modules/helpers.js")>()),
  canAccessProfile: async () => true,
  requireUser: async () => ({ id: "owner", email: "owner@example.com" }),
}))

const profileId = "00000000-0000-4000-8000-000000000011"
const householdId = "00000000-0000-4000-8000-000000000012"
const addonEncryptionKey = randomBytes(32)

describe("profile routes", () => {
  let container: StartedPostgreSqlContainer
  let database: ReturnType<typeof createDatabase>
  let app: FastifyInstance

  beforeAll(async () => {
    container = await new PostgreSqlContainer("postgres:16-alpine").start()
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
    await database.db.insert(households).values({ id: householdId, name: "Test" })
    await database.db.insert(profiles).values({ id: profileId, householdId, name: "Main" })
    app = Fastify()
    await app.register(import("@fastify/sensible"))
    const context = {
      auth: {} as Auth,
      config: { addonEncryptionKey } as Config,
      db: database.db,
    } as RouteContext
    registerProfileRoutes(app, context)
    registerCollectionRoutes(app, context)
  }, 120_000)

  afterAll(async () => {
    await app?.close()
    await database?.pool.end()
    await container?.stop()
  })

  it("additive import fills gaps without overwriting newer local data", async () => {
    const { db } = database
    await db
      .insert(libraryItems)
      .values({ profileId, mediaType: "movie", mediaId: "tt1", name: "Local name" })
    await db
      .insert(watchProgress)
      .values([
        progressRow("tt1", 50_000, "2025-06-01T00:00:00.000Z"),
        progressRow("tt2", 10_000, "2025-01-01T00:00:00.000Z"),
      ])
    const torrentio = "https://torrentio.example/mine/manifest.json"
    await db.insert(addonInstallations).values({
      profileId,
      manifestId: "torrentio",
      manifestUrlEncrypted: encryptSecret(torrentio, addonEncryptionKey),
      manifestUrlHash: stableSecretHash(torrentio, addonEncryptionKey),
      manifest: { id: "torrentio", name: "Torrentio" },
      position: 3,
    })

    const response = await app.inject({
      method: "POST",
      url: `/v1/profiles/${profileId}/import`,
      payload: {
        mode: "additive",
        data: {
          format: "conduit-profile",
          version: 1,
          exportedAt: "2026-01-01T00:00:00.000Z",
          profile: { name: "Stremio", isKids: true },
          library: [libraryEntry("tt1", "Imported name"), libraryEntry("tt3", "New title")],
          progress: [
            progressEntry("tt1", 1_000, "2025-01-01T00:00:00.000Z"),
            progressEntry("tt2", 90_000, "2025-03-01T00:00:00.000Z"),
            progressEntry("tt3", 5_000, "2025-03-01T00:00:00.000Z"),
          ],
          addons: [
            addonEntry("torrentio", "https://torrentio.example/theirs/manifest.json", 0),
            addonEntry("org.subs", "https://subs.example/manifest.json", 1),
          ],
        },
      },
    })

    expect(response.statusCode).toBe(200)
    expect(response.json().added).toEqual({ library: 1, progress: 2, addons: 1 })

    const [profile] = await db.select().from(profiles).where(eq(profiles.id, profileId))
    expect(profile).toMatchObject({ name: "Main", isKids: false })
    const library = await db
      .select()
      .from(libraryItems)
      .where(eq(libraryItems.profileId, profileId))
    expect(library.map((item) => [item.mediaId, item.name]).sort()).toEqual([
      ["tt1", "Local name"],
      ["tt3", "New title"],
    ])
    const positions = Object.fromEntries(
      (await db.select().from(watchProgress).where(eq(watchProgress.profileId, profileId))).map(
        (item) => [item.videoId, item.positionMs],
      ),
    )
    expect(positions).toEqual({ tt1: 50_000, tt2: 90_000, tt3: 5_000 })
    const addons = await db
      .select()
      .from(addonInstallations)
      .where(eq(addonInstallations.profileId, profileId))
    expect(addons.map((addon) => [addon.manifestId, addon.position]).sort()).toEqual([
      ["org.subs", 5],
      ["torrentio", 3],
    ])
  })

  it("saves only known home row fields", async () => {
    const homeRows = [
      { key: "cinemeta:series:top", enabled: false, title: "Shows" },
      { key: "cinemeta:movie:top", enabled: true },
    ]
    const response = await app.inject({
      method: "PATCH",
      url: `/v1/profiles/${profileId}`,
      payload: { homeRows: homeRows.map((row) => ({ ...row, poster: "https://example.com" })) },
    })
    expect(response.statusCode).toBe(200)
    expect(response.json().profile.homeRows).toEqual(homeRows)
    const [profile] = await database.db.select().from(profiles).where(eq(profiles.id, profileId))
    expect(profile?.homeRows).toEqual(homeRows)
  })

  it("saves collections one at a time and moves them with an export", async () => {
    const call = async (method: "PUT" | "DELETE" | "GET" | "POST", path: string, payload?: object) =>
      app.inject({ method, url: `/v1/profiles/${profileId}${path}`, payload })
    const heist = {
      name: "Heists",
      sources: [
        { kind: "catalog", addon: "cinemeta", type: "movie", id: "top", genre: "Crime" },
        { kind: "title", type: "movie", id: "tt0113277", name: "Heat" },
        { kind: "tmdb", type: "person", id: "1158", name: "Al Pacino" },
        { kind: "from-a-newer-version", id: 10 },
      ],
    }
    await Promise.all([
      call("PUT", "/collections/a", { ...heist, extra: true }),
      call("PUT", "/collections/b", { name: "Empty", sources: [] }),
    ])
    const renamed = await call("PUT", "/collections/a", { ...heist, name: "Capers" })
    const saved = renamed.json().profile.collections as Array<{ id: string }>
    expect(saved).toHaveLength(2)
    expect(saved.find(({ id }) => id === "a")).toEqual({ ...heist, id: "a", name: "Capers" })

    const bad = { name: "Bad", sources: [{ kind: "catalog", type: "movie", id: "1" }] }
    expect((await call("PUT", "/collections/c", bad)).statusCode).toBe(400)
    expect((await call("PUT", "/collections/a%2Fb", heist)).statusCode).toBe(400)

    const archive = (await call("GET", "/export")).json()
    const deleted = await call("DELETE", "/collections/a")
    expect(deleted.json().profile.collections.map(({ id }: { id: string }) => id)).toEqual(["b"])

    await call("PUT", "/collections/b", { name: "Mine now", sources: [] })
    await call("POST", "/import", { mode: "additive", data: archive })
    const { collections: _, ...older } = archive
    await call("POST", "/import", { mode: "replace", data: older })
    const [profile] = await database.db.select().from(profiles).where(eq(profiles.id, profileId))
    expect(profile?.collections.map(({ name }) => name)).toEqual(["Mine now", "Capers"])
    expect(profile?.collections[1]?.sources).toEqual(heist.sources)

    const full = Array.from({ length: 50 }, (_, index) => ({ id: `n${index}`, name: "N", sources: [] }))
    const tooMany = await call("POST", "/import", {
      mode: "merge",
      data: { ...archive, profile: { name: "Changed", isKids: false }, collections: full },
    })
    expect(tooMany.statusCode).toBe(400)
    expect(tooMany.json().message).toBe("A profile can have at most 50 collections")
    const [kept] = await database.db.select().from(profiles).where(eq(profiles.id, profileId))
    expect(kept).toEqual(profile)
  })
})

function libraryEntry(mediaId: string, name: string) {
  return {
    mediaType: "movie",
    mediaId,
    name,
    createdAt: "2025-01-01T00:00:00.000Z",
    updatedAt: "2025-01-01T00:00:00.000Z",
  }
}

function progressEntry(videoId: string, positionMs: number, updatedAt: string) {
  return {
    videoId,
    mediaType: "movie",
    mediaId: videoId,
    name: videoId,
    positionMs,
    durationMs: 100_000,
    watched: false,
    continueWatching: true,
    updatedAt,
  }
}

function progressRow(videoId: string, positionMs: number, updatedAt: string) {
  const { updatedAt: _, ...entry } = progressEntry(videoId, positionMs, updatedAt)
  return { ...entry, profileId, updatedAt: new Date(updatedAt) }
}

function addonEntry(manifestId: string, manifestUrl: string, position: number) {
  return {
    manifestId,
    manifestUrl,
    manifest: { id: manifestId, name: manifestId },
    position,
    enabled: true,
  }
}
