import { randomBytes, randomUUID } from "node:crypto"
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import sensible from "@fastify/sensible"
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { asc, eq, sql } from "drizzle-orm"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import Fastify, { type FastifyInstance } from "fastify"
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import { setAddonLink } from "./addon-sharing.js"
import type { Auth } from "./auth.js"
import type { Config } from "./config.js"
import { encryptSecret, stableSecretHash } from "./crypto.js"
import { createDatabase } from "./db/index.js"
import { addonInstallations, householdMembers, households, profiles, users } from "./db/schema.js"
import { registerAddonRoutes } from "./route-modules/addon-routes.js"
import { registerBootstrapRoutes } from "./route-modules/bootstrap-routes.js"
import type { RouteContext } from "./route-modules/context.js"
import { registerProfileRoutes } from "./route-modules/profile-routes.js"

// Only the session is faked. Household access runs for real.
vi.mock("./route-modules/helpers.js", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./route-modules/helpers.js")>()),
  requireUser: async () => ({ id: "parent", email: "parent@example.com" }),
}))

const addonEncryptionKey = randomBytes(32)

let container: StartedPostgreSqlContainer

beforeAll(async () => {
  container = await new PostgreSqlContainer("postgres:16-alpine").start()
}, 120_000)

afterAll(async () => {
  await container?.stop()
})

describe("sharing add-ons between profiles", () => {
  let database: ReturnType<typeof createDatabase>
  let app: FastifyInstance
  let householdId: string
  let rowan: string
  let juno: string
  let kids: string

  beforeAll(async () => {
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
    app = Fastify()
    await app.register(sensible)
    const context = {
      auth: {} as Auth,
      config: { addonEncryptionKey } as Config,
      db: database.db,
    } as RouteContext
    registerProfileRoutes(app, context)
    registerAddonRoutes(app, context)
    registerBootstrapRoutes(app, context)
  }, 120_000)

  afterAll(async () => {
    await app?.close()
    await database?.pool.end()
  })

  beforeEach(async () => {
    const { db } = database
    await db.delete(households)
    await db.delete(users)
    await db.insert(users).values([
      { id: "parent", name: "Parent", email: "parent@example.com" },
      { id: "stranger", name: "Stranger", email: "stranger@example.com" },
    ])
    householdId = await household("parent")
    rowan = await profile(householdId, "Rowan", 1)
    juno = await profile(householdId, "Juno", 2)
    kids = await profile(householdId, "Kids", 3)
    await addon(rowan, "cinemeta", "cinemeta")
    await addon(rowan, "streams", "rowan-key")
    await addon(juno, "subtitles", "subtitles")
  })

  it("links to any profile and follows its changes", async () => {
    const response = await patch(kids, { addonSourceProfileId: juno })
    expect(response.json().profile).toMatchObject({
      addonSourceProfileId: juno,
      usesPrimaryAddons: true,
    })
    expect(await listed(kids)).toEqual(["subtitles"])
    await addon(juno, "trailers", "trailers")
    expect(await listed(kids)).toEqual(["subtitles", "trailers"])

    const bootstrap = await app.inject({ method: "GET", url: "/v1/bootstrap" })
    expect(
      bootstrap.json().households[0].profiles.map((entry: Record<string, unknown>) => [
        entry.name,
        entry.addonSourceProfileId,
        entry.usesPrimaryAddons,
      ]),
    ).toEqual([
      ["Rowan", null, false],
      ["Juno", null, false],
      ["Kids", juno, true],
    ])
  })

  it("refuses edits to a linked list", async () => {
    await patch(kids, { addonSourceProfileId: juno })
    const [shared] = await rows(juno)
    for (const request of [
      { method: "PATCH" as const, payload: { enabled: false } },
      { method: "DELETE" as const },
    ]) {
      const response = await app.inject({
        ...request,
        url: `/v1/profiles/${kids}/addons/${shared!.id}`,
      })
      expect(response.statusCode).toBe(409)
    }
    expect(await rows(juno)).toEqual([shared])
  })

  it("follows a chain and refuses to close it into a loop", async () => {
    await patch(kids, { addonSourceProfileId: juno })
    await patch(juno, { addonSourceProfileId: rowan })
    expect(await listed(kids)).toEqual(["cinemeta", "streams"])

    for (const source of [juno, kids, rowan, rowan.toUpperCase()]) {
      const response = await patch(rowan, { name: "Renamed", addonSourceProfileId: source })
      expect(response.statusCode).toBe(409)
    }
    // The refused request changes nothing, including the name sent with it.
    expect(await stored(rowan)).toMatchObject({ name: "Rowan", addonSourceProfileId: null })
  })

  it("never closes a loop when two profiles link to each other at once", async () => {
    let response: ReturnType<typeof patch> | undefined
    await database.db.transaction(async (tx) => {
      await setAddonLink(tx, (await stored(juno))!, kids)
      // Arrives before the first link commits, so only the household lock can make it wait and see it.
      response = patch(kids, { addonSourceProfileId: juno })
      await Promise.race([response, new Promise((resolve) => setTimeout(resolve, 500))])
    })
    expect((await response!).statusCode).toBe(409)
    expect(await stored(kids)).toMatchObject({ addonSourceProfileId: null })
  })

  it("restores a profile's own add-ons when it stops linking", async () => {
    await addon(kids, "cartoons", "cartoons")
    await patch(kids, { addonSourceProfileId: rowan })
    await patch(kids, { addonSourceProfileId: null })
    expect(await listed(kids)).toEqual(["cartoons"])
  })

  it("leaves a copy behind when an unlinked profile has no add-ons of its own", async () => {
    await patch(kids, { addonSourceProfileId: rowan })
    await patch(kids, { addonSourceProfileId: null })
    expect(await listed(kids)).toEqual(["cinemeta", "streams"])
    await addon(rowan, "trailers", "trailers")
    expect(await listed(kids)).toEqual(["cinemeta", "streams"])
  })

  it("falls back to a profile's own add-ons when the linked profile is deleted", async () => {
    await addon(kids, "cartoons", "cartoons")
    await patch(kids, { addonSourceProfileId: juno })
    await database.db.delete(profiles).where(eq(profiles.id, juno))
    expect(await stored(kids)).toMatchObject({ addonSourceProfileId: null })
    expect(await listed(kids)).toEqual(["cartoons"])
  })

  it("merges without duplicating or changing installed add-ons", async () => {
    await addon(kids, "cartoons", "cartoons")
    await addon(kids, "streams", "kids-key", false)
    const before = await rows(kids)
    const response = await copy(kids, rowan, "merge")
    // Counts only: configured add-on URLs can hold keys.
    expect(response.json()).toEqual({ added: 1, skipped: 1 })
    expect((await rows(kids)).slice(0, 2)).toEqual(before)
    expect(await listed(kids)).toEqual(["cartoons", "streams", "cinemeta"])
    expect((await copy(kids, rowan, "merge")).json()).toEqual({ added: 0, skipped: 2 })
    expect(await listed(rowan)).toEqual(["cinemeta", "streams"])

    // The same URL can be installed under an older manifest ID.
    await addon(juno, "cartoons-2", "cartoons")
    expect((await copy(kids, juno, "merge")).json()).toEqual({ added: 1, skipped: 1 })
  })

  it("replaces the target's add-ons, or keeps them all if the copy fails", async () => {
    await addon(kids, "cartoons", "cartoons")
    await database.db.execute(sql`
      CREATE FUNCTION fail_copy() RETURNS trigger LANGUAGE plpgsql
        AS $$ BEGIN RAISE EXCEPTION 'copy failed'; END $$`)
    await database.db.execute(sql`
      CREATE TRIGGER fail_copy BEFORE INSERT ON addon_installation
        FOR EACH ROW EXECUTE FUNCTION fail_copy()`)
    try {
      expect((await copy(kids, rowan, "replace")).statusCode).toBe(500)
    } finally {
      await database.db.execute(sql`DROP FUNCTION fail_copy CASCADE`)
    }
    expect(await listed(kids)).toEqual(["cartoons"])

    expect((await copy(kids, rowan, "replace")).json()).toEqual({ added: 2, skipped: 0 })
    expect(await listed(kids)).toEqual(["cinemeta", "streams"])
  })

  it("refuses to replace add-ons with an empty list", async () => {
    await database.db.delete(addonInstallations).where(eq(addonInstallations.profileId, juno))
    expect((await copy(rowan, juno, "replace")).statusCode).toBe(409)
    expect(await listed(rowan)).toEqual(["cinemeta", "streams"])
  })

  it("copies what a linked source uses and unlinks the target", async () => {
    await patch(juno, { addonSourceProfileId: rowan })
    await patch(kids, { addonSourceProfileId: juno })
    await copy(kids, juno, "replace")
    expect(await stored(kids)).toMatchObject({ addonSourceProfileId: null })
    expect((await rows(kids)).map((row) => row.manifestId)).toEqual(["cinemeta", "streams"])
    // Juno uses Rowan's add-ons, so copying them back would change nothing.
    expect((await copy(rowan, juno, "replace")).statusCode).toBe(409)
  })

  it("keeps links and copies inside one household the user belongs to", async () => {
    const elsewhere = await household("stranger")
    const other = await profile(elsewhere, "Other", 1)
    await addon(other, "private", "private-key")
    const create = (payload: object) =>
      app.inject({
        method: "POST",
        url: `/v1/households/${householdId}/profiles`,
        payload: { name: "New", ...payload },
      })
    const responses = [
      await patch(kids, { addonSourceProfileId: other }),
      await copy(kids, other, "merge"),
      await patch(other, { addonSourceProfileId: null }),
      await copy(other, rowan, "replace"),
      await patch(kids, { addonSourceProfileId: randomUUID() }),
      await create({ addonSourceProfileId: other }),
      await create({ copyAddonsFromProfileId: other }),
    ]
    for (const response of responses) {
      expect(response.statusCode).toBe(403)
      expect(response.body).not.toContain("private")
    }
    expect(await listed(kids)).toEqual([])
    expect(await database.db.select().from(profiles)).toHaveLength(4)
  })

  it("creates linked, copied, and default profiles", async () => {
    await patch(juno, { addonSourceProfileId: rowan })
    const create = async (payload: object) => {
      const response = await app.inject({
        method: "POST",
        url: `/v1/households/${householdId}/profiles`,
        payload: { name: "New", ...payload },
      })
      expect(response.statusCode).toBe(201)
      return response.json().profile
    }
    const linked = await create({ addonSourceProfileId: juno })
    expect(linked.addonSourceProfileId).toBe(juno)
    expect(await listed(linked.id)).toEqual(["cinemeta", "streams"])

    const copied = await create({ copyAddonsFromProfileId: juno })
    expect(copied.addonSourceProfileId).toBeNull()
    expect(await listed(copied.id)).toEqual(["cinemeta", "streams"])

    const fresh = await create({ usesPrimaryAddons: false })
    expect(fresh.addonSourceProfileId).toBeNull()
    expect(await rows(fresh.id)).not.toHaveLength(0)

    expect((await create({ usesPrimaryAddons: true })).addonSourceProfileId).toBe(rowan)
  })

  it("keeps newer links when an older app saves a profile", async () => {
    // Older apps send the flag they last saw along with every edit.
    await patch(kids, { addonSourceProfileId: juno })
    await patch(kids, { name: "Kiddo", usesPrimaryAddons: true })
    expect(await stored(kids)).toMatchObject({ name: "Kiddo", addonSourceProfileId: juno })
    await patch(kids, { usesPrimaryAddons: false })
    expect(await stored(kids)).toMatchObject({ addonSourceProfileId: null })
    await patch(kids, { usesPrimaryAddons: true })
    expect(await stored(kids)).toMatchObject({ addonSourceProfileId: rowan })

    // They have no control for this on the primary profile, so what they send there means nothing.
    await patch(rowan, { addonSourceProfileId: juno })
    await patch(rowan, { usesPrimaryAddons: false })
    expect(await stored(rowan)).toMatchObject({ addonSourceProfileId: juno })
  })

  async function household(userId: string) {
    const [created] = await database.db.insert(households).values({ name: userId }).returning()
    await database.db
      .insert(householdMembers)
      .values({ householdId: created!.id, userId, role: "owner" })
    return created!.id
  }

  async function profile(inHousehold: string, name: string, minute: number) {
    const [created] = await database.db
      .insert(profiles)
      .values({ householdId: inHousehold, name, createdAt: new Date(Date.UTC(2026, 0, 1, 0, minute)) })
      .returning()
    return created!.id
  }

  async function addon(profileId: string, manifestId: string, secret: string, enabled = true) {
    const url = `https://addons.example/${secret}/manifest.json`
    await database.db.insert(addonInstallations).values({
      profileId,
      manifestId,
      manifestUrlEncrypted: encryptSecret(url, addonEncryptionKey),
      manifestUrlHash: stableSecretHash(url, addonEncryptionKey),
      manifest: { id: manifestId, name: manifestId },
      position: (await rows(profileId)).length,
      enabled,
    })
  }

  function rows(profileId: string) {
    return database.db
      .select()
      .from(addonInstallations)
      .where(eq(addonInstallations.profileId, profileId))
      .orderBy(asc(addonInstallations.position))
  }

  async function stored(profileId: string) {
    const [row] = await database.db.select().from(profiles).where(eq(profiles.id, profileId))
    return row
  }

  async function listed(profileId: string): Promise<string[]> {
    const response = await app.inject({ method: "GET", url: `/v1/profiles/${profileId}/addons` })
    return response.json().addons.map((entry: { manifestId: string }) => entry.manifestId)
  }

  function patch(profileId: string, payload: object) {
    return app.inject({ method: "PATCH", url: `/v1/profiles/${profileId}`, payload })
  }

  function copy(profileId: string, sourceProfileId: string, mode: "merge" | "replace") {
    return app.inject({
      method: "POST",
      url: `/v1/profiles/${profileId}/addons/copy`,
      payload: { sourceProfileId, mode },
    })
  }
})

describe("migration 0024", () => {
  it("turns primary links into profile links", async () => {
    const admin = createDatabase(container.getConnectionUri())
    await admin.db.execute(sql`CREATE DATABASE upgrade`)
    await admin.pool.end()
    const url = new URL(container.getConnectionUri())
    url.pathname = "/upgrade"
    const { db, pool } = createDatabase(url.toString())
    const before = await mkdtemp(join(tmpdir(), "conduit-migrations-"))
    try {
      await cp("./drizzle", before, { recursive: true })
      const journalPath = join(before, "meta/_journal.json")
      const journal = JSON.parse(await readFile(journalPath, "utf8"))
      journal.entries = journal.entries.filter((entry: { idx: number }) => entry.idx < 24)
      await writeFile(journalPath, JSON.stringify(journal))
      await migrate(db, { migrationsFolder: before })
      await db.execute(sql`
        INSERT INTO household (id, name) VALUES
          ('00000000-0000-4000-8000-0000000000a0', 'A'), ('00000000-0000-4000-8000-0000000000b0', 'B')`)
      // The oldest profile is the primary, whatever order the rows were written in.
      await db.execute(sql`
        INSERT INTO profile (id, household_id, name, uses_primary_addons, created_at) VALUES
          ('00000000-0000-4000-8000-0000000000a2', '00000000-0000-4000-8000-0000000000a0', 'A2', true, '2026-01-02'),
          ('00000000-0000-4000-8000-0000000000a1', '00000000-0000-4000-8000-0000000000a0', 'A1', true, '2026-01-01'),
          ('00000000-0000-4000-8000-0000000000a3', '00000000-0000-4000-8000-0000000000a0', 'A3', false, '2026-01-03'),
          ('00000000-0000-4000-8000-0000000000b1', '00000000-0000-4000-8000-0000000000b0', 'B1', false, '2026-01-01'),
          ('00000000-0000-4000-8000-0000000000b2', '00000000-0000-4000-8000-0000000000b0', 'B2', true, '2026-01-02')`)
      await migrate(db, { migrationsFolder: "./drizzle" })
      const migrated = await db.select().from(profiles).orderBy(asc(profiles.name))
      expect(migrated.map((row) => [row.name, row.addonSourceProfileId])).toEqual([
        ["A1", null],
        ["A2", "00000000-0000-4000-8000-0000000000a1"],
        ["A3", null],
        ["B1", null],
        ["B2", "00000000-0000-4000-8000-0000000000b1"],
      ])
    } finally {
      await pool.end()
      await rm(before, { recursive: true })
    }
  }, 60_000)
})
