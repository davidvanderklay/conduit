import { randomBytes } from "node:crypto"
import { Writable } from "node:stream"
import sensible from "@fastify/sensible"
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { hashPassword } from "better-auth/crypto"
import { eq, sql } from "drizzle-orm"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import Fastify, { type FastifyInstance } from "fastify"
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest"
import type { Auth } from "./auth.js"
import type { Config } from "./config.js"
import { createDatabase } from "./db/index.js"
import {
  accounts,
  householdMembers,
  households,
  profiles,
  rateLimitEntries,
  users,
} from "./db/schema.js"
import { MAX_PIN_FAILURES } from "./profile-pins.js"
import { registerBootstrapRoutes } from "./route-modules/bootstrap-routes.js"
import { registerCollectionRoutes } from "./route-modules/collection-routes.js"
import type { RouteContext } from "./route-modules/context.js"
import { registerPinRoutes } from "./route-modules/pin-routes.js"
import { registerProfileRoutes } from "./route-modules/profile-routes.js"

const session = vi.hoisted(() => ({ userId: "parent", createdAt: new Date(0) }))

// Only the session is faked. Household access runs for real.
vi.mock("./route-modules/helpers.js", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./route-modules/helpers.js")>()),
  requireUser: async () => ({
    id: session.userId,
    email: "someone@example.com",
    sessionCreatedAt: session.createdAt,
  }),
}))

const PASSWORD = "correct horse battery"

let container: StartedPostgreSqlContainer
let database: ReturnType<typeof createDatabase>
let app: FastifyInstance
let logs = ""
let householdId: string
let adult: string
let kids: string

beforeAll(async () => {
  container = await new PostgreSqlContainer("postgres:16-alpine").start()
  database = createDatabase(container.getConnectionUri())
  await migrate(database.db, { migrationsFolder: "./drizzle" })
  const stream = new Writable({
    write(chunk, _encoding, done) {
      logs += String(chunk)
      done()
    },
  })
  app = Fastify({ logger: { level: "trace", stream } })
  await app.register(sensible)
  const context = {
    auth: {} as Auth,
    config: { addonEncryptionKey: randomBytes(32) } as Config,
    db: database.db,
  } as RouteContext
  registerProfileRoutes(app, context)
  registerCollectionRoutes(app, context)
  registerPinRoutes(app, context)
  registerBootstrapRoutes(app, context)
}, 120_000)

afterAll(async () => {
  await app?.close()
  await database?.pool.end()
  await container?.stop()
})

beforeEach(async () => {
  const { db } = database
  session.userId = "parent"
  session.createdAt = new Date(0)
  await db.delete(rateLimitEntries)
  await db.delete(households)
  await db.delete(users)
  await db.insert(users).values([
    { id: "parent", name: "Parent", email: "parent@example.com" },
    { id: "member", name: "Member", email: "member@example.com" },
    { id: "stranger", name: "Stranger", email: "stranger@example.com" },
  ])
  await db.insert(accounts).values({
    id: "parent-password",
    accountId: "parent",
    providerId: "credential",
    userId: "parent",
    password: await hashPassword(PASSWORD),
  })
  const [household] = await db.insert(households).values({ name: "Home" }).returning()
  householdId = household!.id
  await db.insert(householdMembers).values([
    { householdId, userId: "parent", role: "owner" },
    { householdId, userId: "member", role: "member" },
  ])
  const rows = await db
    .insert(profiles)
    .values([
      { householdId, name: "Adult", createdAt: new Date(1) },
      { householdId, name: "Kids", isKids: true, createdAt: new Date(2) },
    ])
    .returning()
  adult = rows[0]!.id
  kids = rows[1]!.id
})

describe("profile PINs", () => {
  it("locks a profile and opens it with its PIN only", async () => {
    expect(await locks()).toEqual({ Adult: null, Kids: null })
    expect((await setPin(adult, { pin: "1234" })).statusCode).toBe(200)
    expect(await locks()).toEqual({ Adult: expect.any(String), Kids: null })

    expect((await unlock(adult, "4321")).statusCode).toBe(403)
    expect((await unlock(adult, "1234")).statusCode).toBe(204)
    expect((await open(adult, {})).statusCode).toBe(403)
    expect((await open(adult, { accountPassword: PASSWORD })).statusCode).toBe(204)
  })

  it("needs the current PIN to change or remove one, and asks again after a change", async () => {
    await setPin(adult, { pin: "1234" })
    const before = await locks()
    expect((await setPin(adult, { pin: null })).statusCode).toBe(403)
    expect((await setPin(adult, { pin: "5555", currentPin: "9999" })).statusCode).toBe(403)
    expect((await unlock(adult, "1234")).statusCode).toBe(204)

    expect((await setPin(adult, { pin: "5555", currentPin: "1234" })).statusCode).toBe(200)
    expect((await locks()).Adult).not.toBe(before.Adult)
    expect((await unlock(adult, "1234")).statusCode).toBe(403)
    expect((await setPin(adult, { pin: null, currentPin: "5555" })).statusCode).toBe(200)
    expect((await locks()).Adult).toBeNull()
  })

  it("stops guesses for the whole household, even with the right PIN or in parallel", async () => {
    await setPin(adult, { pin: "1234" })
    await setPin(kids, { pin: "7777" })
    // Opening a profile whose PIN you know must not give guesses back.
    const guesses = await Promise.all(
      Array.from({ length: MAX_PIN_FAILURES + 3 }, (_, index) => unlock(adult, `000${index}`)),
    )
    const refused = guesses.filter((guess) => guess.statusCode === 403)
    expect(refused).toHaveLength(MAX_PIN_FAILURES)
    expect((await unlock(kids, "7777")).statusCode).toBe(429)
    expect((await unlock(adult, "1234")).statusCode).toBe(429)
    expect((await setPin(adult, { pin: null, currentPin: "1234" })).statusCode).toBe(429)
    // The owner can still get in.
    expect((await setPin(adult, { pin: null, accountPassword: PASSWORD })).statusCode).toBe(200)
  })

  it("does not count correct PINs", async () => {
    await setPin(adult, { pin: "1234" })
    for (let index = 0; index < MAX_PIN_FAILURES * 2; index += 1) {
      expect((await unlock(adult, "1234")).statusCode).toBe(204)
    }
  })

  it("lets only the owner reset a forgotten PIN", async () => {
    await setPin(adult, { pin: "1234" })
    expect((await setPin(adult, { pin: null, accountPassword: "wrong" })).statusCode).toBe(403)
    expect((await setPin(adult, { pin: null, accountPassword: "" })).statusCode).toBe(403)
    session.createdAt = new Date()
    // A new session is not enough while the account has a password.
    expect((await setPin(adult, { pin: null, accountPassword: "" })).statusCode).toBe(403)
    session.userId = "member"
    expect((await setPin(adult, { pin: null, accountPassword: "" })).statusCode).toBe(403)
    session.userId = "parent"
    expect((await setPin(adult, { pin: null, accountPassword: PASSWORD })).statusCode).toBe(200)
  })

  it("accepts a recent sign-in from an owner without a password", async () => {
    await setPin(adult, { pin: "1234" })
    await database.db.delete(accounts)
    expect((await setPin(adult, { pin: null, accountPassword: "" })).statusCode).toBe(403)
    session.createdAt = new Date()
    expect((await setPin(adult, { pin: null, accountPassword: "" })).statusCode).toBe(200)
  })

  it("keeps other accounts out", async () => {
    session.userId = "stranger"
    expect((await setPin(adult, { pin: "1234" })).statusCode).toBe(403)
    expect((await unlock(adult, "1234")).statusCode).toBe(403)
    expect((await setParentalPin({ pin: "1234" })).statusCode).toBe(403)
  })

  it("keeps the lock on a profile whose collections change", async () => {
    await setPin(adult, { pin: "1234" })
    const { Adult: lock } = await locks()
    const url = `/v1/profiles/${adult}/collections/list`
    const payload = { name: "List", sources: [] }
    const saved = await app.inject({ method: "PUT", url, payload })
    const deleted = await app.inject({ method: "DELETE", url })
    expect(saved.json().profile).toMatchObject({ hasPin: true, lock })
    expect(deleted.json().profile).toMatchObject({ hasPin: true, lock })
  })

  it("never returns, exports, or logs a PIN or its hash", async () => {
    logs = ""
    const responses = [
      await setPin(adult, { pin: "8642" }),
      await setParentalPin({ pin: "9753", accountPassword: PASSWORD }),
      await unlock(adult, "8642"),
      await setPin(adult, { pin: "86421", currentPin: "9753" }),
      await app.inject({ method: "GET", url: "/v1/bootstrap" }),
      await app.inject({ method: "GET", url: `/v1/profiles/${adult}/export?includeSecrets=true` }),
      await patch(adult, { name: "Renamed" }),
      await app.inject({ method: "DELETE", url: `/v1/profiles/${adult}/collections/list` }),
    ]
    const [stored] = await database.db.select().from(profiles).where(eq(profiles.id, adult))
    expect(stored!.pinHash).toMatch(/^[0-9a-f]{32}:[0-9a-f]{128}$/)
    const seen = logs + responses.map((response) => response.body).join()
    expect(seen).not.toMatch(/pinHash|parentalPinHash/)
    expect(seen).not.toContain(stored!.pinHash)
    expect(seen).not.toMatch(/\b(8642|86421|9753)\b/)
  })

  it("keeps the hash out of the error when saving fails", async () => {
    const { db } = database
    logs = ""
    await db.execute(sql`alter table profile add constraint refused check (pin_hash is null)`)
    await db.execute(sql`alter table household add constraint refused check (parental_pin_hash is null)`)
    try {
      const responses = [await setPin(adult, { pin: "8642" }), await setParentalPin({ pin: "9753" })]
      expect(responses.map((response) => response.statusCode)).toEqual([500, 500])
      const seen = logs + responses.map((response) => response.body).join()
      expect(seen).toContain("Could not save the PIN")
      expect(seen).not.toMatch(/[0-9a-f]{32}:[0-9a-f]{128}/)
    } finally {
      await db.execute(sql`alter table profile drop constraint refused`)
      await db.execute(sql`alter table household drop constraint refused`)
    }
  })
})

describe("the parental PIN", () => {
  it("locks every profile that is not for kids, and opens any profile", async () => {
    await setPin(kids, { pin: "1111" })
    await setParentalPin({ pin: "2222", accountPassword: PASSWORD })
    expect(await locks()).toEqual({ Adult: expect.any(String), Kids: expect.any(String) })
    expect((await unlock(adult, "1111")).statusCode).toBe(403)
    expect((await unlock(adult, "2222")).statusCode).toBe(204)
    expect((await unlock(kids, "2222")).statusCode).toBe(204)
    await setPin(kids, { pin: null, currentPin: "2222" })
    expect((await locks()).Kids).toBeNull()
  })

  it("can't be added to get past a profile's PIN", async () => {
    await setPin(adult, { pin: "1234" })
    expect((await setParentalPin({ pin: "0000" })).statusCode).toBe(403)
    expect((await setParentalPin({ pin: "0000", currentPin: "1234" })).statusCode).toBe(403)
    expect((await setParentalPin({ pin: "0000", accountPassword: PASSWORD })).statusCode).toBe(200)
  })

  it("guards PINs, kids profiles, and new profiles without limits", async () => {
    await setParentalPin({ pin: "2222" })
    expect((await setParentalPin({ pin: null })).statusCode).toBe(403)
    // A child who could add a PIN to an adult's profile could then open it.
    expect((await setPin(adult, { pin: "1234" })).statusCode).toBe(403)
    expect((await patch(kids, { isKids: false })).statusCode).toBe(403)
    expect((await patch(kids, { name: "Juno" })).statusCode).toBe(200)
    // Kids profiles stay open, so marking an adult's profile as one would open it.
    expect((await patch(adult, { isKids: true })).statusCode).toBe(403)
    expect((await patch(adult, { name: "Ann", isKids: false })).statusCode).toBe(200)
    expect((await create({ name: "New" })).statusCode).toBe(403)
    expect((await create({ name: "New", isKids: true })).statusCode).toBe(403)

    expect((await patch(kids, { isKids: false, currentPin: "2222" })).statusCode).toBe(200)
    // An app that has not heard of that change yet must not get in with any PIN.
    expect((await patch(kids, { isKids: false, currentPin: "0000" })).statusCode).toBe(403)
    expect((await create({ name: "New", currentPin: "2222" })).statusCode).toBe(201)
    expect((await setParentalPin({ pin: null, currentPin: "2222" })).statusCode).toBe(200)
  })

  it("guards rating limits, and leaves limited profiles open", async () => {
    expect(await limits()).toEqual({ Adult: null, Kids: 10 })
    expect((await patch(adult, { ratingLimit: 14 })).statusCode).toBe(200)
    expect((await patch(kids, { ratingLimit: 6 })).statusCode).toBe(200)
    expect((await patch(kids, { ratingLimit: 7 })).statusCode).toBe(400)
    await setParentalPin({ pin: "2222" })
    expect(await locks()).toEqual({ Adult: null, Kids: null })

    expect((await patch(kids, { ratingLimit: 14 })).statusCode).toBe(403)
    expect((await patch(kids, { ratingLimit: null })).statusCode).toBe(403)
    expect((await patch(kids, { name: "Kids", ratingLimit: 6 })).statusCode).toBe(200)
    expect((await patch(adult, { ratingLimit: null, currentPin: "2222" })).statusCode).toBe(200)
    expect(await limits()).toEqual({ Adult: null, Kids: 6 })
    expect(await locks()).toEqual({ Adult: expect.any(String), Kids: null })
    // Marking it with a limit would open it.
    expect((await patch(adult, { ratingLimit: 14 })).statusCode).toBe(403)
  })

  it("refuses a PIN it can't check, because the app that sent it opens the profile", async () => {
    await setPin(kids, { pin: "1111" })
    // The app that sends this has not heard that the parental PIN is gone.
    expect((await patch(kids, { isKids: false, currentPin: "0000" })).statusCode).toBe(409)
    expect(await isKids(kids)).toBe(true)
    expect((await patch(kids, { isKids: false })).statusCode).toBe(200)
  })

  it("keeps who is a kid through an import", async () => {
    const data = (isKids: boolean) => ({
      format: "conduit-profile",
      version: 1,
      exportedAt: new Date().toISOString(),
      profile: { name: "Imported", isKids },
      library: [],
      progress: [],
      addons: [],
    })
    const importInto = (profileId: string, isKids: boolean) =>
      app.inject({
        method: "POST",
        url: `/v1/profiles/${profileId}/import`,
        payload: { mode: "replace", data: data(isKids) },
      })
    await setParentalPin({ pin: "2222" })
    expect((await importInto(kids, false)).statusCode).toBe(200)
    expect((await importInto(adult, true)).statusCode).toBe(200)
    expect([await isKids(kids), await isKids(adult)]).toEqual([true, false])
    await setParentalPin({ pin: null, currentPin: "2222" })
    await importInto(kids, false)
    expect(await isKids(kids)).toBe(false)
  })
})

async function isKids(profileId: string) {
  const [row] = await database.db.select().from(profiles).where(eq(profiles.id, profileId))
  return row!.isKids
}

function setPin(profileId: string, payload: object) {
  return app.inject({ method: "PUT", url: `/v1/profiles/${profileId}/pin`, payload })
}

function setParentalPin(payload: object) {
  return app.inject({
    method: "PUT",
    url: `/v1/households/${householdId}/parental-pin`,
    payload,
  })
}

function unlock(profileId: string, currentPin: string) {
  return open(profileId, { currentPin })
}

function open(profileId: string, payload: object) {
  return app.inject({ method: "POST", url: `/v1/profiles/${profileId}/unlock`, payload })
}

function patch(profileId: string, payload: object) {
  return app.inject({ method: "PATCH", url: `/v1/profiles/${profileId}`, payload })
}

function create(payload: object) {
  return app.inject({ method: "POST", url: `/v1/households/${householdId}/profiles`, payload })
}

async function locks() {
  return Object.fromEntries((await summaries()).map(({ name, lock }) => [name, lock]))
}

async function limits() {
  return Object.fromEntries((await summaries()).map(({ name, ratingLimit }) => [name, ratingLimit]))
}

async function summaries() {
  const response = await app.inject({ method: "GET", url: "/v1/bootstrap" })
  const { households } = response.json() as {
    households: Array<{
      profiles: Array<{ name: string; lock: string | null; ratingLimit: number | null }>
    }>
  }
  return households[0]!.profiles
}
