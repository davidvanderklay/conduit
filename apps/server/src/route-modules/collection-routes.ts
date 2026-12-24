import { Type } from "@sinclair/typebox"
import { eq } from "drizzle-orm"
import type { FastifyInstance } from "fastify"
import { MAX_COLLECTIONS, parseCollection, putCollection } from "../collections.js"
import { type MediaCollection, profiles } from "../db/schema.js"
import { loadHousehold } from "../profile-pins.js"
import type { RouteContext } from "./context.js"
import { canAccessProfile, requireUser, toProfileSummary } from "./helpers.js"

const params = Type.Object({
  profileId: Type.String({ format: "uuid" }),
  collectionId: Type.String({ minLength: 1, maxLength: 64 }),
})

type Params = { profileId: string; collectionId: string }

/**
 * Saves and deletes one collection at a time, so a device with an old list
 * does not undo what another one added.
 */
export function registerCollectionRoutes(app: FastifyInstance, { auth, db }: RouteContext) {
  const change = (
    profileId: string,
    update: (collections: MediaCollection[]) => MediaCollection[],
  ) =>
    db.transaction(async (tx) => {
      const [current] = await tx
        .select({ collections: profiles.collections })
        .from(profiles)
        .where(eq(profiles.id, profileId))
        .for("update")
      const collections = update(current!.collections)
      if (collections.length > MAX_COLLECTIONS) return
      const [profile] = await tx
        .update(profiles)
        .set({ collections, updatedAt: new Date() })
        .where(eq(profiles.id, profileId))
        .returning()
      return profile!
    })

  app.put(
    "/v1/profiles/:profileId/collections/:collectionId",
    { schema: { params, body: Type.Unknown() } },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId, collectionId } = request.params as Params
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      let collection: MediaCollection
      try {
        collection = parseCollection({ ...(request.body as object), id: collectionId })
      } catch (error) {
        return reply.badRequest(error instanceof Error ? error.message : "invalid collection")
      }
      const profile = await change(profileId, (saved) => putCollection(saved, collection))
      if (!profile) {
        return reply.badRequest(`A profile can have at most ${MAX_COLLECTIONS} collections`)
      }
      return { profile: toProfileSummary(profile, await loadHousehold(db, profile.householdId)) }
    },
  )

  app.delete(
    "/v1/profiles/:profileId/collections/:collectionId",
    { schema: { params } },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId, collectionId } = request.params as Params
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      const profile = await change(profileId, (saved) =>
        saved.filter(({ id }) => id !== collectionId),
      )
      return { profile: toProfileSummary(profile!, await loadHousehold(db, profile!.householdId)) }
    },
  )
}
