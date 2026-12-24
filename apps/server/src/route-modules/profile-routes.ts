import { Type } from "@sinclair/typebox"
import { and, asc, eq, sql } from "drizzle-orm"
import type { FastifyInstance } from "fastify"
import { decryptSecret, encryptSecret, stableSecretHash } from "../crypto.js"
import { defaultAddonInstallations } from "../default-addons.js"
import {
  type HomeRowSetting,
  addonInstallations,
  householdMembers,
  households,
  libraryItems,
  profiles,
  progressAppliedOperations,
  progressCanonicalTitles,
  progressEvents,
  progressSyncState,
  progressTitleAliases,
  watchProgress,
} from "../db/schema.js"
import { MAX_COLLECTIONS, putCollection } from "../collections.js"
import {
  MAX_IMPORT_BYTES,
  PORTABLE_DATA_FORMAT,
  PORTABLE_DATA_VERSION,
  previewPortableData,
  validatePortableData,
  type PortableProfileData,
} from "../portable-data.js"
import type { RouteContext } from "./context.js"
import { authorizeParent, loadHousehold, type PinProof } from "../profile-pins.js"
import { PinProofFields } from "./pin-routes.js"
import {
  addonLinkColumns,
  copyAddons,
  requestedAddonLink,
  setAddonLink,
  type AddonLinkRequest,
} from "../addon-sharing.js"
import {
  canAccessProfile,
  normalizeManifestUrl,
  requireUser,
  toProfileSummary,
  toProgressItem,
} from "./helpers.js"
import { CONTINUE_WATCHING_ENTRY_POSITION_MS } from "./progress-routes.js"

const HomeRowsBody = Type.Array(
  Type.Object(
    {
      key: Type.String({ minLength: 1, maxLength: 512 }),
      enabled: Type.Boolean(),
      title: Type.Optional(Type.String({ maxLength: 120 })),
    },
    { additionalProperties: false },
  ),
  { maxItems: 1000 },
)

const AddonSourceBody = Type.Optional(
  Type.Union([Type.String({ format: "uuid" }), Type.Null()]),
)

/** All ages, PG and PG-13, as the oldest age a title may be rated for. */
const RatingLimitBody = Type.Optional(
  Type.Union([Type.Literal(6), Type.Literal(10), Type.Literal(14), Type.Null()]),
)

export function registerProfileRoutes(app: FastifyInstance, context: RouteContext) {
  const { auth, config, db } = context

  app.post(
    "/v1/households",
    {
      schema: {
        body: Type.Object({
          name: Type.String({ minLength: 1, maxLength: 80 }),
          profileName: Type.String({ minLength: 1, maxLength: 80 }),
        }),
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const body = request.body as { name: string; profileName: string }

      const result = await db.transaction(async (tx) => {
        const [household] = await tx
          .insert(households)
          .values({ name: body.name.trim() })
          .returning()
        await tx.insert(householdMembers).values({
          householdId: household!.id,
          userId: user.id,
          role: "owner",
        })
        const [profile] = await tx
          .insert(profiles)
          .values({
            householdId: household!.id,
            name: body.profileName.trim(),
          })
          .returning()
        await tx
          .insert(addonInstallations)
          .values(defaultAddonInstallations(profile!.id, config.addonEncryptionKey))
        return { household: household!, profile: profile! }
      })

      return reply.code(201).send(result)
    },
  )

  app.post(
    "/v1/households/:householdId/profiles",
    {
      schema: {
        params: Type.Object({ householdId: Type.String({ format: "uuid" }) }),
        body: Type.Object({
          name: Type.String({ minLength: 1, maxLength: 80, pattern: "\\S" }),
          isKids: Type.Optional(Type.Boolean()),
          ratingLimit: RatingLimitBody,
          addonSourceProfileId: AddonSourceBody,
          usesPrimaryAddons: Type.Optional(Type.Boolean()),
          avatarColor: Type.Optional(Type.String({ pattern: "^#[0-9A-Fa-f]{6}$" })),
          avatarUrl: Type.Optional(Type.String({ maxLength: 2048, pattern: "^https?://" })),
          copyAddonsFromProfileId: Type.Optional(Type.String({ format: "uuid" })),
          ...PinProofFields,
        }),
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { householdId } = request.params as { householdId: string }
      const body = request.body as AddonLinkRequest &
        PinProof & {
          name: string
          isKids?: boolean
          ratingLimit?: number | null
          avatarColor?: string
          avatarUrl?: string
          copyAddonsFromProfileId?: string
        }

      const [membership] = await db
        .select({ householdId: householdMembers.householdId })
        .from(householdMembers)
        .where(
          and(eq(householdMembers.householdId, householdId), eq(householdMembers.userId, user.id)),
        )
        .limit(1)
      if (!membership) return reply.forbidden()
      const household = await loadHousehold(db, householdId)
      // Also for a limited profile, because its limit could be looser than that of whoever adds it.
      await authorizeParent(db, user, household, body)

      const profile = await db.transaction(async (tx) => {
        const [created] = await tx
          .insert(profiles)
          .values({
            householdId,
            name: body.name.trim(),
            isKids: body.isKids ?? false,
            ratingLimit: body.ratingLimit,
            avatarColor: body.avatarColor,
            avatarUrl: body.avatarUrl,
          })
          .returning()
        const link = await requestedAddonLink(tx, created!, body)
        if (link) {
          await setAddonLink(tx, created!, link)
          return { ...created!, ...addonLinkColumns(link) }
        }
        if (body.copyAddonsFromProfileId) {
          await copyAddons(tx, created!, body.copyAddonsFromProfileId, "merge")
        } else {
          await tx
            .insert(addonInstallations)
            .values(defaultAddonInstallations(created!.id, config.addonEncryptionKey))
        }
        return created!
      })

      return reply.code(201).send({ profile: toProfileSummary(profile, household) })
    },
  )

  app.patch(
    "/v1/profiles/:profileId",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        body: Type.Object(
          {
            name: Type.Optional(Type.String({ minLength: 1, maxLength: 80 })),
            isKids: Type.Optional(Type.Boolean()),
            ratingLimit: RatingLimitBody,
            addonSourceProfileId: AddonSourceBody,
            usesPrimaryAddons: Type.Optional(Type.Boolean()),
            avatarColor: Type.Optional(
              Type.Union([Type.String({ pattern: "^#[0-9A-Fa-f]{6}$" }), Type.Null()]),
            ),
            avatarUrl: Type.Optional(
              Type.Union([Type.String({ maxLength: 2048, pattern: "^https?://" }), Type.Null()]),
            ),
            homeRows: Type.Optional(HomeRowsBody),
            ...PinProofFields,
          },
          { minProperties: 1 },
        ),
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      const body = request.body as AddonLinkRequest &
        PinProof & {
          name?: string
          isKids?: boolean
          ratingLimit?: number | null
          avatarColor?: string | null
          avatarUrl?: string | null
          homeRows?: HomeRowSetting[]
        }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      const [existing] = await db.select().from(profiles).where(eq(profiles.id, profileId))
      const household = await loadHousehold(db, existing!.householdId)
      // A stricter limit also takes the PIN: the parental PIN leaves limited profiles open.
      // A PIN is checked even when nothing changes, because the app that sent it opens the profile.
      if (body.currentPin !== undefined && !household.parentalPinHash) {
        return reply.conflict(
          "The parental PIN was removed. Switch profiles or restart the app, then try again.",
        )
      }
      const changesLimit =
        (body.isKids !== undefined && body.isKids !== existing!.isKids) ||
        (body.ratingLimit !== undefined && body.ratingLimit !== existing!.ratingLimit)
      if (changesLimit || body.currentPin !== undefined) {
        await authorizeParent(db, user, household, body)
      }

      const profile = await db.transaction(async (tx) => {
        const [current] = await tx.select().from(profiles).where(eq(profiles.id, profileId))
        const link = await requestedAddonLink(tx, current!, body)
        if (link !== undefined) await setAddonLink(tx, current!, link)
        const [updated] = await tx
          .update(profiles)
          .set({
            ...(body.name !== undefined ? { name: body.name.trim() } : {}),
            ...(body.isKids !== undefined ? { isKids: body.isKids } : {}),
            ...(body.ratingLimit !== undefined ? { ratingLimit: body.ratingLimit } : {}),
            ...(body.avatarColor !== undefined ? { avatarColor: body.avatarColor } : {}),
            ...(body.avatarUrl !== undefined ? { avatarUrl: body.avatarUrl } : {}),
            ...(body.homeRows !== undefined ? { homeRows: body.homeRows } : {}),
            updatedAt: new Date(),
          })
          .where(eq(profiles.id, profileId))
          .returning()
        return updated!
      })
      return { profile: toProfileSummary(profile, household) }
    },
  )

  app.get(
    "/v1/profiles/:profileId/export",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        querystring: Type.Object({
          includeSecrets: Type.Optional(Type.Boolean()),
        }),
      },
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      const { includeSecrets = false } = request.query as { includeSecrets?: boolean }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()

      const [profile] = await db.select().from(profiles).where(eq(profiles.id, profileId)).limit(1)
      if (!profile) return reply.notFound()
      const [library, progress, addons] = await Promise.all([
        db.select().from(libraryItems).where(eq(libraryItems.profileId, profileId)),
        db.select().from(watchProgress).where(eq(watchProgress.profileId, profileId)),
        db
          .select()
          .from(addonInstallations)
          .where(eq(addonInstallations.profileId, profileId))
          .orderBy(asc(addonInstallations.position), asc(addonInstallations.createdAt)),
      ])
      const archive: PortableProfileData = {
        format: PORTABLE_DATA_FORMAT,
        version: PORTABLE_DATA_VERSION,
        exportedAt: new Date().toISOString(),
        profile: { name: profile.name, isKids: profile.isKids },
        library: library.map((item) => ({
          mediaType: item.mediaType as "movie" | "series",
          mediaId: item.mediaId,
          name: item.name,
          ...(item.poster ? { poster: item.poster } : {}),
          ...(item.background ? { background: item.background } : {}),
          ...(item.description ? { description: item.description } : {}),
          ...(item.releaseInfo ? { releaseInfo: item.releaseInfo } : {}),
          ...(item.runtime ? { runtime: item.runtime } : {}),
          createdAt: item.createdAt.toISOString(),
          updatedAt: item.updatedAt.toISOString(),
        })),
        progress: progress.map((item) => toProgressItem(item)),
        addons: addons.map((addon) => ({
          manifestId: addon.manifestId,
          ...(includeSecrets
            ? { manifestUrl: decryptSecret(addon.manifestUrlEncrypted, config.addonEncryptionKey) }
            : {}),
          manifest: addon.manifest,
          position: addon.position,
          enabled: addon.enabled,
        })),
        collections: profile.collections,
      }
      reply.header("content-disposition", `attachment; filename="conduit-${profileId}.json"`)
      reply.header("cache-control", "no-store")
      return archive
    },
  )

  app.post(
    "/v1/profiles/:profileId/import/preview",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        body: Type.Unknown(),
      },
      bodyLimit: MAX_IMPORT_BYTES,
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      try {
        return previewPortableData(validatePortableData(request.body))
      } catch (error) {
        return reply.badRequest(error instanceof Error ? error.message : "invalid import")
      }
    },
  )

  app.post(
    "/v1/profiles/:profileId/import",
    {
      schema: {
        params: Type.Object({ profileId: Type.String({ format: "uuid" }) }),
        body: Type.Object({
          mode: Type.Union([Type.Literal("merge"), Type.Literal("replace"), Type.Literal("additive")]),
          data: Type.Unknown(),
        }),
      },
      bodyLimit: MAX_IMPORT_BYTES + 1024,
    },
    async (request, reply) => {
      const user = await requireUser(request, reply, auth)
      if (!user) return
      const { profileId } = request.params as { profileId: string }
      if (!(await canAccessProfile(db, user.id, profileId))) return reply.forbidden()
      // merge upserts archive entries, replace clears the profile first, and
      // additive only fills gaps: existing titles and add-ons are kept, and
      // progress is updated only where the archive entry is newer.
      const body = request.body as { mode: "merge" | "replace" | "additive"; data: unknown }
      const additive = body.mode === "additive"
      let data: PortableProfileData
      try {
        data = validatePortableData(body.data)
      } catch (error) {
        return reply.badRequest(error instanceof Error ? error.message : "invalid import")
      }

      const added = await db.transaction(async (tx) => {
        const added = { library: 0, progress: 0, addons: 0 }
        const [household] = await tx
          .select({ parentalPinHash: households.parentalPinHash })
          .from(households)
          .innerJoin(profiles, eq(profiles.householdId, households.id))
          .where(eq(profiles.id, profileId))
        if (body.mode === "replace") {
          await tx.delete(addonInstallations).where(eq(addonInstallations.profileId, profileId))
          await tx.delete(watchProgress).where(eq(watchProgress.profileId, profileId))
          await tx
            .delete(progressCanonicalTitles)
            .where(eq(progressCanonicalTitles.profileId, profileId))
          await tx.delete(libraryItems).where(eq(libraryItems.profileId, profileId))
        }
        if (!additive) {
          await tx
            .update(profiles)
            .set({
              name: data.profile.name.trim(),
              // An archive holds no proof, so it can't change what a parental PIN guards.
              ...(household?.parentalPinHash ? {} : { isKids: data.profile.isKids }),
              updatedAt: new Date(),
            })
            .where(eq(profiles.id, profileId))
        }
        if (data.collections) {
          const [current] = await tx
            .select({ collections: profiles.collections })
            .from(profiles)
            .where(eq(profiles.id, profileId))
            .for("update")
          const saved = body.mode === "replace" ? [] : current!.collections
          const kept = new Set(additive ? saved.map(({ id }) => id) : [])
          const collections = data.collections
            .filter(({ id }) => !kept.has(id))
            .reduce(putCollection, saved)
          if (collections.length > MAX_COLLECTIONS) {
            throw app.httpErrors.badRequest(
              `A profile can have at most ${MAX_COLLECTIONS} collections`,
            )
          }
          await tx.update(profiles).set({ collections }).where(eq(profiles.id, profileId))
        }
        for (const item of data.library) {
          const values = {
            profileId,
            mediaType: item.mediaType,
            mediaId: item.mediaId,
            name: item.name.trim(),
            poster: item.poster,
            background: item.background,
            description: item.description,
            releaseInfo: item.releaseInfo,
            runtime: item.runtime,
            createdAt: new Date(item.createdAt),
            updatedAt: new Date(item.updatedAt),
          }
          const insert = tx.insert(libraryItems).values(values)
          const written = await (additive
            ? insert.onConflictDoNothing()
            : insert.onConflictDoUpdate({
                target: [libraryItems.profileId, libraryItems.mediaType, libraryItems.mediaId],
                set: values,
              })
          ).returning({ mediaId: libraryItems.mediaId })
          added.library += written.length
        }
        const importedCanonicalTitles = new Map<string, string>()
        for (const item of data.progress) {
          const titleKey = `${item.mediaType}\u0000${item.mediaId}`
          let canonicalTitleId = importedCanonicalTitles.get(titleKey)
          if (!canonicalTitleId) {
            const [alias] = await tx
              .select({ canonicalTitleId: progressTitleAliases.canonicalTitleId })
              .from(progressTitleAliases)
              .where(
                and(
                  eq(progressTitleAliases.profileId, profileId),
                  eq(progressTitleAliases.mediaType, item.mediaType),
                  eq(progressTitleAliases.alias, item.mediaId),
                ),
              )
              .limit(1)
            canonicalTitleId = alias?.canonicalTitleId
            if (!canonicalTitleId) {
              const [canonical] = await tx
                .insert(progressCanonicalTitles)
                .values({ profileId, mediaType: item.mediaType })
                .returning({ id: progressCanonicalTitles.id })
              if (!canonical) throw new Error("Unable to create imported progress identity")
              canonicalTitleId = canonical.id
              await tx.insert(progressTitleAliases).values({
                profileId,
                mediaType: item.mediaType,
                alias: item.mediaId,
                canonicalTitleId,
              })
            }
            importedCanonicalTitles.set(titleKey, canonicalTitleId)
          }
          const values = {
            profileId,
            videoId: item.videoId,
            canonicalTitleId,
            canonicalEpisodeKey:
              item.season === undefined && item.episode === undefined
                ? "movie"
                : `s${item.season ?? 0}:e${item.episode ?? 0}`,
            revision: 0,
            mediaType: item.mediaType,
            mediaId: item.mediaId,
            name: item.name.trim(),
            poster: item.poster,
            videoTitle: item.videoTitle,
            season: item.season,
            episode: item.episode,
            positionMs: item.positionMs,
            durationMs: item.durationMs,
            watched: item.watched,
            dismissed: item.dismissed ?? false,
            continueWatching:
              item.continueWatching ??
              (item.watched || item.positionMs >= CONTINUE_WATCHING_ENTRY_POSITION_MS),
            playbackSource: item.playbackSource,
            updatedAt: new Date(item.updatedAt),
          }
          const written = await tx
            .insert(watchProgress)
            .values(values)
            .onConflictDoUpdate({
              target: [watchProgress.profileId, watchProgress.videoId],
              set: values,
              ...(additive ? { setWhere: sql`${watchProgress.updatedAt} < excluded.updated_at` } : {}),
            })
            .returning({ videoId: watchProgress.videoId })
          added.progress += written.length
        }
        const existingAddons = additive
          ? await tx
              .select({ manifestId: addonInstallations.manifestId, position: addonInstallations.position })
              .from(addonInstallations)
              .where(eq(addonInstallations.profileId, profileId))
          : []
        const installedManifestIds = new Set(existingAddons.map((addon) => addon.manifestId))
        const nextPosition = Math.max(-1, ...existingAddons.map((addon) => addon.position)) + 1
        for (const addon of data.addons) {
          if (!addon.manifestUrl) continue
          // A differently configured copy of an installed add-on would duplicate its results.
          if (additive && installedManifestIds.has(addon.manifestId)) continue
          const url = normalizeManifestUrl(addon.manifestUrl)
          const values = {
            profileId,
            manifestId: addon.manifestId,
            manifestUrlEncrypted: encryptSecret(url, config.addonEncryptionKey),
            manifestUrlHash: stableSecretHash(url, config.addonEncryptionKey),
            manifest: addon.manifest,
            position: additive ? nextPosition + addon.position : addon.position,
            enabled: addon.enabled,
            updatedAt: new Date(),
          }
          const insert = tx.insert(addonInstallations).values(values)
          const written = await (additive
            ? insert.onConflictDoNothing()
            : insert.onConflictDoUpdate({
                target: [addonInstallations.profileId, addonInstallations.manifestUrlHash],
                set: values,
              })
          ).returning({ id: addonInstallations.id })
          added.addons += written.length
          installedManifestIds.add(addon.manifestId)
        }
        await tx.delete(progressEvents).where(eq(progressEvents.profileId, profileId))
        await tx
          .delete(progressAppliedOperations)
          .where(eq(progressAppliedOperations.profileId, profileId))
        await tx
          .insert(progressSyncState)
          .values({ profileId, revision: 0, generation: 2 })
          .onConflictDoUpdate({
            target: progressSyncState.profileId,
            set: { revision: 0, generation: sql`${progressSyncState.generation} + 1` },
          })
        return added
      })
      return { imported: previewPortableData(data), mode: body.mode, added }
    },
  )
}
