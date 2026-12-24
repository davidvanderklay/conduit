import { hashPassword, verifyPassword } from "better-auth/crypto"
import { and, asc, eq, sql } from "drizzle-orm"
import type { Database } from "./db/index.js"
import { accounts, householdMembers, households, profiles, rateLimitEntries } from "./db/schema.js"
import type { SessionUser } from "./route-modules/context.js"
import { consumeRateLimit, isRecentSession, toProfileSummary } from "./route-modules/helpers.js"

export const MAX_PIN_FAILURES = 5
export const PIN_LOCKOUT_MS = 15 * 60_000

/** Proof that a request may change a PIN or whether a profile is for kids. */
export interface PinProof {
  /** The profile's own PIN where that is enough, or the household's parental PIN. */
  currentPin?: string
  /** The way back in after a forgotten PIN. Empty for an account that has no password. */
  accountPassword?: string
}

type Household = typeof households.$inferSelect
type Profile = typeof profiles.$inferSelect

export async function savedPin(pin: string | null) {
  // better-auth's scrypt hash, with its own random salt.
  return { hash: pin === null ? null : await hashPassword(pin), updatedAt: new Date() }
}

/** A failed query's error lists its values, and the PIN's hash must not reach a log or a response. */
export function hideFailedWrite(): never {
  throw httpError(500, "Could not save the PIN")
}

/** Opening a profile or changing its PIN takes that PIN, the parental PIN, or the account password. */
export async function authorizeProfilePin(
  db: Database,
  user: SessionUser,
  profile: Profile,
  household: Household,
  proof: PinProof,
) {
  await authorize(db, user, household.id, pinHashes(profile, household), proof)
}

/** Changing whether a profile is for kids, or adding one that is not, takes the parental PIN once there is one. */
export async function authorizeParent(
  db: Database,
  user: SessionUser,
  household: Household,
  proof: PinProof,
) {
  await authorize(db, user, household.id, pinHashes(household), proof)
}

/**
 * The parental PIN opens every profile. Without one, somebody could set it to get past a profile's
 * PIN, so the first one takes the account password when any profile has a PIN.
 */
export async function authorizeParentalPin(
  db: Database,
  user: SessionUser,
  household: Household,
  proof: PinProof,
) {
  if (!household.parentalPinHash && proof.accountPassword === undefined) {
    const rows = await db
      .select({ pinHash: profiles.pinHash })
      .from(profiles)
      .where(eq(profiles.householdId, household.id))
    if (rows.some((row) => row.pinHash)) {
      throw httpError(
        403,
        "A profile already has a PIN. Enter your account password to add a parental PIN.",
      )
    }
  }
  await authorizeParent(db, user, household, proof)
}

export async function loadHousehold(db: Database, householdId: string): Promise<Household> {
  const [household] = await db.select().from(households).where(eq(households.id, householdId))
  return household!
}

export async function householdSummary(db: Database, householdId: string) {
  const household = await loadHousehold(db, householdId)
  const rows = await db
    .select()
    .from(profiles)
    .where(eq(profiles.householdId, householdId))
    .orderBy(asc(profiles.createdAt))
  return {
    id: household.id,
    name: household.name,
    hasParentalPin: household.parentalPinHash !== null,
    profiles: rows.map((profile) => toProfileSummary(profile, household)),
  }
}

function pinHashes(...rows: Array<Profile | Household>): string[] {
  return rows
    .map((row) => ("pinHash" in row ? row.pinHash : row.parentalPinHash))
    .filter((hash) => hash !== null)
}

async function authorize(
  db: Database,
  user: SessionUser,
  householdId: string,
  hashes: string[],
  proof: PinProof,
) {
  if (proof.accountPassword !== undefined) {
    await requireAccountOwner(db, user, householdId, proof.accountPassword)
  } else if (hashes.length > 0) {
    if (!proof.currentPin) throw httpError(403, "Enter the PIN to change this")
    await requirePin(db, householdId, hashes, proof.currentPin)
  }
}

async function requirePin(db: Database, householdId: string, hashes: string[], pin: string) {
  // One count per household, because every profile also accepts the parental PIN.
  await countFailures(db, `pin:${householdId}`, "That PIN is not right", async () => {
    for (const hash of hashes) if (await verifyPassword({ hash, password: pin })) return true
    return false
  })
}

async function requireAccountOwner(
  db: Database,
  user: SessionUser,
  householdId: string,
  password: string,
) {
  const [member] = await db
    .select({ role: householdMembers.role })
    .from(householdMembers)
    .where(and(eq(householdMembers.householdId, householdId), eq(householdMembers.userId, user.id)))
  if (member?.role !== "owner") throw httpError(403, "Only the household's owner can reset a PIN")
  const [credential] = await db
    .select({ password: accounts.password })
    .from(accounts)
    .where(and(eq(accounts.userId, user.id), eq(accounts.providerId, "credential")))
  const hash = credential?.password
  if (!hash) {
    if (isRecentSession(user)) return
    throw httpError(403, "Sign out and in again, then reset the PIN within 10 minutes")
  }
  await countFailures(db, `pin-reset:${user.id}`, "The account password is not right", () =>
    verifyPassword({ hash, password }),
  )
}

/** Counts before checking, so parallel guesses can't slip past, and takes the count back on success. */
async function countFailures(
  db: Database,
  key: string,
  failure: string,
  check: () => Promise<boolean>,
) {
  if (!(await consumeRateLimit(db, key, MAX_PIN_FAILURES, PIN_LOCKOUT_MS))) {
    throw httpError(429, "Too many wrong attempts. Try again in 15 minutes.")
  }
  if (!(await check())) throw httpError(403, failure)
  await db
    .update(rateLimitEntries)
    .set({ count: sql`greatest(${rateLimitEntries.count} - 1, 0)` })
    .where(eq(rateLimitEntries.key, key))
}

/** Fastify answers with this status and message. 401 would sign clients out. */
function httpError(statusCode: number, message: string) {
  return Object.assign(new Error(message), { statusCode })
}
