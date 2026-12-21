import dotenv from "dotenv"
import { buildApp } from "./app.js"
import { loadConfig } from "./config.js"
import { createDatabase } from "./db/index.js"
import { createShutdown } from "./shutdown.js"

dotenv.config({ path: new URL("../../../.env", import.meta.url) })

const config = loadConfig()
const { db, pool } = createDatabase(config.databaseUrl)
const app = await buildApp(config, db)

const shutdown = createShutdown(app, pool)

process.on("SIGINT", shutdown)
process.on("SIGTERM", shutdown)

await app.listen({ host: "0.0.0.0", port: config.port })
