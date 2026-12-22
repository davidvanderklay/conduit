import { randomUUID } from "node:crypto"
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { eq } from "drizzle-orm"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import { afterAll, beforeAll, describe, expect, it } from "vitest"
import { buildApp } from "./app.js"
import { createDatabase } from "./db/index.js"
import { desktopAuthRequests, sessions, users } from "./db/schema.js"
import { hashDesktopCode, pkceChallenge } from "./desktop-auth.js"
import { TV_AUTH_CALLBACK } from "./tv-auth.js"

const DAY = 24 * 60 * 60 * 1000
const authSecret = "session-lifetime-integration-secret-32-characters"

describe("session lifetime", () => {
  let container: StartedPostgreSqlContainer
  let database: ReturnType<typeof createDatabase>
  let app: Awaited<ReturnType<typeof buildApp>>

  beforeAll(async () => {
    container = await new PostgreSqlContainer("postgres:16-alpine").start()
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
    await database.db.insert(users).values({ id: "viewer", email: "viewer@test.invalid", name: "Viewer", role: "owner" })
    app = await buildApp(
      {
        databaseUrl: container.getConnectionUri(),
        authSecret,
        authUrl: "http://localhost:3000",
        webOrigin: "http://localhost:5173",
        addonEncryptionKey: Buffer.alloc(32),
        port: 3000,
        bootstrapMode: "first-user",
        trustProxy: false,
      },
      database.db,
    )
  }, 120_000)
  afterAll(async () => {
    await app?.close()
    await database?.pool.end()
    await container?.stop()
  })

  const bootstrap = (token: string) =>
    app.inject({ method: "GET", url: "/v1/bootstrap", headers: { authorization: `Bearer ${token}` } })

  const daysLeft = async (token: string) => {
    const [session] = await database.db.select().from(sessions).where(eq(sessions.token, token))
    return session && (session.expiresAt.getTime() - Date.now()) / DAY
  }

  it.each([
    ["desktop", "http://127.0.0.1:43123/oauth/callback"],
    ["mobile", "conduit://oauth/callback"],
    ["tv", TV_AUTH_CALLBACK],
  ])("gives a %s sign-in 90 days", async (client, callbackUrl) => {
    const requestId = randomUUID()
    const code = "c".repeat(43)
    const verifier = "v".repeat(43)
    await database.db.insert(desktopAuthRequests).values({
      id: requestId,
      callbackUrl,
      codeChallenge: pkceChallenge(verifier),
      codeHash: hashDesktopCode(code, authSecret),
      userId: "viewer",
      expiresAt: new Date(Date.now() + 60_000),
    })
    const response = await app.inject({
      method: "POST",
      url: `/v1/auth/${client}/exchange`,
      payload: client === "tv" ? { requestId, verifier } : { requestId, code, verifier },
    })
    expect(response.statusCode, response.body).toBe(200)
    const { token, expiresAt } = response.json<{ token: string; expiresAt: string }>()
    expect((new Date(expiresAt).getTime() - Date.now()) / DAY).toBeCloseTo(90, 1)
    expect(await daysLeft(token)).toBeCloseTo(90, 1)
  })

  // 60 days left is a session idle for 30 days; 3 days left is one issued under the old 7-day lifetime.
  it.each([60, 3])("extends a session with %i days left to 90 days on use", async (left) => {
    const token = `idle-session-${left}`
    await database.db
      .insert(sessions)
      .values({ id: token, token, userId: "viewer", expiresAt: new Date(Date.now() + left * DAY) })
    expect((await bootstrap(token)).statusCode).toBe(200)
    expect(await daysLeft(token)).toBeCloseTo(90, 1)
  })

  it("rejects expired and revoked sessions", async () => {
    await database.db.insert(sessions).values([
      { id: "expired", token: "expired", userId: "viewer", expiresAt: new Date(Date.now() - 1000) },
      { id: "revoked", token: "revoked", userId: "viewer", expiresAt: new Date(Date.now() + 90 * DAY) },
    ])
    expect((await bootstrap("expired")).statusCode).toBe(401)
    expect((await bootstrap("revoked")).statusCode).toBe(200)
    await database.db.delete(sessions).where(eq(sessions.id, "revoked"))
    expect((await bootstrap("revoked")).statusCode).toBe(401)
  })
})
