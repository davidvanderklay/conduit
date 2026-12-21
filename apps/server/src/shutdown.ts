import type { FastifyInstance } from "fastify"
import type { Pool } from "pg"

/**
 * Creates the handler for SIGINT and SIGTERM. Cleanup runs once, and repeated calls share the first run.
 * The handler never rejects: it logs each failure, still ends the pool, and makes the process exit with code 1.
 */
export function createShutdown(
  app: Pick<FastifyInstance, "close" | "log">,
  pool: Pick<Pool, "end">,
) {
  let shutdown: Promise<void> | undefined

  const cleanUp = async () => {
    try {
      await app.close()
    } catch (error) {
      app.log.error(error, "Failed to close the HTTP server")
      process.exitCode = 1
    }
    try {
      await pool.end()
    } catch (error) {
      app.log.error(error, "Failed to close the database pool")
      process.exitCode = 1
    }
  }

  return () => (shutdown ??= cleanUp())
}
