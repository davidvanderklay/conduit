import { Type } from "@sinclair/typebox"
import { and, eq } from "drizzle-orm"
import type { FastifyInstance } from "fastify"
import { householdMembers, households, profiles } from "../db/schema.js"
import {
  authorizeParentalPin,
  authorizeProfilePin,
  hideFailedWrite,
  householdSummary,
  loadHousehold,
  savedPin,
  type PinProof,
} from "../profile-pins.js"
import type { RouteContext } from "./context.js"
import { canAccessProfile, requireUser } from "./helpers.js"

const Pin = Type.String({ pattern: "^[0-9]{4}$" })

export const PinProofFields = {
  currentPin: Type.Optional(Pin),
  accountPassword: Type.Optional(Type.String({ maxLength: 128 })),
}

const PinBody = Type.Object({ pin: Type.Union([Pin, Type.Null()]), ...PinProofFields })

/** PINs only ever travel in request bodies, which the request log leaves out. */
export function registerPinRoutes(app: FastifyInstance, context: RouteContext) {
  const { auth, db } = context

  app.post(
    "/v1/profiles/:profileId/unlock",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        body: Type.Object(PinProofFields),
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      const { profile, household } = await loadProfile(profileId)
      await authorizeProfilePin(db, user, profile, household, request.body as PinProof)
      return reply.code(204).send()
    },
  )

  app.put(
    "/v1/profiles/:profileId/pin",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        body: PinBody,
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      const body = request.body as PinProof & { pin: string | null }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      const { profile, household } = await loadProfile(profileId)
      await authorizeProfilePin(db, user, profile, household, body)
      const pin = await savedPin(body.pin)
      await db
        .update(profiles)
        .set({ pinHash: pin.hash, pinUpdatedAt: pin.updatedAt })
        .where(eq(profiles.id, profileId))
        .catch(hideFailedWrite)
      return { household: await householdSummary(db, household.id) }
    },
  )

  app.put(
    "/v1/households/:householdId/parental-pin",
    {
      schema: {
        params: Type.Object({ householdId: Type.String({ format: "uuid" }) }),
        body: PinBody,
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { householdId } = request.params as { householdId: string }
      const body = request.body as PinProof & { pin: string | null }
      const [membership] = await db
        .select({ householdId: householdMembers.householdId })
        .from(householdMembers)
        .where(
          and(eq(householdMembers.householdId, householdId), eq(householdMembers.userId, user.id)),
        )
        .limit(1)
      if (!membership) return reply.forbidden()
      await authorizeParentalPin(db, user, await loadHousehold(db, householdId), body)
      const pin = await savedPin(body.pin)
      await db
        .update(households)
        .set({ parentalPinHash: pin.hash, parentalPinUpdatedAt: pin.updatedAt })
        .where(eq(households.id, householdId))
        .catch(hideFailedWrite)
      return { household: await householdSummary(db, householdId) }
    },
  )

  async function loadProfile(profileId: string) {
    const [row] = await db
      .select({ profile: profiles, household: households })
      .from(profiles)
      .innerJoin(households, eq(households.id, profiles.householdId))
      .where(eq(profiles.id, profileId))
    return row!
  }
}
