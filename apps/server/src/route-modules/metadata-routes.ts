import { Type } from "@sinclair/typebox"
import type { FastifyInstance } from "fastify"
import type { MediaKey } from "../tmdb.js"
import type { RouteContext } from "./context.js"
import { requireUser } from "./helpers.js"

/** What clients can ask TMDB for. Without a token the routes do not exist, as on an older server. */
export function registerMetadataRoutes(app: FastifyInstance, { auth, tmdb }: RouteContext) {
  if (!tmdb) return

  app.post(
    "/v1/metadata/certifications",
    {
      schema: {
        body: Type.Object({
          items: Type.Array(
            Type.Object({
              type: Type.Union([Type.Literal("movie"), Type.Literal("series")]),
              id: Type.String({ minLength: 1, maxLength: 512 }),
            }),
            { maxItems: 100 },
          ),
        }),
      },
    },
    async (request, reply) => {
      if (!(await requireUser(request, reply, auth))) return
      const { items } = request.body as { items: MediaKey[] }
      return { certifications: await tmdb.certifications(items) }
    },
  )
}
