import {
  boolean,
  bigint,
  check,
  index,
  integer,
  jsonb,
  pgTable,
  primaryKey,
  text,
  timestamp,
  uniqueIndex,
  uuid,
  type AnyPgColumn,
} from "drizzle-orm/pg-core"
import { sql } from "drizzle-orm"
import type { PlaybackSource } from "../playback-source.js"

export const users = pgTable(
  "user",
  {
    id: text("id").primaryKey(),
    name: text("name").notNull(),
    email: text("email").notNull().unique(),
    role: text("role").notNull().default("member"),
    emailVerified: boolean("email_verified").notNull().default(false),
    image: text("image"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("single_instance_owner_idx")
      .on(table.role)
      .where(sql`${table.role} = 'owner'`),
  ],
)

export const instanceSettings = pgTable("instance_setting", {
  id: text("id").primaryKey().default("default"),
  registrationMode: text("registration_mode").notNull().default("closed"),
  oauthProvider: text("oauth_provider").notNull().default("google"),
  oidcEnabled: boolean("oidc_enabled").notNull().default(false),
  oidcIssuer: text("oidc_issuer"),
  oidcClientId: text("oidc_client_id"),
  oidcClientSecretEncrypted: text("oidc_client_secret_encrypted"),
  oidcDisplayName: text("oidc_display_name").notNull().default("Single sign-on"),
  oidcScopes: text("oidc_scopes").notNull().default("openid email"),
  oidcAutoRegister: boolean("oidc_auto_register").notNull().default(false),
  updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
})

export const recoveryCodes = pgTable(
  "recovery_code",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    codeHash: text("code_hash").notNull().unique(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    usedAt: timestamp("used_at", { withTimezone: true }),
  },
  (table) => [index("recovery_code_user_idx").on(table.userId)],
)

export const adminRecoveryTokens = pgTable(
  "admin_recovery_token",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    tokenHash: text("token_hash").notNull().unique(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    usedAt: timestamp("used_at", { withTimezone: true }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("admin_recovery_token_user_idx").on(table.userId)],
)

export const desktopAuthRequests = pgTable(
  "desktop_auth_request",
  {
    id: text("id").primaryKey(),
    callbackUrl: text("callback_url").notNull(),
    codeChallenge: text("code_challenge").notNull(),
    codeHash: text("code_hash"),
    userId: text("user_id").references(() => users.id, { onDelete: "cascade" }),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    usedAt: timestamp("used_at", { withTimezone: true }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    index("desktop_auth_request_expiry_idx").on(table.expiresAt),
    index("desktop_auth_request_user_idx").on(table.userId),
  ],
)

export const sessions = pgTable(
  "session",
  {
    id: text("id").primaryKey(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    token: text("token").notNull().unique(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
    ipAddress: text("ip_address"),
    userAgent: text("user_agent"),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
  },
  (table) => [index("session_user_id_idx").on(table.userId)],
)

export const accounts = pgTable(
  "account",
  {
    id: text("id").primaryKey(),
    accountId: text("account_id").notNull(),
    providerId: text("provider_id").notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    accessToken: text("access_token"),
    refreshToken: text("refresh_token"),
    idToken: text("id_token"),
    accessTokenExpiresAt: timestamp("access_token_expires_at", {
      withTimezone: true,
    }),
    refreshTokenExpiresAt: timestamp("refresh_token_expires_at", {
      withTimezone: true,
    }),
    scope: text("scope"),
    password: text("password"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    index("account_user_id_idx").on(table.userId),
    uniqueIndex("account_provider_identity_idx").on(table.providerId, table.accountId),
  ],
)

export const verifications = pgTable(
  "verification",
  {
    id: text("id").primaryKey(),
    identifier: text("identifier").notNull(),
    value: text("value").notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).defaultNow(),
  },
  (table) => [index("verification_identifier_idx").on(table.identifier)],
)

export const rateLimitEntries = pgTable(
  "rate_limit_entry",
  {
    key: text("key").primaryKey(),
    count: integer("count").notNull().default(0),
    resetAt: timestamp("reset_at", { withTimezone: true }).notNull(),
  },
  (table) => [index("rate_limit_entry_reset_idx").on(table.resetAt)],
)

/** What TMDB answered, shared by everyone on the server. Its terms allow at most six months. */
export const tmdbCache = pgTable(
  "tmdb_cache",
  {
    key: text("key").primaryKey(),
    value: jsonb("value").$type<object>().notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
  },
  (table) => [index("tmdb_cache_expiry_idx").on(table.expiresAt)],
)

export const households = pgTable("household", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull(),
  /** Opens every profile, and guards which ones are for kids. Never sent to clients. */
  parentalPinHash: text("parental_pin_hash"),
  parentalPinUpdatedAt: timestamp("parental_pin_updated_at", { withTimezone: true }),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
})

export const householdMembers = pgTable(
  "household_member",
  {
    householdId: uuid("household_id")
      .notNull()
      .references(() => households.id, { onDelete: "cascade" }),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    role: text("role").notNull().default("member"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.householdId, table.userId] }),
    index("household_member_user_idx").on(table.userId),
  ],
)

/** A profile's saved choice for one home catalog row. Array order is display order. */
export interface HomeRowSetting {
  key: string
  enabled: boolean
  title?: string
}

/** A named list a profile puts together. Sources are add-on catalogs and single titles. */
export interface MediaCollection {
  id: string
  name: string
  sources: Array<
    | { kind: "catalog"; addon: string; type: string; id: string; genre?: string }
    | { kind: "title"; type: string; id: string; name: string; poster?: string }
    /** A list on TMDB. The type is "franchise", "person", or "network". */
    | { kind: "tmdb"; type: string; id: string; name: string }
  >
}

export const profiles = pgTable(
  "profile",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    householdId: uuid("household_id")
      .notNull()
      .references(() => households.id, { onDelete: "cascade" }),
    name: text("name").notNull(),
    isKids: boolean("is_kids").notNull().default(false),
    /** The profile whose add-ons this one uses, or null when it has its own. */
    addonSourceProfileId: uuid("addon_source_profile_id").references(
      (): AnyPgColumn => profiles.id,
      { onDelete: "set null" },
    ),
    /** Written but never read, so a server rolled back past addon_source_profile_id keeps its links. */
    usesPrimaryAddons: boolean("uses_primary_addons").notNull().default(false),
    avatarColor: text("avatar_color"),
    avatarUrl: text("avatar_url"),
    homeRows: jsonb("home_rows").$type<HomeRowSetting[]>().notNull().default([]),
    collections: jsonb("collections").$type<MediaCollection[]>().notNull().default([]),
    /** The oldest age a title may be rated for. Null follows the kids setting. */
    ratingLimit: integer("rating_limit"),
    /** Never sent to clients. */
    pinHash: text("pin_hash"),
    pinUpdatedAt: timestamp("pin_updated_at", { withTimezone: true }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("profile_household_idx").on(table.householdId)],
)

export const addonInstallations = pgTable(
  "addon_installation",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    manifestId: text("manifest_id").notNull(),
    manifestUrlEncrypted: text("manifest_url_encrypted").notNull(),
    manifestUrlHash: text("manifest_url_hash").notNull(),
    manifest: jsonb("manifest").$type<Record<string, unknown>>().notNull(),
    position: integer("position").notNull().default(0),
    enabled: boolean("enabled").notNull().default(true),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("addon_profile_url_idx").on(table.profileId, table.manifestUrlHash),
    index("addon_profile_position_idx").on(table.profileId, table.position),
  ],
)

export const watchProgress = pgTable(
  "watch_progress",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    videoId: text("video_id").notNull(),
    canonicalTitleId: uuid("canonical_title_id"),
    canonicalEpisodeKey: text("canonical_episode_key"),
    revision: bigint("revision", { mode: "number" }).notNull().default(0),
    mediaType: text("media_type").notNull(),
    mediaId: text("media_id").notNull(),
    name: text("name").notNull(),
    poster: text("poster"),
    videoTitle: text("video_title"),
    season: integer("season"),
    episode: integer("episode"),
    positionMs: integer("position_ms").notNull().default(0),
    durationMs: integer("duration_ms").notNull().default(0),
    watched: boolean("watched").notNull().default(false),
    dismissed: boolean("dismissed").notNull().default(false),
    continueWatching: boolean("continue_watching").notNull().default(false),
    playbackSource: jsonb("playback_source").$type<PlaybackSource>(),
    checkpointSessionId: text("checkpoint_session_id"),
    checkpointSequence: integer("checkpoint_sequence"),
    checkpointUpdatedAt: timestamp("checkpoint_updated_at", { withTimezone: true }),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.videoId] }),
    index("watch_progress_updated_idx").on(table.profileId, table.updatedAt),
    uniqueIndex("watch_progress_canonical_episode_idx")
      .on(table.profileId, table.canonicalTitleId, table.canonicalEpisodeKey)
      .where(
        sql`${table.canonicalTitleId} is not null and ${table.canonicalEpisodeKey} is not null`,
      ),
  ],
)

export const progressSyncState = pgTable("progress_sync_state", {
  profileId: uuid("profile_id")
    .primaryKey()
    .references(() => profiles.id, { onDelete: "cascade" }),
  revision: bigint("revision", { mode: "number" }).notNull().default(0),
  generation: integer("generation").notNull().default(1),
})

export const progressCanonicalTitles = pgTable("progress_canonical_title", {
  id: uuid("id").primaryKey().defaultRandom(),
  profileId: uuid("profile_id")
    .notNull()
    .references(() => profiles.id, { onDelete: "cascade" }),
  mediaType: text("media_type").notNull(),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
})

export const progressTitleAliases = pgTable(
  "progress_title_alias",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    mediaType: text("media_type").notNull(),
    alias: text("alias").notNull(),
    canonicalTitleId: uuid("canonical_title_id")
      .notNull()
      .references(() => progressCanonicalTitles.id, { onDelete: "cascade" }),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.mediaType, table.alias] }),
    index("progress_title_alias_canonical_idx").on(table.profileId, table.canonicalTitleId),
  ],
)

export const progressTitleDismissals = pgTable(
  "progress_title_dismissal",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    canonicalTitleId: uuid("canonical_title_id")
      .notNull()
      .references(() => progressCanonicalTitles.id, { onDelete: "cascade" }),
    dismissed: boolean("dismissed").notNull(),
    revision: bigint("revision", { mode: "number" }).notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [primaryKey({ columns: [table.profileId, table.canonicalTitleId] })],
)

export const progressEvents = pgTable(
  "progress_event",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    revision: bigint("revision", { mode: "number" }).notNull(),
    generation: integer("generation").notNull(),
    operationId: uuid("operation_id").notNull(),
    type: text("type").notNull(),
    payload: jsonb("payload").$type<Record<string, unknown>>().notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.revision] }),
    uniqueIndex("progress_event_operation_idx").on(table.profileId, table.operationId),
  ],
)

export const progressAppliedOperations = pgTable(
  "progress_applied_operation",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    operationId: uuid("operation_id").notNull(),
    revision: bigint("revision", { mode: "number" }).notNull(),
    generation: integer("generation").notNull(),
    result: jsonb("result").$type<Record<string, unknown>>().notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.operationId] }),
    index("progress_applied_operation_revision_idx").on(table.profileId, table.revision),
  ],
)

export const playbackQueueItems = pgTable(
  "playback_queue_item",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    mediaType: text("media_type").notNull(),
    mediaId: text("media_id").notNull(),
    videoId: text("video_id").notNull(),
    name: text("name").notNull(),
    poster: text("poster"),
    artwork: text("artwork"),
    videoTitle: text("video_title"),
    season: integer("season"),
    episode: integer("episode"),
    position: integer("position").notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("playback_queue_profile_item_idx").on(
      table.profileId,
      table.mediaType,
      table.mediaId,
      table.videoId,
    ),
    index("playback_queue_profile_position_idx").on(table.profileId, table.position),
    check("playback_queue_media_type_check", sql`${table.mediaType} in ('movie', 'series')`),
  ],
)

export const libraryItems = pgTable(
  "library_item",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    mediaType: text("media_type").notNull(),
    mediaId: text("media_id").notNull(),
    name: text("name").notNull(),
    poster: text("poster"),
    background: text("background"),
    description: text("description"),
    releaseInfo: text("release_info"),
    runtime: text("runtime"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.mediaType, table.mediaId] }),
    check("library_item_media_type_check", sql`${table.mediaType} in ('movie', 'series')`),
    index("library_item_profile_created_idx").on(table.profileId, table.createdAt),
  ],
)

export type IntegrationProviderId = "trakt" | "simkl" | "mdblist"

/** One connected tracking service per profile. Credentials are an encrypted JSON blob. */
export const integrationConnections = pgTable(
  "integration_connection",
  {
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    provider: text("provider").$type<IntegrationProviderId>().notNull(),
    accountName: text("account_name").notNull(),
    credentialsEncrypted: text("credentials_encrypted").notNull(),
    /** Provider activity marker from the last successful pull. */
    syncCursor: text("sync_cursor"),
    lastSyncedAt: timestamp("last_synced_at", { withTimezone: true }),
    lastError: text("last_error"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.profileId, table.provider] }),
    check(
      "integration_connection_provider_check",
      sql`${table.provider} in ('trakt', 'simkl', 'mdblist')`,
    ),
  ],
)

export type WatchPartyMode = "private" | "shared"
export type WatchPartyStatus = "active" | "ended"
export type WatchPartyMemberRole = "host" | "guest"

export interface WatchPartyMedia {
  type: "movie" | "series"
  mediaId: string
  videoId: string
  title: string
  poster?: string
  videoTitle?: string
  season?: number
  episode?: number
}

export const watchParties = pgTable(
  "watch_party",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    hostUserId: text("host_user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    hostProfileId: uuid("host_profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    mode: text("mode").$type<WatchPartyMode>().notNull(),
    status: text("status").$type<WatchPartyStatus>().notNull().default("active"),
    media: jsonb("media").$type<WatchPartyMedia>(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
    endedAt: timestamp("ended_at", { withTimezone: true }),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
  },
  (table) => [
    index("watch_party_host_idx").on(table.hostUserId),
    index("watch_party_status_expiry_idx").on(table.status, table.expiresAt),
  ],
)

export const watchPartyMembers = pgTable(
  "watch_party_member",
  {
    partyId: uuid("party_id")
      .notNull()
      .references(() => watchParties.id, { onDelete: "cascade" }),
    userId: text("user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    profileId: uuid("profile_id")
      .notNull()
      .references(() => profiles.id, { onDelete: "cascade" }),
    role: text("role").$type<WatchPartyMemberRole>().notNull(),
    joinedAt: timestamp("joined_at", { withTimezone: true }).notNull().defaultNow(),
    lastSeenAt: timestamp("last_seen_at", { withTimezone: true }).notNull().defaultNow(),
    leftAt: timestamp("left_at", { withTimezone: true }),
  },
  (table) => [
    primaryKey({ columns: [table.partyId, table.profileId] }),
    index("watch_party_member_user_idx").on(table.userId),
    index("watch_party_member_party_idx").on(table.partyId, table.leftAt),
  ],
)

export const watchPartyInvites = pgTable(
  "watch_party_invite",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    partyId: uuid("party_id")
      .notNull()
      .references(() => watchParties.id, { onDelete: "cascade" }),
    createdByUserId: text("created_by_user_id")
      .notNull()
      .references(() => users.id, { onDelete: "cascade" }),
    tokenHash: text("token_hash").notNull().unique(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    revokedAt: timestamp("revoked_at", { withTimezone: true }),
    consumedAt: timestamp("consumed_at", { withTimezone: true }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    index("watch_party_invite_party_idx").on(table.partyId),
    index("watch_party_invite_expiry_idx").on(table.expiresAt),
  ],
)
