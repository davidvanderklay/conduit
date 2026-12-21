import Fastify from "fastify"
import pg from "pg"
import { afterEach, describe, expect, it, vi } from "vitest"
import { createShutdown } from "./shutdown.js"

const originalExitCode = process.exitCode
afterEach(() => {
  process.exitCode = originalExitCode
})

/** Real Fastify and pg objects, so a second `pool.end()` fails as it does in production. */
function setup(onClose: () => Promise<void>) {
  const app = Fastify()
  const pool = new pg.Pool()
  app.addHook("onClose", onClose)
  return {
    shutdown: createShutdown(app, pool),
    close: vi.spyOn(app, "close"),
    end: vi.spyOn(pool, "end"),
    logError: vi.spyOn(app.log, "error"),
    pool,
  }
}

describe("server shutdown", () => {
  it("cleans up once when a second request arrives before the first completes", async () => {
    let finishClosing = () => {}
    const closing = new Promise<void>((resolve) => {
      finishClosing = resolve
    })
    const { shutdown, close, end, logError, pool } = setup(() => closing)

    const requests = [shutdown(), shutdown()]
    expect(end).not.toHaveBeenCalled()
    finishClosing()
    await Promise.all(requests)
    await shutdown()

    expect(close).toHaveBeenCalledTimes(1)
    expect(end).toHaveBeenCalledTimes(1)
    expect(pool.ended).toBe(true)
    expect(logError).not.toHaveBeenCalled()
  })

  it("ends the pool and reports the error when Fastify fails to close", async () => {
    const failure = new Error("close hook failed")
    const { shutdown, logError, pool } = setup(() => Promise.reject(failure))

    await shutdown()

    expect(pool.ended).toBe(true)
    expect(logError).toHaveBeenCalledWith(failure, "Failed to close the HTTP server")
    expect(process.exitCode).toBe(1)
  })
})
