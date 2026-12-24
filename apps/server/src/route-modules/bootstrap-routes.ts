import type { FastifyInstance } from "fastify"
import { asc, eq, inArray } from "drizzle-orm"
import { householdMembers, households, profiles } from "../db/schema.js"
import type { RouteContext } from "./context.js"
import { requireUser, toProfileSummary } from "./helpers.js"

export function registerBootstrapRoutes(app: FastifyInstance, context: RouteContext) {
  const { auth, db, tmdb } = context

  app.get("/v1/bootstrap", async (request, reply) => {
    const user = await requireUser(request, reply, auth)
    if (!user) return

    const memberships = await db
      .select({
        householdId: households.id,
        householdName: households.name,
        role: householdMembers.role,
        parentalPinHash: households.parentalPinHash,
        parentalPinUpdatedAt: households.parentalPinUpdatedAt,
      })
      .from(householdMembers)
      .innerJoin(households, eq(households.id, householdMembers.householdId))
      .where(eq(householdMembers.userId, user.id))

    const householdIds = memberships.map((membership) => membership.householdId)
    const profileRows =
      householdIds.length === 0
        ? []
        : await db
            .select()
            .from(profiles)
            .where(inArray(profiles.householdId, householdIds))
            .orderBy(asc(profiles.createdAt))

    return {
      user: { email: user.email },
      tmdbEnabled: Boolean(tmdb),
      tmdbListsEnabled: Boolean(tmdb),
      households: memberships.map((membership) => ({
        id: membership.householdId,
        name: membership.householdName,
        role: membership.role,
        hasParentalPin: membership.parentalPinHash !== null,
        profiles: profileRows
          .filter((profile) => profile.householdId === membership.householdId)
          .map((profile) => toProfileSummary(profile, membership)),
      })),
    }
  })
}
