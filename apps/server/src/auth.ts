import { betterAuth } from "better-auth"
import { drizzleAdapter } from "better-auth/adapters/drizzle"
import { bearer, genericOAuth } from "better-auth/plugins"
import { DESKTOP_ORIGINS, type Config } from "./config.js"
import type { Database } from "./db/index.js"
import type { RuntimeAuthSettings } from "./instance-auth.js"
import * as schema from "./db/schema.js"

/**
 * How long a session lasts without use, shared by Better Auth and the desktop,
 * mobile and TV exchanges. Better Auth restores the full lifetime when a
 * session is used more than a day (its default `updateAge`) after the last
 * extension.
 */
export const SESSION_LIFETIME_MS = 90 * 24 * 60 * 60 * 1000

export function createAuth(
  db: Database,
  config: Config,
  settings: RuntimeAuthSettings,
  options: { hasExistingUsers: boolean } = { hasExistingUsers: true },
) {
  const allowImplicitFirstAccount = options.hasExistingUsers || config.bootstrapMode === "first-user"
  const plugins = [
    bearer(),
    ...(settings.oidc?.provider === "oidc"
      ? [
        genericOAuth({
          config: [
            {
              providerId: "conduit-oidc",
              discoveryUrl: settings.oidc.issuer,
              clientId: settings.oidc.clientId,
              clientSecret: settings.oidc.clientSecret,
              scopes: settings.oidc.scopes,
              pkce: true,
              disableImplicitSignUp: !settings.oidc.autoRegister || !allowImplicitFirstAccount,
            },
          ],
        }),
      ]
      : []),
  ]
  const socialProviders =
    settings.oidc?.provider === "google"
      ? {
          google: {
            clientId: settings.oidc.clientId,
            clientSecret: settings.oidc.clientSecret,
            scope: settings.oidc.scopes,
            disableDefaultScope: true,
            disableImplicitSignUp: !settings.oidc.autoRegister || !allowImplicitFirstAccount,
            prompt: "select_account" as const,
          },
        }
      : undefined
  return betterAuth({
    baseURL: config.authUrl,
    secret: config.authSecret,
    advanced: {
      ipAddress: {
        // The bundled reverse proxy overwrites this header. Do not trust a
        // user-supplied X-Forwarded-For chain for authentication throttling.
        ipAddressHeaders: ["x-real-ip"],
      },
    },
    rateLimit: {
      enabled: true,
      window: 60,
      max: 100,
      customRules: {
        "/sign-in/email": { window: 10, max: 5 },
        "/sign-up/email": { window: 60, max: 5 },
        "/change-password": { window: 60, max: 5 },
      },
    },
    trustedOrigins: [config.webOrigin, ...DESKTOP_ORIGINS],
    database: drizzleAdapter(db, {
      provider: "pg",
      schema: {
        user: schema.users,
        session: schema.sessions,
        account: schema.accounts,
        verification: schema.verifications,
      },
    }),
    session: {
      expiresIn: SESSION_LIFETIME_MS / 1000,
    },
    emailAndPassword: {
      enabled: true,
    },
    account: {
      encryptOAuthTokens: true,
      accountLinking: {
        enabled: true,
        trustedProviders: ["google"],
        allowDifferentEmails: false,
        // Local accounts cannot verify email without an email delivery service.
        // Google is explicitly trusted above and verifies the matching address.
        requireLocalEmailVerified: false,
        updateUserInfoOnLink: false,
      },
    },
    user: {
      additionalFields: {
        role: {
          type: "string",
          required: false,
          defaultValue: "member",
          input: false,
        },
      },
    },
    databaseHooks: {
      user: {
        create: {
          before: async (user) => {
            const existing = await db.select({ id: schema.users.id }).from(schema.users).limit(1)
            return {
              data: {
                ...user,
                // Better Auth requires a name, but Conduit deliberately does not collect one.
                name: user.id ? `Account ${user.id.slice(0, 8)}` : "Conduit account",
                role: existing.length > 0 ? "member" : "owner",
              },
            }
          },
        },
      },
    },
    socialProviders,
    plugins,
  })
}

export type Auth = ReturnType<typeof createAuth>
