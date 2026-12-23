import { createServer, type Server } from "node:http"
import type { AddressInfo } from "node:net"
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from "@testcontainers/postgresql"
import { migrate } from "drizzle-orm/node-postgres/migrator"
import { afterAll, beforeAll, describe, expect, it } from "vitest"
import { buildApp } from "./app.js"
import { encryptSecret } from "./crypto.js"
import { createDatabase } from "./db/index.js"
import { desktopAuthRequests, instanceSettings } from "./db/schema.js"
import { TV_AUTH_CALLBACK } from "./tv-auth.js"

describe("custom OpenID sign-in", () => {
  let container: StartedPostgreSqlContainer
  let database: ReturnType<typeof createDatabase>
  let app: Awaited<ReturnType<typeof buildApp>>
  let provider: Server
  let issuer: string

  beforeAll(async () => {
    provider = createServer((_, response) => {
      response.setHeader("content-type", "application/json")
      response.end(
        JSON.stringify({
          issuer,
          authorization_endpoint: `${issuer}/authorize`,
          token_endpoint: `${issuer}/token`,
          userinfo_endpoint: `${issuer}/userinfo`,
          jwks_uri: `${issuer}/jwks`,
        }),
      )
    })
    await new Promise<void>((resolve) => provider.listen(0, "127.0.0.1", resolve))
    issuer = `http://127.0.0.1:${(provider.address() as AddressInfo).port}`

    container = await new PostgreSqlContainer("postgres:16-alpine").start()
    database = createDatabase(container.getConnectionUri())
    await migrate(database.db, { migrationsFolder: "./drizzle" })
    const addonEncryptionKey = Buffer.alloc(32)
    await database.db.update(instanceSettings).set({
      oauthProvider: "oidc",
      oidcEnabled: true,
      oidcIssuer: `${issuer}/.well-known/openid-configuration`,
      oidcClientId: "conduit",
      oidcClientSecretEncrypted: encryptSecret("client-secret", addonEncryptionKey),
    })
    app = await buildApp(
      {
        databaseUrl: container.getConnectionUri(),
        authSecret: "openid-sign-in-integration-secret-32-characters",
        authUrl: "http://localhost:3000",
        webOrigin: "http://localhost:5173",
        addonEncryptionKey,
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
    provider?.close()
  })

  it.each([
    ["desktop", "http://127.0.0.1:43123/oauth/callback"],
    ["mobile", "conduit://oauth/callback"],
    ["tv", TV_AUTH_CALLBACK],
  ])("sends a %s sign-in to the provider", async (client, callbackUrl) => {
    const id = client.padEnd(43, "x")
    await database.db.insert(desktopAuthRequests).values({
      id,
      callbackUrl,
      codeChallenge: "c".repeat(43),
      expiresAt: new Date(Date.now() + 60_000),
    })
    const response = await app.inject({
      method: "GET",
      url: `/v1/auth/${client}/authorize?request=${id}`,
    })
    expect(response.statusCode, response.body).toBe(302)
    const location = new URL(response.headers.location!)
    expect(location.origin + location.pathname).toBe(`${issuer}/authorize`)
    expect(location.searchParams.get("redirect_uri")).toBe(
      "http://localhost:3000/api/auth/callback/conduit-oidc",
    )
  })
})
