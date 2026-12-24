import { Type } from "@sinclair/typebox"
import type { FastifyInstance } from "fastify"
import type { MediaKey } from "../tmdb.js"
import { findLists, listTitles, type ListKind } from "../tmdb-lists.js"
import type { RouteContext } from "./context.js"
import { requireUser } from "./helpers.js"

const listKind = Type.Union([
  Type.Literal("franchise"),
  Type.Literal("person"),
  Type.Literal("network"),
])

/** What clients can ask TMDB for. */
export function registerMetadataRoutes(app: FastifyInstance, { auth, tmdb }: RouteContext) {
  // Saved collections can still have lists after the token is gone. They are empty then.
  app.get(
    "/v1/metadata/lists/:type/:id",
    {
      schema: {
        params: Type.Object({
          type: listKind,
          id: Type.Integer({ minimum: 1, maximum: 2 ** 31 - 1 }),
        }),
        querystring: Type.Object({ skip: Type.Integer({ minimum: 0, default: 0 }) }),
      },
    },
    async (request, reply) => {
      if (!(await requireUser(request, reply, auth))) return
      const { type, id } = request.params as { type: ListKind; id: number }
      const { skip } = request.query as { skip: number }
      return { metas: tmdb ? await listTitles(tmdb, type, id, skip) : [] }
    },
  )

  // The rest does not exist without a token, as on an older server.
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

  app.get(
    "/v1/metadata/lists",
    {
      schema: {
        querystring: Type.Object({
          type: listKind,
          query: Type.String({ minLength: 1, maxLength: 100, pattern: "\\S" }),
        }),
      },
    },
    async (request, reply) => {
      if (!(await requireUser(request, reply, auth))) return
      const { type, query } = request.query as { type: ListKind; query: string }
      return { lists: await findLists(tmdb, type, query) }
    },
  )
}
