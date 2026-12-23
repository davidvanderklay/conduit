import { and, asc, eq } from "drizzle-orm"
import type { Database } from "./db/index.js"
import { addonInstallations, households, profiles } from "./db/schema.js"

type Transaction = Parameters<Parameters<Database["transaction"]>[0]>[0]
type Profile = Pick<
  typeof profiles.$inferSelect,
  "id" | "householdId" | "name" | "addonSourceProfileId"
>

export interface AddonLinkRequest {
  /** The profile to link to, or null to stop linking. */
  addonSourceProfileId?: string | null
  /** The only link apps from before addonSourceProfileId know about. */
  usesPrimaryAddons?: boolean
}

/** Follows links to the profile that holds the add-ons this profile uses. */
export async function resolveAddonProfileId(
  db: Pick<Database, "select">,
  profileId: string,
): Promise<string> {
  return (await addonLinkChain(db, profileId)).at(-1)!
}

/** The profile and every profile it links through. Links may chain; setAddonLink refuses loops. */
async function addonLinkChain(db: Pick<Database, "select">, profileId: string): Promise<string[]> {
  const chain = [profileId]
  for (;;) {
    const [profile] = await db
      .select({ source: profiles.addonSourceProfileId })
      .from(profiles)
      .where(eq(profiles.id, chain.at(-1)!))
    if (!profile?.source || chain.includes(profile.source)) return chain
    chain.push(profile.source)
  }
}

/** The link a request asks for, or undefined when it leaves the link alone. */
export async function requestedAddonLink(
  tx: Transaction,
  profile: Profile,
  request: AddonLinkRequest,
): Promise<string | null | undefined> {
  if (request.addonSourceProfileId !== undefined) return request.addonSourceProfileId
  if (request.usesPrimaryAddons === undefined) return undefined
  // Older apps resend the flag with every profile edit. They see any link as "primary", so true
  // keeps the link there is, and they never offer the flag on the primary profile itself.
  if (request.usesPrimaryAddons && profile.addonSourceProfileId) return undefined
  const [primary] = await tx
    .select({ id: profiles.id })
    .from(profiles)
    .where(eq(profiles.householdId, profile.householdId))
    .orderBy(asc(profiles.createdAt))
    .limit(1)
  if (primary!.id === profile.id) return undefined
  return request.usesPrimaryAddons ? primary!.id : null
}

/** Column values for a link. The boolean is only for servers from before addon_source_profile_id. */
export function addonLinkColumns(addonSourceProfileId: string | null) {
  return { addonSourceProfileId, usesPrimaryAddons: addonSourceProfileId !== null }
}

/**
 * Links a profile to another one, or unlinks it with null. Its own add-ons are kept while linked
 * and come back afterwards. A profile that has none keeps a copy of the add-ons it was using.
 */
export async function setAddonLink(
  tx: Transaction,
  profile: Profile,
  sourceProfileId: string | null,
): Promise<void> {
  await lockHousehold(tx, profile.householdId)
  if (sourceProfileId) {
    // PostgreSQL also matches ids written in upper case, so continue with the stored one.
    sourceProfileId = await requireOtherSource(tx, profile, sourceProfileId)
  } else {
    const [own] = await tx
      .select({ id: addonInstallations.id })
      .from(addonInstallations)
      .where(eq(addonInstallations.profileId, profile.id))
      .limit(1)
    if (!own) await insertCopies(tx, profile.id, await effectiveAddons(tx, profile.id), 0)
  }
  await saveLink(tx, profile.id, sourceProfileId)
}

/** Copies the add-ons a source profile uses, and unlinks the target so it uses its own. */
export async function copyAddons(
  tx: Transaction,
  target: Profile,
  sourceProfileId: string,
  mode: "merge" | "replace",
): Promise<{ added: number; skipped: number }> {
  await lockHousehold(tx, target.householdId)
  const source = await effectiveAddons(tx, await requireOtherSource(tx, target, sourceProfileId))
  if (mode === "replace") {
    if (source.length === 0) throw httpError(409, "That profile has no add-ons to copy")
    await tx.delete(addonInstallations).where(eq(addonInstallations.profileId, target.id))
    await saveLink(tx, target.id, null)
  } else {
    await setAddonLink(tx, target, null)
  }
  const existing = await effectiveAddons(tx, target.id)
  // A differently configured copy of an installed add-on would duplicate its results.
  const installed = new Set(existing.map((addon) => addon.manifestId))
  const missing = source.filter((addon) => !installed.has(addon.manifestId))
  const position = Math.max(-1, ...existing.map((addon) => addon.position)) + 1
  const added = await insertCopies(tx, target.id, missing, position)
  return { added, skipped: source.length - added }
}

async function effectiveAddons(tx: Transaction, profileId: string) {
  return tx
    .select()
    .from(addonInstallations)
    .where(eq(addonInstallations.profileId, await resolveAddonProfileId(tx, profileId)))
    .orderBy(asc(addonInstallations.position), asc(addonInstallations.createdAt))
}

async function insertCopies(
  tx: Transaction,
  profileId: string,
  addons: Array<typeof addonInstallations.$inferSelect>,
  firstPosition: number,
): Promise<number> {
  if (addons.length === 0) return 0
  const inserted = await tx
    .insert(addonInstallations)
    .values(
      addons.map((addon, index) => ({
        profileId,
        manifestId: addon.manifestId,
        manifestUrlEncrypted: addon.manifestUrlEncrypted,
        manifestUrlHash: addon.manifestUrlHash,
        manifest: addon.manifest,
        position: firstPosition + index,
        enabled: addon.enabled,
      })),
    )
    .onConflictDoNothing()
    .returning({ id: addonInstallations.id })
  return inserted.length
}

async function saveLink(tx: Transaction, profileId: string, sourceProfileId: string | null) {
  await tx.update(profiles).set(addonLinkColumns(sourceProfileId)).where(eq(profiles.id, profileId))
}

/** One link or copy at a time per household, so two requests cannot close a loop between them. */
async function lockHousehold(tx: Transaction, householdId: string) {
  await tx
    .select({ id: households.id })
    .from(households)
    .where(eq(households.id, householdId))
    .for("no key update")
}

/** The source must be in the profile's household and must not already use the profile's add-ons. */
async function requireOtherSource(
  tx: Transaction,
  profile: Profile,
  sourceProfileId: string,
): Promise<string> {
  const [source] = await tx
    .select({ id: profiles.id, name: profiles.name })
    .from(profiles)
    .where(and(eq(profiles.id, sourceProfileId), eq(profiles.householdId, profile.householdId)))
  if (!source) throw httpError(403, "Forbidden")
  if (source.id === profile.id) {
    throw httpError(409, "A profile can't use its own add-ons as a source")
  }
  if ((await addonLinkChain(tx, source.id)).includes(profile.id)) {
    throw httpError(409, `${source.name} already uses ${profile.name}'s add-ons`)
  }
  return source.id
}

/** Fastify answers with this status and message; throwing also rolls the transaction back. */
function httpError(statusCode: number, message: string) {
  return Object.assign(new Error(message), { statusCode })
}
