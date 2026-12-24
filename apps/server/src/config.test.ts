import { describe, expect, it } from "vitest"
import { loadConfig } from "./config.js"

const valid = {
  DATABASE_URL: "postgresql://localhost/conduit",
  BETTER_AUTH_SECRET: "a-secure-development-secret",
  BETTER_AUTH_URL: "http://localhost:3000",
  ADDON_ENCRYPTION_KEY: "11".repeat(32),
}

describe("configuration", () => {
  it("accepts a hexadecimal encryption key", () => {
    expect(loadConfig(valid).addonEncryptionKey).toHaveLength(32)
  })

  it("requires database configuration", () => {
    expect(() => loadConfig({ ...valid, DATABASE_URL: "" })).toThrow("DATABASE_URL is required")
  })

  it("defaults to the compatible first-user bootstrap mode", () => {
    expect(loadConfig(valid).bootstrapMode).toBe("first-user")
  })

  it("requires a token for setup-token mode", () => {
    expect(() => loadConfig({ ...valid, CONDUIT_BOOTSTRAP_MODE: "setup-token" })).toThrow(
      "CONDUIT_BOOTSTRAP_TOKEN is required",
    )
    expect(
      loadConfig({
        ...valid,
        CONDUIT_BOOTSTRAP_MODE: "setup-token",
        CONDUIT_BOOTSTRAP_TOKEN: "private-token",
      }).bootstrapToken,
    ).toBe("private-token")
  })

  it("leaves TMDB off until there is a token", () => {
    expect(
      loadConfig({ ...valid, TMDB_READ_ACCESS_TOKEN: " " }).tmdbReadAccessToken,
    ).toBeUndefined()
    expect(loadConfig({ ...valid, TMDB_READ_ACCESS_TOKEN: "read" }).tmdbReadAccessToken).toBe(
      "read",
    )
    expect(() => loadConfig({ ...valid, TMDB_READ_ACCESS_TOKEN: "re\nad" })).toThrow(
      "no TMDB token",
    )
  })

  it("rejects unknown bootstrap modes", () => {
    expect(() => loadConfig({ ...valid, CONDUIT_BOOTSTRAP_MODE: "unsafe" })).toThrow(
      "CONDUIT_BOOTSTRAP_MODE must be setup-token, first-user, or manual",
    )
  })

  it("rejects public HTTP origins in production", () => {
    expect(() =>
      loadConfig({
        ...valid,
        NODE_ENV: "production",
        BETTER_AUTH_URL: "http://example.com",
      }),
    ).toThrow("BETTER_AUTH_URL must use HTTPS in production")
  })

  it("allows loopback HTTP for local production containers", () => {
    expect(
      loadConfig({ ...valid, NODE_ENV: "production", WEB_ORIGIN: "http://localhost:8321" })
        .webOrigin,
    ).toBe("http://localhost:8321")
  })
})
