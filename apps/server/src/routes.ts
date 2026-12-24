import { registerUpdateRoutes } from "./route-modules/update-routes.js"
import type { FastifyInstance } from "fastify"
import { registerAddonRoutes } from "./route-modules/addon-routes.js"
import { registerAuthRoutes } from "./route-modules/auth-routes.js"
import { registerTvAuthRoutes } from "./route-modules/tv-auth-routes.js"
import { registerBootstrapRoutes } from "./route-modules/bootstrap-routes.js"
import type { RouteContext } from "./route-modules/context.js"
import { rehashAddonInstallationUrls } from "./route-modules/helpers.js"
import { registerCollectionRoutes } from "./route-modules/collection-routes.js"
import { registerIntegrationRoutes } from "./route-modules/integration-routes.js"
import { registerLibraryRoutes } from "./route-modules/library-routes.js"
import { registerMetadataRoutes } from "./route-modules/metadata-routes.js"
import { registerMigrationRoutes } from "./route-modules/migration-routes.js"
import { registerPinRoutes } from "./route-modules/pin-routes.js"
import { registerProfileRoutes } from "./route-modules/profile-routes.js"
import { registerQueueRoutes } from "./route-modules/queue-routes.js"
import {
  filterContinueWatching,
  isPlaybackComplete,
  registerProgressRoutes,
  shouldPersistProgressUpdate,
  shouldKeepContinueWatching,
} from "./route-modules/progress-routes.js"
import { registerProgressSyncRoutes } from "./route-modules/progress-sync-routes.js"
import { registerPlaybackRoutes } from "./route-modules/playback-routes.js"

import { registerWatchPartyRoutes } from "./route-modules/watch-party-routes.js"

export async function registerRoutes(app: FastifyInstance, context: RouteContext) {
  await rehashAddonInstallationUrls(context.db, context.config.addonEncryptionKey)

  app.addHook("onSend", async (request, reply, payload) => {
    if (request.url.startsWith("/v1/")) {
      reply.header("cache-control", "private, no-store")
    }
    return payload
  })

  app.get("/health", async () => ({ status: "ok" }))

  registerUpdateRoutes(app, context)
  registerAuthRoutes(app, context)
  registerTvAuthRoutes(app, context)
  registerBootstrapRoutes(app, context)
  registerProfileRoutes(app, context)
  registerCollectionRoutes(app, context)
  registerPinRoutes(app, context)
  registerMetadataRoutes(app, context)
  registerMigrationRoutes(app, context)
  registerAddonRoutes(app, context)
  registerLibraryRoutes(app, context)
  registerProgressRoutes(app, context)
  registerProgressSyncRoutes(app, context)
  registerPlaybackRoutes(app)
  registerQueueRoutes(app, context)
  registerIntegrationRoutes(app, context)
  registerWatchPartyRoutes(app, context)
}

export {
  filterContinueWatching,
  isPlaybackComplete,
  shouldPersistProgressUpdate,
  shouldKeepContinueWatching,
}
