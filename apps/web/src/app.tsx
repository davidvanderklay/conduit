import { API_LEVEL } from "@conduit/updates"
import { useUpdates } from "./lib/updates"
import { UpdatesView } from "./components/updates-view"
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from "react"
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { ArrowLeft, Check, Film, Globe2, Search, Server, Shield, X, ChevronRight } from "lucide-react"
import {
  api,
  type Bootstrap,
  type InstalledAddon,
  type Profile,
  type QueueItem,
  type WatchProgress,
} from "./lib/api"
import { API_URL, DESKTOP_SESSION_TOKEN, authClient } from "./lib/auth"
import {
  DEFAULT_SERVER_URL,
  isDefaultServer,
  saveServerUrl,
  serverDisplayName,
  testConduitServer,
} from "./lib/server"
import { loadCatalog, type CatalogItem } from "./lib/core"
import { clearUnlocked, isLocked, markUnlocked, useUnlocked } from "./lib/profile-lock"
import { RatingLimitContext, catalogTitle, useAllowedTitles } from "./lib/ratings"
import { readLastProfileId, rememberLastProfileId } from "./lib/profile-preference"
import {
  posterCaptionButtonClass,
  posterCaptionClass,
  posterColumnsForWidth,
  posterCoverClass,
  posterTitleClass,
} from "./lib/poster-layout"
import { collectionFor, loadCollection, withCollections } from "./lib/collections"
import { heroTitle } from "./lib/home-hero"
import { trailerOf } from "./lib/trailers"
import { arrangeHomeRows, type HomeRow } from "./lib/home-rows"
import { ProfileLockScreen } from "./components/profile-lock-screen"
import { ProfileSwitcher } from "./components/profile-switcher"
import { Button } from "./components/ui/button"
import { Card } from "./components/ui/card"
import { Input } from "./components/ui/input"
import { MediaDetails, type MetadataBrowseTarget } from "./components/media-details"
import { SearchView } from "./components/search-view"
import { AppSidebar, type AppSection } from "./components/app-sidebar"
import { AddonsView } from "./components/addons-view"
import { newProfileAddonFields } from "./lib/addon-sharing"
import { SettingsView, type SettingsPage } from "./components/settings-view"
import { LibraryView } from "./components/library-view"
import { CalendarView } from "./components/calendar-view"
import { PosterRating } from "./components/poster-rating"
import { PosterWatchStatus, PosterWatchStatusProvider } from "./components/poster-watch-status"
import { ContinueWatching, ContinueWatchingView, NO_PROGRESS, progressTitle, useProgressList } from "./components/progress-view"
import { RatingGate, RatingLimitNotice } from "./components/rating-limit"
import { applyPreferences, readPreferences } from "./lib/preferences"
import { isDesktop } from "./lib/desktop"
import {
  beginDesktopAuthCallback,
  clearDesktopSessionToken,
  createPkcePair,
  openInSystemBrowser,
  saveDesktopSessionToken,
} from "./lib/desktop-auth"
import { DiscoverView, type DiscoverSelection } from "./components/discover-view"
import { VirtualVerticalList } from "./components/virtual-vertical-list"
import { FullscreenToggle } from "./components/fullscreen-toggle"
import { AddToCollectionProvider } from "./components/add-to-collection"
import { HomeHero } from "./components/home-hero"
import { TrailerPreview } from "./components/trailer-preview"
import { BrowsePosterMenu } from "./components/browse-poster-menu"
import { QueueDrawer, QueueIcon, QueueNotice } from "./components/queue"
import { useQueueControls } from "./lib/use-queue"
import { ConduitMark } from "./components/conduit-mark"
import { clearLegacyProgressOutbox, clearProgressOutbox, flushProgressOutbox } from "./lib/progress"
import {
  createWatchPartySession,
  WatchPartyButton,
  WatchPartyDialog,
} from "./components/watch-party-dialog"
import { WatchPartySession, type WatchPartyMedia, type WatchPartySummary } from "./lib/watch-party"
import { joinWatchParty } from "./lib/watch-party-api"
import type { WatchPartySessionResponse } from "./lib/watch-party-api"
import { pageClassName } from "./components/ui/page"
import { useMediaQuery } from "./lib/use-media-query"
import { cn } from "./lib/utils"

export function App() {
  const session = authClient.useSession()
  useLayoutEffect(() => applyPreferences(readPreferences()), [])
  useEffect(() => {
    if (!session.isPending && !session.error && DESKTOP_SESSION_TOKEN && !session.data?.user) {
      clearDesktopSessionToken()
      window.location.reload()
    }
  }, [session.data?.user, session.error, session.isPending])

  if (session.isPending && !isDesktop()) {
    return <CenteredMessage>Starting conduit…</CenteredMessage>
  }
  if (window.location.pathname === "/recover/admin") {
    return <AdminRecoveryScreen />
  }
  if (!session.data?.user) {
    return <AuthScreen />
  }
  if (window.sessionStorage.getItem("conduit:recovery-setup") === "pending") {
    return <RecoverySetup />
  }
  if (window.location.pathname === "/admin") {
    return <AdminScreen />
  }
  return (
    <AuthenticatedApp
      userId={session.data.user.id}
      userName={session.data.user.email}
      isOwner={(session.data.user as typeof session.data.user & { role?: string }).role === "owner"}
    />
  )
}

function AuthScreen() {
  const queryClient = useQueryClient()
  const [mode, setMode] = useState<"sign-in" | "register">("sign-in")
  const [selectingServer, setSelectingServer] = useState(false)
  const [error, setError] = useState("")
  const [pending, setPending] = useState(false)
  const [oauthPending, setOauthPending] = useState(false)
  const [recoveryCodes, setRecoveryCodes] = useState<string[]>([])
  const [recovering, setRecovering] = useState(false)
  const authConfig = useQuery({
    queryKey: ["auth-config"],
    queryFn: () =>
      api<{
        needsOwner: boolean
        localRegistration: boolean
        bootstrapMode: "setup-token" | "first-user" | "manual"
        oidc: { enabled: boolean; provider?: "google" | "oidc"; displayName?: string }
      }>("/v1/auth/config"),
  })

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!authConfig.isSuccess) return
    setPending(true)
    setError("")
    const data = new FormData(event.currentTarget)
    const email = String(data.get("email"))
    const password = String(data.get("password"))
    const bootstrapToken = String(data.get("bootstrapToken") ?? "")
    if (mode === "register") {
      window.sessionStorage.setItem("conduit:recovery-setup", "pending")
    }
    const result =
      mode === "register"
        ? await authClient.signUp.email({
            email,
            password,
            name: "conduit account",
            fetchOptions: bootstrapToken
              ? { headers: { "x-conduit-bootstrap-token": bootstrapToken } }
              : undefined,
          })
        : await authClient.signIn.email({ email, password })
    setPending(false)
    if (result.error) {
      if (mode === "register") window.sessionStorage.removeItem("conduit:recovery-setup")
      setError(result.error.message ?? "Authentication failed")
    } else {
      // Never let data cached by a previous session cross an account boundary.
      queryClient.clear()
      if (mode === "register") {
        try {
          const recovery = await api<{ codes: string[] }>("/v1/auth/recovery-codes", {
            method: "POST",
          })
          setRecoveryCodes(recovery.codes)
        } catch {
          // Account creation succeeded; codes can be regenerated later.
        }
      }
    }
  }

  async function signInWithOAuth() {
    if (!authConfig.data?.oidc.enabled) return
    setError("")
    if (!isDesktop()) {
      const callbackURL = `${window.location.origin}/`
      if (authConfig.data.oidc.provider === "google") {
        await authClient.signIn.social({
          provider: "google",
          callbackURL,
          errorCallbackURL: callbackURL,
          newUserCallbackURL: callbackURL,
        })
      } else {
        await authClient.signIn.social({
          provider: "conduit-oidc",
          callbackURL,
          errorCallbackURL: callbackURL,
          newUserCallbackURL: callbackURL,
        })
      }
      return
    }

    setOauthPending(true)
    let cancelCallback: (() => void) | undefined
    try {
      const callbackListener = await beginDesktopAuthCallback()
      const { callbackUrl, result: callbackResult } = callbackListener
      cancelCallback = callbackListener.cancel
      const pkce = await createPkcePair()
      const handoff = await api<{ requestId: string }>("/v1/auth/desktop/start", {
        method: "POST",
        body: JSON.stringify({ callbackUrl, codeChallenge: pkce.challenge }),
      })
      const authorizationUrl = `${API_URL}/v1/auth/desktop/authorize?request=${encodeURIComponent(handoff.requestId)}`
      await openInSystemBrowser(authorizationUrl)
      const callback = await callbackResult
      const callbackError = callback.searchParams.get("error")
      if (callbackError) throw new Error(`OAuth sign-in failed: ${callbackError}`)
      const requestId = callback.searchParams.get("request")
      const code = callback.searchParams.get("code")
      if (requestId !== handoff.requestId || !code) {
        throw new Error("The desktop authentication response did not match this sign-in attempt.")
      }
      const exchange = await api<{ token: string; expiresAt: string }>(
        "/v1/auth/desktop/exchange",
        {
          method: "POST",
          body: JSON.stringify({ requestId, code, verifier: pkce.verifier }),
        },
      )
      saveDesktopSessionToken(API_URL, exchange.token, exchange.expiresAt)
      queryClient.clear()
      window.location.reload()
    } catch (cause) {
      cancelCallback?.()
      setError(`Desktop OAuth sign-in failed: ${errorDescription(cause)}`)
      setOauthPending(false)
    }
  }

  const oauthEnabled = !recovering && recoveryCodes.length === 0 && authConfig.data?.oidc.enabled
  const switchModeLabel = authConfig.data?.needsOwner
    ? "Set up this instance"
    : "Create a local account"

  return (
    <main className="relative grid min-h-screen place-items-center overflow-hidden px-5 py-10">
      <div className="pointer-events-none absolute inset-0">
        <div className="absolute left-1/2 top-[-18rem] h-[34rem] w-[34rem] -translate-x-1/2 rounded-full bg-amber-400/[0.07] blur-3xl" />
        <div className="absolute inset-0 opacity-[0.025] [background-image:linear-gradient(rgba(255,255,255,.7)_1px,transparent_1px),linear-gradient(90deg,rgba(255,255,255,.7)_1px,transparent_1px)] [background-size:64px_64px]" />
      </div>
      <div className="relative w-full max-w-[27rem]">
        <a href="/" className="mb-8 flex items-center justify-center gap-2.5">
          <ConduitMark className="size-10 drop-shadow-lg" />
          <span className="font-display text-xl font-semibold tracking-tight">conduit</span>
        </a>
        <Card className="overflow-hidden border-zinc-800/90 bg-zinc-900/90 shadow-2xl shadow-black/40 backdrop-blur-xl">
          <div className="p-6 sm:p-8">
            <div className="mb-7 text-center">
              <h1 className="font-display text-2xl font-semibold tracking-tight">
                {recovering
                  ? "Recover your account"
                  : mode === "register"
                    ? authConfig.data?.needsOwner
                      ? "Set up conduit"
                      : "Create your account"
                    : "Welcome back"}
              </h1>
              <p className="mt-2 text-sm leading-6 text-zinc-400">
                {recovering
                  ? "Enter one of the recovery codes you saved."
                  : mode === "register"
                    ? "Create a private account for this conduit instance."
                    : "Sign in to continue to your household."}
              </p>
            </div>
            {recoveryCodes.length > 0 ? (
              <RecoveryCodes
                codes={recoveryCodes}
                onContinue={() => {
                  window.sessionStorage.removeItem("conduit:recovery-setup")
                  window.location.reload()
                }}
              />
            ) : recovering ? (
              <form
                className="space-y-5"
                onSubmit={async (event) => {
                  event.preventDefault()
                  if (!authConfig.isSuccess) return
                  setPending(true)
                  setError("")
                  const data = new FormData(event.currentTarget)
                  try {
                    await api("/v1/auth/recover", {
                      method: "POST",
                      body: JSON.stringify({
                        email: String(data.get("email")),
                        code: String(data.get("code")),
                        password: String(data.get("password")),
                      }),
                    })
                    setRecovering(false)
                    setError("Password reset. You can sign in now.")
                  } catch (cause) {
                    setError(cause instanceof Error ? cause.message : "Recovery failed")
                  } finally {
                    setPending(false)
                  }
                }}
              >
                <AuthField id="recovery-email" label="Email address">
                  <Input
                    id="recovery-email"
                    name="email"
                    type="email"
                    autoComplete="email"
                    placeholder="you@example.com"
                    disabled={!authConfig.isSuccess || pending}
                    required
                  />
                </AuthField>
                <AuthField id="recovery-code" label="Recovery code">
                  <Input
                    id="recovery-code"
                    name="code"
                    autoComplete="one-time-code"
                    placeholder="XXXX-XXXX-XXXX-XXXX"
                    disabled={!authConfig.isSuccess || pending}
                    required
                  />
                </AuthField>
                <AuthField id="recovery-password" label="New password">
                  <Input
                    id="recovery-password"
                    name="password"
                    type="password"
                    autoComplete="new-password"
                    placeholder="At least 8 characters"
                    disabled={!authConfig.isSuccess || pending}
                    minLength={8}
                    required
                  />
                </AuthField>
                {error && <AuthMessage message={error} />}
                <Button className="h-11 w-full" disabled={pending || !authConfig.isSuccess}>
                  {pending ? "Resetting…" : "Reset password"}
                </Button>
                <button
                  type="button"
                  className="w-full text-sm font-medium text-zinc-400 transition hover:text-white"
                  onClick={() => {
                    setRecovering(false)
                    setError("")
                  }}
                >
                  Back to sign in
                </button>
              </form>
            ) : (
              <>
                {oauthEnabled && (
                  <>
                    <Button
                      className="h-11 w-full border border-zinc-700 bg-white text-zinc-900 hover:bg-zinc-100"
                      variant="secondary"
                      disabled={oauthPending || !authConfig.isSuccess}
                      onClick={() => void signInWithOAuth()}
                    >
                      {authConfig.data!.oidc.provider === "google" && <GoogleMark />}
                      {oauthPending
                        ? "Finish signing in in your browser…"
                        : authConfig.data!.oidc.displayName}
                    </Button>
                    <div className="my-6 flex items-center gap-3">
                      <div className="h-px flex-1 bg-zinc-800" />
                      <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-zinc-500">
                        or continue with email
                      </span>
                      <div className="h-px flex-1 bg-zinc-800" />
                    </div>
                  </>
                )}
                <form className="space-y-5" onSubmit={submit}>
                  <AuthField id="auth-email" label="Email address">
                    <Input
                      id="auth-email"
                      name="email"
                      type="email"
                      autoComplete="email"
                      placeholder="you@example.com"
                      disabled={!authConfig.isSuccess || pending}
                      required
                    />
                  </AuthField>
                  <AuthField id="auth-password" label="Password">
                    <Input
                      id="auth-password"
                      name="password"
                      type="password"
                      autoComplete={mode === "register" ? "new-password" : "current-password"}
                      placeholder={
                        mode === "register" ? "At least 8 characters" : "Enter your password"
                      }
                      disabled={!authConfig.isSuccess || pending}
                      minLength={8}
                      required
                    />
                    {mode === "sign-in" && (
                      <div className="mt-2 flex justify-end text-xs">
                        {authConfig.isSuccess && (
                          <button
                            type="button"
                            className="font-medium text-zinc-400 transition hover:text-amber-300"
                            onClick={() => {
                              setRecovering(true)
                              setError("")
                            }}
                          >
                            Use recovery code
                          </button>
                        )}
                      </div>
                    )}
                  </AuthField>
                  {mode === "register" &&
                    authConfig.data?.bootstrapMode === "setup-token" &&
                    authConfig.data.needsOwner && (
                      <AuthField id="auth-bootstrap-token" label="Setup token">
                        <Input
                          id="auth-bootstrap-token"
                          name="bootstrapToken"
                          type="password"
                          autoComplete="one-time-code"
                          placeholder="Enter the token from the server operator"
                          disabled={!authConfig.isSuccess || pending}
                          required
                        />
                      </AuthField>
                    )}
                  {mode === "register" && (
                    <p className="rounded-lg border border-zinc-800 bg-zinc-950/60 px-3 py-2.5 text-xs leading-5 text-zinc-400">
                      No personal name required. Profiles remain separate from your account.
                    </p>
                  )}
                  {error && (
                    <AuthMessage message={error} success={error.startsWith("Password reset")} />
                  )}
                  <Button className="h-11 w-full" disabled={pending || !authConfig.isSuccess}>
                    {pending ? "Working…" : mode === "register" ? "Create account" : "Sign in"}
                  </Button>
                </form>
              </>
            )}
          </div>
          {authConfig.isPending && (
            <div
              className="flex items-center justify-center gap-2 border-t border-zinc-800/80 bg-zinc-950/40 px-6 py-3 text-xs text-warning-300"
              role="status"
            >
              <span className="size-1.5 rounded-full bg-warning-400" />
              Waking server…
            </div>
          )}
          {authConfig.isError && (
            <div
              className="flex flex-col items-center gap-1 border-t border-red-950/80 bg-red-950/20 px-6 py-3 text-center text-xs text-red-300"
              role="alert"
            >
              <span>
                {authConfig.error instanceof Error
                  ? authConfig.error.message
                  : "Could not reach the server."}
              </span>
              <Button
                className="h-auto px-2 py-1 text-xs text-amber-300 hover:bg-red-950/40 hover:text-amber-200"
                variant="ghost"
                size="sm"
                onClick={() => void authConfig.refetch()}
              >
                Retry
              </Button>
            </div>
          )}
          {authConfig.data?.needsOwner && authConfig.data.bootstrapMode === "manual" && (
            <p className="border-t border-zinc-800/80 bg-zinc-950/40 px-6 py-4 text-center text-sm text-zinc-400">
              The server operator must create the first owner with{" "}
              <code className="text-zinc-300">conduit admin create-owner</code>.
            </p>
          )}
          {recoveryCodes.length === 0 && !recovering && authConfig.data?.localRegistration && (
            <div className="border-t border-zinc-800/80 bg-zinc-950/40 px-6 py-4 text-center text-sm text-zinc-400">
              {mode === "register" ? "Already have an account?" : "New to this instance?"}{" "}
              <button
                className="font-medium text-zinc-200 transition hover:text-amber-300"
                onClick={() => {
                  setMode((value) => (value === "register" ? "sign-in" : "register"))
                  setError("")
                }}
              >
                {mode === "register" ? "Sign in" : switchModeLabel}
              </button>
            </div>
          )}
        </Card>
        {readWatchPartyInviteToken() && (
          <a
            className="mt-4 block text-center text-sm text-white"
            href={`conduit://party/${readWatchPartyInviteToken()}?server=${encodeURIComponent(API_URL)}`}
          >
            Open in app
          </a>
        )}
        <button
          type="button"
          className="mx-auto mt-5 flex max-w-full items-center gap-2 rounded-full border border-zinc-800/80 bg-zinc-900/60 px-3 py-1.5 text-xs text-zinc-400 transition hover:border-zinc-700 hover:text-zinc-300"
          onClick={() => setSelectingServer(true)}
        >
          <span
            className={`size-1.5 shrink-0 rounded-full shadow-[0_0_8px_rgba(52,211,153,.5)] ${
              authConfig.isPending
                ? "bg-warning-400 shadow-[0_0_8px_rgba(251,191,36,.5)]"
                : authConfig.isError
                  ? "bg-red-400 shadow-[0_0_8px_rgba(248,113,113,.5)]"
                  : "bg-emerald-400"
            }`}
          />
          <span className="truncate">
            {isDefaultServer(API_URL) ? "Default server" : serverDisplayName(API_URL)}
          </span>
          <span className="text-zinc-600">·</span>
          <span className="shrink-0 font-medium text-zinc-400">Change server</span>
        </button>
      </div>
      {selectingServer && <ServerSelector onClose={() => setSelectingServer(false)} />}
    </main>
  )
}

function ServerSelector({ onClose }: { onClose: () => void }) {
  const currentIsDefault = isDefaultServer(API_URL)
  const [choice, setChoice] = useState<"default" | "custom">(
    currentIsDefault ? "default" : "custom",
  )
  const [customUrl, setCustomUrl] = useState(currentIsDefault ? "" : API_URL)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")

  async function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setPending(true)
    setError("")
    try {
      const target = choice === "default" ? DEFAULT_SERVER_URL : customUrl
      const normalized = await testConduitServer(target)
      const changed = normalized !== API_URL
      saveServerUrl(normalized)
      if (changed) {
        window.location.assign("/")
      } else {
        onClose()
      }
    } catch (cause) {
      if (cause instanceof TypeError) {
        setError(
          "Could not reach that server. Check the address, HTTPS, and the server's allowed web origin.",
        )
      } else {
        setError(cause instanceof Error ? cause.message : "Could not connect to that server.")
      }
    } finally {
      setPending(false)
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 grid place-items-center bg-zinc-950/80 px-5 py-10 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-labelledby="server-selector-title"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !pending) onClose()
      }}
    >
      <Card className="w-full max-w-[29rem] overflow-hidden border-zinc-800 bg-zinc-900 shadow-2xl shadow-black/60">
        <form onSubmit={connect}>
          <div className="p-6 sm:p-8">
            <button
              type="button"
              className="mb-6 inline-flex items-center gap-1.5 text-xs font-medium text-zinc-400 transition hover:text-zinc-200"
              onClick={onClose}
              disabled={pending}
            >
              <ArrowLeft size={14} />
              Back to sign in
            </button>
            <div className="mb-7">
              <div className="mb-4 grid size-11 place-items-center rounded-xl border border-amber-400/20 bg-amber-400/10 text-amber-300">
                <Globe2 size={21} />
              </div>
              <h2
                id="server-selector-title"
                className="font-display text-2xl font-semibold tracking-tight"
              >
                Choose your server
              </h2>
              <p className="mt-2 text-sm leading-6 text-zinc-400">
                Use conduit&apos;s default service or connect directly to a self-hosted instance.
                Your choice stays on this device.
              </p>
            </div>

            <div className="space-y-3">
              <ServerChoice
                checked={choice === "default"}
                title="Default server"
                description={serverDisplayName(DEFAULT_SERVER_URL)}
                onSelect={() => {
                  setChoice("default")
                  setError("")
                }}
              />
              <ServerChoice
                checked={choice === "custom"}
                title="Self-hosted server"
                description="Connect with an address provided by your administrator."
                onSelect={() => {
                  setChoice("custom")
                  setError("")
                }}
              />
            </div>

            {choice === "custom" && (
              <div className="mt-5">
                <AuthField id="custom-server-url" label="Server address">
                  <Input
                    id="custom-server-url"
                    type="url"
                    inputMode="url"
                    autoCapitalize="none"
                    autoCorrect="off"
                    spellCheck={false}
                    placeholder="https://conduit.example.com"
                    value={customUrl}
                    onChange={(event) => setCustomUrl(event.target.value)}
                    required
                    autoFocus
                  />
                </AuthField>
                <p className="mt-2 text-xs leading-5 text-zinc-500">
                  Include <span className="font-mono text-zinc-400">https://</span>. Local
                  development servers may use{" "}
                  <span className="font-mono text-zinc-400">http://</span>.
                </p>
              </div>
            )}

            {error && (
              <div className="mt-5">
                <AuthMessage message={error} />
              </div>
            )}
          </div>
          <div className="border-t border-zinc-800 bg-zinc-950/40 px-6 py-4 sm:px-8">
            <Button className="h-11 w-full" disabled={pending}>
              {pending
                ? "Checking server…"
                : choice === "default"
                  ? "Use default server"
                  : "Connect to server"}
            </Button>
          </div>
        </form>
      </Card>
    </div>
  )
}

function ServerChoice({
  checked,
  title,
  description,
  onSelect,
}: {
  checked: boolean
  title: string
  description: string
  onSelect: () => void
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={checked}
      className={`flex w-full items-center gap-3 rounded-xl border p-4 text-left transition ${
        checked
          ? "border-amber-400/50 bg-amber-400/[0.07]"
          : "border-zinc-800 bg-zinc-950/40 hover:border-zinc-700"
      }`}
      onClick={onSelect}
    >
      <span
        className={`grid size-5 shrink-0 place-items-center rounded-full border ${
          checked ? "border-amber-400 bg-amber-400 text-zinc-950" : "border-zinc-700"
        }`}
      >
        {checked && <Check size={13} strokeWidth={3} />}
      </span>
      <span className="min-w-0">
        <span className="block text-sm font-medium text-zinc-200">{title}</span>
        <span className="mt-0.5 block truncate text-xs text-zinc-500">{description}</span>
      </span>
    </button>
  )
}

function AuthenticatedApp({
  userId,
  userName,
  isOwner,
}: {
  userId: string
  userName: string
  isOwner: boolean
}) {
  const queryClient = useQueryClient()
  const updates = useUpdates(isOwner, userId)
  const bootstrap = useQuery({
    queryKey: bootstrapQueryKey(userId),
    queryFn: () => api<Bootstrap>("/v1/bootstrap"),
  })
  const [activeProfileId, setActiveProfileId] = useState<string | undefined>(readLastProfileId)
  const unlocked = useUnlocked()
  const selectProfile = (profileId: string) => {
    if (profileId !== activeProfileId) {
      clearUnlocked()
      // Another device may have given the profile a PIN since.
      void queryClient.invalidateQueries({ queryKey: bootstrapQueryKey(userId) })
    }
    setActiveProfileId(profileId)
  }
  const [section, setSection] = useState<AppSection>("home")
  const [searchInput, setSearchInput] = useState("")
  const compactSearchPlaceholder = useMediaQuery("(max-width: 639px)")
  const [query, setQuery] = useState("")
  const [discoverSelection, setDiscoverSelection] = useState<DiscoverSelection>({})
  const [watchPartyOpen, setWatchPartyOpen] = useState(false)
  const [watchPartyInviteToken] = useState(() => readWatchPartyInviteToken())
  const [watchPartyLaunch, setWatchPartyLaunch] = useState<WatchPartyLaunch>()
  const [watchPartyDialogKey, setWatchPartyDialogKey] = useState(0)
  const [queueOpen, setQueueOpen] = useState(false)
  const closeQueue = useCallback(() => setQueueOpen(false), [])
  const scrollViewportRef = useRef<HTMLDivElement>(null)

  const profiles = useMemo(
    () => bootstrap.data?.households.flatMap((household) => household.profiles) ?? [],
    [bootstrap.data],
  )

  useEffect(() => {
    if (profiles[0] && !profiles.some((profile) => profile.id === activeProfileId)) {
      setActiveProfileId(profiles[0].id)
    }
  }, [activeProfileId, profiles])

  useEffect(() => {
    const timeout = window.setTimeout(() => setQuery(searchInput.trim()), 350)
    return () => window.clearTimeout(timeout)
  }, [searchInput])

  useEffect(() => {
    setSearchInput("")
    setQuery("")
    setDiscoverSelection({})
  }, [activeProfileId])

  useEffect(() => {
    const flush = () => void flushProgressOutbox(userId)
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") flush()
    }
    clearLegacyProgressOutbox()
    flush()
    window.addEventListener("online", flush)
    window.addEventListener("focus", flush)
    document.addEventListener("visibilitychange", onVisibilityChange)
    return () => {
      window.removeEventListener("online", flush)
      window.removeEventListener("focus", flush)
      document.removeEventListener("visibilitychange", onVisibilityChange)
    }
  }, [userId])

  useEffect(() => {
    if (
      readPreferences().rememberLastProfile &&
      activeProfileId &&
      profiles.some((profile) => profile.id === activeProfileId)
    ) {
      rememberLastProfileId(activeProfileId)
    }
  }, [activeProfileId, profiles])

  useEffect(() => {
    const viewport = scrollViewportRef.current
    if (!viewport) return
    let idleTimeout = 0
    const onScroll = () => {
      if (!document.documentElement.classList.contains("desktop-scrolling")) {
        document.documentElement.classList.add("desktop-scrolling")
      }
      window.clearTimeout(idleTimeout)
      idleTimeout = window.setTimeout(() => {
        document.documentElement.classList.remove("desktop-scrolling")
      }, 140)
    }
    viewport.addEventListener("scroll", onScroll, { passive: true })
    return () => {
      viewport.removeEventListener("scroll", onScroll)
      window.clearTimeout(idleTimeout)
      document.documentElement.classList.remove("desktop-scrolling")
    }
  }, [bootstrap.data])

  useEffect(() => {
    if (watchPartyInviteToken) setWatchPartyOpen(true)
  }, [watchPartyInviteToken])

  const wantedProfile = profiles.find((profile) => profile.id === activeProfileId) ?? profiles[0]
  const locked = wantedProfile !== undefined && isLocked(wantedProfile, unlocked)
  // A watch party is only rejoined once the profile is open.
  const restorableProfileId = locked ? undefined : wantedProfile?.id

  useEffect(() => {
    if (!restorableProfileId || watchPartyLaunch) return
    const partyId = readStoredWatchPartyId(restorableProfileId)
    if (!partyId) return
    let cancelled = false
    void joinWatchParty(partyId, restorableProfileId)
      .then((response) => {
        if (cancelled) return
        const session = createWatchPartySession(restorableProfileId, response)
        session.connect()
        setWatchPartyLaunch({ party: response.party, session, media: response.party.media })
        setWatchPartyDialogKey((key) => key + 1)
      })
      .catch(() => {
        if (!cancelled) clearStoredWatchPartyId(restorableProfileId, partyId)
      })
    return () => {
      cancelled = true
    }
  }, [restorableProfileId, watchPartyLaunch])

  useEffect(() => {
    const session = watchPartyLaunch?.session
    return () => session?.close()
  }, [watchPartyLaunch?.session])

  const previousPartyProfile = useRef(restorableProfileId)
  useEffect(() => {
    if (previousPartyProfile.current !== restorableProfileId) {
      setWatchPartyLaunch(undefined)
      setWatchPartyOpen(false)
      setWatchPartyDialogKey((key) => key + 1)
      previousPartyProfile.current = restorableProfileId
    }
  }, [restorableProfileId])

  if (bootstrap.isLoading) {
    return <CenteredMessage>Synchronizing your household…</CenteredMessage>
  }
  if (bootstrap.isError) {
    return (
      <CenteredMessage>
        Could not connect to the conduit server: {bootstrap.error.message}
      </CenteredMessage>
    )
  }
  if (profiles.length === 0) {
    return <HouseholdSetup />
  }

  const activeProfile = profiles.find((profile) => profile.id === activeProfileId) ?? profiles[0]!
  const activeHousehold = bootstrap.data!.households.find((household) =>
    household.profiles.some((profile) => profile.id === activeProfile.id),
  )!
  const handleSignedOut = () => {
    clearUnlocked()
    clearDesktopSessionToken()
    clearProgressOutbox(userId)
    queryClient.clear()
  }
  const signOut = async () => {
    const result = await authClient.signOut()
    if (!result.error) handleSignedOut()
  }
  if (locked) {
    return (
      <ProfileLockScreen
        key={`${activeProfile.id}:${activeProfile.lock}`}
        profile={activeProfile}
        profiles={profiles}
        onSelect={selectProfile}
        onSignOut={signOut}
      />
    )
  }
  const navigate = (nextSection: AppSection) => {
    setSection(nextSection)
    setSearchInput("")
    setQuery("")
  }
  const launchWatchParty = (party: WatchPartySummary, session: WatchPartySession) => {
    storeWatchPartyId(activeProfile.id, party.id)
    setWatchPartyLaunch({ party, session, media: party.media })
    setWatchPartyOpen(false)
    setWatchPartyDialogKey((key) => key + 1)
  }
  const updateWatchPartySession = (session: WatchPartySession | undefined) => {
    if (!session && watchPartyLaunch) {
      clearStoredWatchPartyId(activeProfile.id, watchPartyLaunch.party.id)
    }
    setWatchPartyLaunch((current) => {
      if (!current) return current
      return session ? { ...current, session } : undefined
    })
    if (!session) setWatchPartyDialogKey((key) => key + 1)
  }
  const handleExternalWatchPartyJoined = (response: WatchPartySessionResponse) => {
    launchWatchParty(response.party, createWatchPartySession(activeProfile.id, response))
  }
  const updateWatchPartyMedia = (
    media: WatchPartyMedia | undefined,
    session: WatchPartySession,
  ) => {
    setWatchPartyLaunch((current) => {
      if (!current || current.session.partyId !== session.partyId) return current
      return {
        ...current,
        media,
        party: { ...current.party, media },
      }
    })
  }
  const clearWatchPartyMedia = () => {
    setWatchPartyLaunch((current) => (current ? { ...current, media: undefined } : current))
  }
  const handleWatchPartyLeft = (partyId: string) => {
    clearStoredWatchPartyId(activeProfile.id, partyId)
    setWatchPartyLaunch((current) => {
      if (!current || current.party.id !== partyId) return current
      current.session.close()
      return undefined
    })
    setWatchPartyDialogKey((key) => key + 1)
  }

  return (
    <div className="flex h-screen flex-col overflow-hidden">
      <header className="app-chrome z-20 shrink-0 border-b border-white/10 bg-zinc-950/70 pl-[14px] pr-3 shadow-lg shadow-black/20 backdrop-blur-2xl sm:pl-[22px] sm:pr-6 lg:pr-6 xl:pr-6 2xl:pr-8">
        <div className="flex h-16 items-center gap-3">
          <div className="flex shrink-0 items-center gap-2 font-display text-lg font-semibold">
            <ConduitMark className="size-8" />
            <span className="hidden sm:inline">conduit</span>
          </div>
          <div className="relative mx-auto w-full max-w-xl">
            <Search
              className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-zinc-400"
              size={17}
            />
            <input
              type="search"
              value={searchInput}
              aria-label="Search or paste a link"
              placeholder={compactSearchPlaceholder ? "Search" : "Search or paste a link"}
              className="h-10 w-full rounded-xl border border-zinc-800 bg-zinc-900/80 pl-10 pr-10 text-sm text-white outline-none placeholder:text-zinc-500 focus:border-amber-400/70 focus:ring-2 focus:ring-amber-400/15"
              onChange={(event) => setSearchInput(event.target.value)}
            />
            {searchInput && (
              <button
                className="absolute right-1.5 top-1/2 grid size-7 -translate-y-1/2 place-items-center rounded-lg text-zinc-400 hover:bg-zinc-800 hover:text-white"
                aria-label="Clear search"
                onClick={() => setSearchInput("")}
              >
                <X size={15} />
              </button>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <div className="hidden sm:block">
              <FullscreenToggle />
            </div>
            <QueueButton profileId={activeProfile.id} onOpen={() => setQueueOpen(true)} />
            <WatchPartyButton
              active={Boolean(watchPartyLaunch)}
              onClick={() => setWatchPartyOpen(true)}
            />
            <ProfileSwitcher
              profiles={profiles}
              householdProfiles={activeHousehold.profiles}
              activeProfile={activeProfile}
              hasParentalPin={activeHousehold.hasParentalPin}
              tmdbEnabled={bootstrap.data!.tmdbEnabled}
              onSelect={selectProfile}
              onCreate={async (values) => {
                const result = await api<{ profile: Profile }>(
                  `/v1/households/${activeHousehold.id}/profiles`,
                  {
                    method: "POST",
                    body: JSON.stringify({
                      name: values.name,
                      isKids: values.isKids,
                      ratingLimit: values.ratingLimit,
                      currentPin: values.currentPin,
                      ...newProfileAddonFields(values.addons, activeHousehold.profiles),
                      ...(values.avatarColor ? { avatarColor: values.avatarColor } : {}),
                      ...(values.avatarUrl ? { avatarUrl: values.avatarUrl } : {}),
                    }),
                  },
                )
                await queryClient.invalidateQueries({ queryKey: bootstrapQueryKey(userId) })
                selectProfile(result.profile.id)
                markUnlocked(result.profile)
              }}
              userName={userName}
              onNavigate={navigate}
              onSignOut={signOut}
            />
            {isOwner && (
              <a
                href="/admin"
                aria-label="Instance administration"
                className="hidden size-10 place-items-center rounded-xl text-zinc-400 hover:bg-zinc-900 hover:text-white sm:grid"
              >
                <Shield size={18} />
              </a>
            )}
          </div>
        </div>
      </header>
      {updates.server.data && updates.server.data.apiLevel < API_LEVEL && <div role="alert" className="border-b border-warning-400/20 bg-warning-400/10 px-5 py-2 text-sm text-warning-100 md:ml-16">
        This server needs an update. <button className="ml-3 font-medium text-warning-300 hover:underline" onClick={() => navigate("updates")}>View details</button>
      </div>}
      <AppSidebar active={searchInput ? undefined : section} onNavigate={navigate} updateCount={updates.count} />
      <div
        ref={scrollViewportRef}
        id="app-scroll-viewport"
        // On mobile the viewport stops above the floating nav so it never covers content.
        className="mb-[calc(5.5rem+env(safe-area-inset-bottom))] min-h-0 flex-1 overflow-y-auto overscroll-contain md:mb-0 md:ml-16"
      >
        <ProfileApp
          accountId={userId}
          isOwner={isOwner}
          profile={activeProfile}
          profiles={activeHousehold.profiles}
          householdId={activeHousehold.id}
          hasParentalPin={activeHousehold.hasParentalPin}
          tmdbEnabled={bootstrap.data!.tmdbEnabled}
          tmdbListsEnabled={bootstrap.data!.tmdbListsEnabled}
          section={section}
          onNavigate={navigate}
          onSelectProfile={selectProfile}
          onSignedOut={handleSignedOut}
          queueOpen={queueOpen}
          onQueueClose={closeQueue}
          searchInput={searchInput}
          query={query}
          discoverSelection={discoverSelection}
          onDiscoverSelection={setDiscoverSelection}
          watchPartyLaunch={watchPartyLaunch}
          onWatchPartySessionChange={updateWatchPartySession}
          onExternalWatchPartyJoined={handleExternalWatchPartyJoined}
          onWatchPartyJoined={launchWatchParty}
          onWatchPartyMediaChange={updateWatchPartyMedia}
          onWatchPartyMediaClose={clearWatchPartyMedia}
          onMetadataBrowse={(target) => {
            if (scrollViewportRef.current) scrollViewportRef.current.scrollTop = 0
            if (target.kind === "genre") {
              setSearchInput("")
              setQuery("")
              setDiscoverSelection({ type: target.mediaType, genre: target.value })
              setSection("discover")
              return
            }
            setSearchInput(target.value)
            setQuery(target.value)
          }}
        />
      </div>
      <WatchPartyDialog
        key={watchPartyDialogKey}
        open={watchPartyOpen}
        onOpenChange={setWatchPartyOpen}
        profile={activeProfile}
        media={watchPartyLaunch?.media}
        initialInviteToken={watchPartyInviteToken}
        initialParty={watchPartyLaunch?.party}
        initialSession={watchPartyLaunch?.session}
        onPartyJoined={launchWatchParty}
        onPartyLeft={handleWatchPartyLeft}
        onPartyMediaChange={updateWatchPartyMedia}
      />
    </div>
  )
}

interface WatchPartyLaunch {
  party: WatchPartySummary
  session: WatchPartySession
  media?: WatchPartyMedia
}

const WATCH_PARTY_STORAGE_PREFIX = "conduit:watch-party:"

function watchPartyStorageKey(profileId: string): string {
  return `${WATCH_PARTY_STORAGE_PREFIX}${API_URL}:${profileId}`
}

function readStoredWatchPartyId(profileId: string): string | undefined {
  try {
    return window.localStorage.getItem(watchPartyStorageKey(profileId)) ?? undefined
  } catch {
    return undefined
  }
}

function storeWatchPartyId(profileId: string, partyId: string): void {
  try {
    window.localStorage.setItem(watchPartyStorageKey(profileId), partyId)
  } catch {
    // Storage can be unavailable in restricted browser contexts.
  }
}

function clearStoredWatchPartyId(profileId: string, partyId?: string): void {
  try {
    const key = watchPartyStorageKey(profileId)
    if (!partyId || window.localStorage.getItem(key) === partyId) {
      window.localStorage.removeItem(key)
    }
  } catch {
    // Storage can be unavailable in restricted browser contexts.
  }
}

function readWatchPartyInviteToken(): string | undefined {
  const prefix = "/party/"
  if (!window.location.pathname.startsWith(prefix)) return undefined
  const token = window.location.pathname.slice(prefix.length).split("/")[0]
  return token || undefined
}

export function bootstrapQueryKey(userId: string) {
  return ["bootstrap", userId] as const
}

function HouseholdSetup() {
  const queryClient = useQueryClient()
  const create = useMutation({
    mutationFn: (values: { name: string; profileName: string }) =>
      api("/v1/households", {
        method: "POST",
        body: JSON.stringify(values),
      }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["bootstrap"] }),
  })

  return (
    <main className="grid min-h-screen place-items-center px-5">
      <Card className="w-full max-w-lg p-8">
        <Server className="mb-5 text-amber-400" />
        <h1 className="font-display text-3xl font-semibold">Create your household</h1>
        <p className="mt-2 text-zinc-400">
          Profiles, add-ons, and watch state will synchronize through this server.
        </p>
        <form
          className="mt-7 space-y-4"
          onSubmit={(event) => {
            event.preventDefault()
            const data = new FormData(event.currentTarget)
            create.mutate({
              name: String(data.get("name")),
              profileName: String(data.get("profileName")),
            })
          }}
        >
          <Input name="name" placeholder="Household name" required />
          <Input name="profileName" placeholder="First profile name" required />
          {create.error && <p className="text-sm text-red-400">{create.error.message}</p>}
          <Button disabled={create.isPending}>
            {create.isPending ? "Creating…" : "Create household"}
          </Button>
        </form>
      </Card>
    </main>
  )
}

/** Opens the queue drawer. Only present while something is queued. */
function QueueButton({ profileId, onOpen }: { profileId: string; onOpen: () => void }) {
  const count = useQueueControls(profileId).items.length
  if (count === 0) return null
  return (
    <button
      type="button"
      className="grid size-10 place-items-center rounded-xl text-zinc-400 hover:bg-zinc-900 hover:text-white"
      aria-label={`Queue, ${count} ${count === 1 ? "item" : "items"}`}
      title="Queue"
      onClick={onOpen}
    >
      <QueueIcon count={count} size={18} />
    </button>
  )
}

/** The title open in the details view and how it was opened. */
interface MediaSelection {
  item: CatalogItem
  videoId?: string
  progress?: WatchProgress
  /** Open the details page without auto-resuming a saved source. */
  detailsOnly?: boolean
  /** Set when opened from the queue; counts queued opens to key remounts. */
  queued?: number
}

function ProfileApp({
  accountId,
  isOwner,
  profile,
  profiles,
  householdId,
  hasParentalPin,
  tmdbEnabled,
  tmdbListsEnabled,
  section,
  onNavigate,
  onSelectProfile,
  onSignedOut,
  queueOpen,
  onQueueClose,
  searchInput,
  query,
  discoverSelection,
  onDiscoverSelection,
  watchPartyLaunch,
  onWatchPartySessionChange,
  onExternalWatchPartyJoined,
  onWatchPartyJoined,
  onWatchPartyMediaChange,
  onWatchPartyMediaClose,
  onMetadataBrowse,
}: {
  accountId: string
  isOwner: boolean
  profile: Profile
  profiles: Profile[]
  householdId: string
  hasParentalPin?: boolean
  tmdbEnabled?: boolean
  tmdbListsEnabled?: boolean
  queueOpen: boolean
  onQueueClose: () => void
  section: AppSection
  onNavigate: (section: AppSection) => void
  onSelectProfile: (profileId: string) => void
  onSignedOut: () => void
  searchInput: string
  query: string
  discoverSelection: DiscoverSelection
  onDiscoverSelection: (selection: DiscoverSelection) => void
  watchPartyLaunch?: WatchPartyLaunch
  onWatchPartySessionChange: (session: WatchPartySession | undefined) => void
  onExternalWatchPartyJoined: (response: WatchPartySessionResponse) => void
  onWatchPartyJoined: (party: WatchPartySummary, session: WatchPartySession) => void
  onWatchPartyMediaChange: (media: WatchPartyMedia | undefined, session: WatchPartySession) => void
  onWatchPartyMediaClose: () => void
  onMetadataBrowse: (target: MetadataBrowseTarget) => void
}) {
  const [selection, setSelection] = useState<MediaSelection>()
  const [settingsPage, setSettingsPage] = useState<SettingsPage>()
  const queue = useQueueControls(profile.id)
  // Home shows the party's media itself, unless a title is already open here
  // (a queued handoff), in which case this view keeps hosting the party.
  const partyShownHere = section !== "home" || Boolean(selection)
  const watchPartyItem: CatalogItem | undefined =
    partyShownHere && watchPartyLaunch && watchPartyLaunch.media
      ? catalogItemFromPartyMedia(watchPartyLaunch.media)
      : undefined
  const partyMedia = partyShownHere ? watchPartyLaunch?.media : undefined
  useEffect(() => {
    if (!partyMedia) return
    // Keep the current title open when party membership is cleared.
    setSelection((current) => ({
      ...current,
      item: catalogItemFromPartyMedia(partyMedia),
      videoId: partyMedia.videoId,
    }))
  }, [partyMedia])
  const addons = useQuery({
    queryKey: ["addons", profile.id],
    queryFn: () => api<{ addons: InstalledAddon[] }>(`/v1/profiles/${profile.id}/addons`),
  })

  useEffect(() => {
    setSelection(undefined)
  }, [profile.id])

  const closeDetails = () => {
    setSelection(undefined)
    if (watchPartyLaunch) onWatchPartyMediaClose()
  }

  // Each queued open gets a fresh number so the details view remounts even
  // when the next item belongs to the title that is already open.
  const playQueued = (item: QueueItem) => {
    onQueueClose()
    // The party's current media would otherwise keep the old title open; the
    // host republishes once the queued item starts.
    if (watchPartyLaunch) onWatchPartyMediaClose()
    setSelection((current) => ({
      item: {
        id: item.mediaId,
        type: item.mediaType,
        name: item.name,
        poster: item.poster,
        // A queued episode's artwork is its own thumbnail, not the title's backdrop.
        background: item.mediaType === "series" ? undefined : item.artwork,
      },
      videoId: item.videoId,
      queued: (current?.queued ?? 0) + 1,
    }))
  }

  return (
    <RatingLimitContext value={tmdbEnabled ? (profile.ratingLimit ?? null) : null}>
    <PosterWatchStatusProvider profileId={profile.id}>
      <AddToCollectionProvider profile={profile}>
        <TrailerPreview />
      {!searchInput && section === "home" && (
        <MediaHome
          accountId={accountId}
          profile={profile}
          addons={addons.data?.addons ?? []}
          onContinueWatching={() => onNavigate("continue")}
          watchPartyLaunch={partyShownHere ? undefined : watchPartyLaunch}
          onWatchPartySessionChange={onWatchPartySessionChange}
          onWatchPartyJoined={onWatchPartyJoined}
          onWatchPartyMediaChange={onWatchPartyMediaChange}
          onWatchPartyMediaClose={onWatchPartyMediaClose}
          onDiscover={(selection) => {
            onDiscoverSelection(selection)
            onNavigate("discover")
          }}
          onMetadataBrowse={onMetadataBrowse}
          onManageAddons={() => onNavigate("addons")}
          onPlayQueued={playQueued}
        />
      )}
      {!searchInput && section === "discover" && (
        <DiscoverView
          profileId={profile.id}
          addons={addons.data?.addons ?? []}
          collections={profile.collections}
          selection={discoverSelection}
          onChange={onDiscoverSelection}
          onSelect={(item) => setSelection({ item })}
        />
      )}
      {!searchInput && section === "library" && (
        <LibraryView
          profileId={profile.id}
          addons={addons.data?.addons ?? []}
          onSelect={(item, progress) =>
            setSelection({ item, videoId: progress?.videoId, progress })
          }
          onMigrate={() => {
            setSettingsPage("data")
            onNavigate("settings")
          }}
          onBrowse={() => onNavigate("discover")}
        />
      )}
      {!searchInput && section === "continue" && (
        <ContinueWatchingView
          profileId={profile.id}
          addons={addons.data?.addons ?? []}
          onSelect={(item, videoId, progress, mode) =>
            setSelection({ item, videoId, progress, detailsOnly: mode === "details" })
          }
        />
      )}
      {!searchInput && section === "calendar" && (
        <CalendarView
          profileId={profile.id}
          addons={addons.data?.addons ?? []}
          onSelect={(item, videoId) => setSelection({ item, videoId })}
        />
      )}
      {!searchInput && section === "addons" && (
        <AddonsView
          profile={profile}
          profiles={profiles}
          addons={addons.data?.addons ?? []}
          onRefresh={() => addons.refetch()}
        />
      )}
      {!searchInput && section === "updates" && <UpdatesView isOwner={isOwner} accountId={accountId} restartBlocked={Boolean(watchPartyLaunch)} />}
      {!searchInput && section === "settings" && (
        <SettingsView
          profile={profile}
          profiles={profiles}
          addons={addons.data?.addons}
          householdId={householdId}
          hasParentalPin={hasParentalPin}
          tmdbEnabled={tmdbEnabled}
          tmdbListsEnabled={tmdbListsEnabled}
          onSelectProfile={onSelectProfile}
          onNavigate={onNavigate}
          onSignedOut={onSignedOut}
          initialPage={settingsPage}
          onPageChange={setSettingsPage}
        />
      )}
      {searchInput && (
        <SearchView
          profileId={profile.id}
          addons={addons.data?.addons ?? []}
          query={query}
          onSelect={(item) => setSelection({ item })}
        />
      )}
      {(watchPartyItem ?? selection?.item) && addons.data && (
        <RatingGate item={watchPartyItem ?? selection!.item} onClose={closeDetails}>
          <MediaDetails
            key={selection?.queued}
            accountId={accountId}
            item={watchPartyItem ?? selection!.item}
            addons={addons.data.addons}
            profileId={profile.id}
            initialVideoId={watchPartyLaunch?.media?.videoId ?? selection?.videoId}
            initialProgress={selection?.progress}
            autoResumeOnOpen={!selection?.detailsOnly}
            startQueued={!watchPartyItem && selection?.queued !== undefined}
            initialWatchPartyParty={watchPartyLaunch?.party}
            initialWatchPartySession={watchPartyLaunch?.session}
            onWatchPartySessionChange={onWatchPartySessionChange}
            onExternalWatchPartyJoined={onExternalWatchPartyJoined}
            onWatchPartyJoined={onWatchPartyJoined}
            onWatchPartyMediaChange={onWatchPartyMediaChange}
            onBrowse={onMetadataBrowse}
            onManageAddons={() => onNavigate("addons")}
            onClose={closeDetails}
            onPlayQueued={playQueued}
          />
        </RatingGate>
      )}
      {queueOpen && <QueueDrawer queue={queue} onClose={onQueueClose} onPlay={playQueued} />}
      {!(watchPartyItem ?? selection) && (
        <QueueNotice className="fixed bottom-24 left-1/2 -translate-x-1/2 md:bottom-6" />
      )}
      </AddToCollectionProvider>
    </PosterWatchStatusProvider>
    </RatingLimitContext>
  )
}

function catalogItemFromPartyMedia(media: WatchPartyMedia): CatalogItem {
  return {
    id: media.mediaId,
    type: media.type,
    name: media.title,
    poster: media.poster,
  }
}

type HomeFeedItem =
  | { key: "hero"; kind: "hero"; item?: CatalogItem }
  | { key: "continue"; kind: "continue"; items: WatchProgress[] }
  | { key: "error"; kind: "error"; errors: string[] }
  | { key: string; kind: "catalog"; row: HomeRow; items: CatalogItem[] }

function MediaHome({
  accountId,
  profile,
  addons,
  onContinueWatching,
  watchPartyLaunch,
  onWatchPartySessionChange,
  onWatchPartyJoined,
  onWatchPartyMediaChange,
  onWatchPartyMediaClose,
  onDiscover,
  onMetadataBrowse,
  onManageAddons,
  onPlayQueued,
}: {
  accountId: string
  profile: Profile
  addons: InstalledAddon[]
  onContinueWatching: () => void
  onManageAddons: () => void
  watchPartyLaunch?: WatchPartyLaunch
  onWatchPartySessionChange: (session: WatchPartySession | undefined) => void
  onWatchPartyJoined: (party: WatchPartySummary, session: WatchPartySession) => void
  onWatchPartyMediaChange: (media: WatchPartyMedia | undefined, session: WatchPartySession) => void
  onWatchPartyMediaClose: () => void
  onDiscover: (selection: DiscoverSelection) => void
  onMetadataBrowse: (target: MetadataBrowseTarget) => void
  onPlayQueued: (item: QueueItem) => void
}) {
  const limit = useContext(RatingLimitContext)
  const [selectedItem, setSelectedItem] = useState<CatalogItem>()
  const [selectedVideoId, setSelectedVideoId] = useState<string>()
  const [selectedProgress, setSelectedProgress] = useState<WatchProgress>()
  const [autoResumeOnOpen, setAutoResumeOnOpen] = useState(true)
  const [returnHomeFromStreamSelection, setReturnHomeFromStreamSelection] = useState(false)
  const partyMedia = watchPartyLaunch?.media
  useEffect(() => {
    if (!partyMedia) return
    // Party playback becomes an ordinary selection after leaving.
    setSelectedItem(catalogItemFromPartyMedia(partyMedia))
    setSelectedVideoId(partyMedia.videoId)
    setSelectedProgress(undefined)
    setAutoResumeOnOpen(true)
  }, [partyMedia])
  const continueWatching = useProgressList(profile.id, "continue", 50)
  const watchedProgress = useProgressList(profile.id, "status", 1000)
  const rows = useMemo(
    () =>
      arrangeHomeRows(withCollections(addons, profile.collections), profile.homeRows).filter(
        (row) => row.enabled,
      ),
    [addons, profile.collections, profile.homeRows],
  )
  // Keyed by source, not order or title, so rearranging rows reuses the loaded catalogs.
  // Showing or hiding a row keeps the current shelves up while the set reloads.
  const catalogs = useQuery({
    queryKey: [
      "catalogs",
      profile.id,
      rows
        .map((row) => {
          const collection = collectionFor(row.addonId, row.catalogId, profile.collections)
          return `${row.addonId}:${row.key}${collection ? JSON.stringify(collection.sources) : ""}`
        })
        .sort(),
      // A collection shows titles of add-ons whose own rows may be hidden.
      addons.filter((addon) => addon.enabled).map((addon) => addon.id),
    ],
    enabled: rows.length > 0,
    placeholderData: keepPreviousData,
    queryFn: async () => {
      const results = await Promise.allSettled(
        rows.map(async (row) => {
          const collection = collectionFor(row.addonId, row.catalogId, profile.collections)
          return {
            key: row.key,
            items: collection
              ? (await loadCollection(collection, addons)).items
              : await loadCatalog(row.manifestUrl, row.type, row.catalogId),
          }
        }),
      )
      return {
        items: new Map(
          results.flatMap((result) =>
            result.status === "fulfilled" ? [[result.value.key, result.value.items] as const] : [],
          ),
        ),
        errors: results.flatMap((result) =>
          result.status === "rejected"
            ? [result.reason instanceof Error ? result.reason.message : String(result.reason)]
            : [],
        ),
      }
    },
  })
  // A limited profile gets the start of each row, so that not every title of every row is looked up.
  const shelves = useMemo(
    () =>
      rows.map((row) => ({
        row,
        items: (catalogs.data?.items.get(row.key) ?? []).slice(0, limit === null ? undefined : 40),
      })),
    [rows, catalogs.data, limit],
  )
  const shelfItems = useMemo(() => shelves.flatMap(({ items }) => items), [shelves])
  const allowedShelfItems = useAllowedTitles(shelfItems, catalogTitle)
  const allowed = useMemo(() => new Set(allowedShelfItems.items), [allowedShelfItems.items])
  const allowedProgress = useAllowedTitles(continueWatching.data ?? NO_PROGRESS, progressTitle)
  const [showsHero] = useState(() => readPreferences().homeHero)
  // Picked once, so the title does not change while Home is open, unless the age limit does.
  const [pickedHero, setPickedHero] = useState<{ item: CatalogItem; limit: number | null }>()
  let hero = pickedHero?.limit === limit ? pickedHero.item : undefined
  if (!hero && showsHero) {
    hero = heroTitle(shelves.map(({ items }) => items.filter((item) => allowed.has(item))))
    if (hero) setPickedHero({ item: hero, limit })
  }
  const select = (item: CatalogItem) => {
    setReturnHomeFromStreamSelection(false)
    setSelectedVideoId(undefined)
    setSelectedProgress(undefined)
    setAutoResumeOnOpen(true)
    setSelectedItem(item)
  }
  const feedItems: HomeFeedItem[] = [
    ...(hero || (showsHero && catalogs.isLoading)
      ? [{ key: "hero" as const, kind: "hero" as const, item: hero }]
      : []),
    ...(allowedProgress.items.length
      ? [{ key: "continue" as const, kind: "continue" as const, items: allowedProgress.items }]
      : []),
    ...(rows.length > 0 && catalogs.data?.errors.length
      ? [{ key: "error" as const, kind: "error" as const, errors: catalogs.data.errors }]
      : []),
    ...shelves.flatMap(({ row, items: all }) => {
      const items = all.filter((item) => allowed.has(item))
      return items.length ? [{ key: row.key, kind: "catalog" as const, row, items }] : []
    }),
  ]
  const openItem = watchPartyLaunch?.media
    ? catalogItemFromPartyMedia(watchPartyLaunch.media)
    : selectedItem
  const closeDetails = () => {
    setSelectedItem(undefined)
    if (watchPartyLaunch) onWatchPartyMediaClose()
    setSelectedProgress(undefined)
    setAutoResumeOnOpen(true)
    setReturnHomeFromStreamSelection(false)
  }

  return (
    <main className={pageClassName}>
      {feedItems.length === 0 && shelfItems.length > 0 && (
        <RatingLimitNotice {...allowedShelfItems} />
      )}
      <VirtualVerticalList
        items={feedItems}
        gap={32}
        itemKey={(item) => item.key}
        renderItem={(feedItem) => {
          if (feedItem.kind === "hero") {
            return <HomeHero item={feedItem.item} profileId={profile.id} onSelect={select} />
          }
          if (feedItem.kind === "continue") {
            return (
              <ContinueWatching
                items={feedItem.items}
                addons={addons}
                profileId={profile.id}
                watchedProgress={watchedProgress.data ?? []}
                onSeeMore={onContinueWatching}
                onSelect={(item, videoId, progress, mode) => {
                  setReturnHomeFromStreamSelection(true)
                  setSelectedItem(item)
                  setSelectedVideoId(videoId)
                  setSelectedProgress(progress)
                  setAutoResumeOnOpen(mode !== "details")
                }}
              />
            )
          }
          if (feedItem.kind === "error") {
            return (
              <Card className="border-red-900/70 bg-red-950/30 p-4 text-sm text-red-200">
                {feedItem.errors.length} catalog request
                {feedItem.errors.length === 1 ? "" : "s"} failed. The first error was:{" "}
                {feedItem.errors[0]}
              </Card>
            )
          }
          const { row } = feedItem
          return (
            <CatalogShelf
              profileId={profile.id}
              addons={addons}
              title={row.title}
              items={feedItem.items}
              onSelect={select}
              onSeeMore={() =>
                onDiscover({
                  addonId: row.addonId,
                  type: row.type,
                  catalogId: row.catalogId,
                })
              }
            />
          )
        }}
      />

      {openItem && (
        <RatingGate item={openItem} onClose={closeDetails}>
          <MediaDetails
            accountId={accountId}
            item={openItem}
            addons={addons}
            profileId={profile.id}
            initialVideoId={watchPartyLaunch?.media?.videoId ?? selectedVideoId}
            initialProgress={selectedProgress}
            autoResumeOnOpen={autoResumeOnOpen}
            streamSelectionReturnToHome={returnHomeFromStreamSelection}
            initialWatchPartyParty={watchPartyLaunch?.party}
            initialWatchPartySession={watchPartyLaunch?.session}
            onWatchPartySessionChange={onWatchPartySessionChange}
            onWatchPartyJoined={onWatchPartyJoined}
            onWatchPartyMediaChange={onWatchPartyMediaChange}
            onBrowse={onMetadataBrowse}
            onManageAddons={onManageAddons}
            onClose={closeDetails}
            onPlayQueued={(item) => {
              setSelectedItem(undefined)
              onPlayQueued(item)
            }}
          />
        </RatingGate>
      )}
    </main>
  )
}

function useShelfColumns() {
  const ref = useRef<HTMLDivElement>(null)
  const [columns, setColumns] = useState(6)
  // Before paint: a row that scrolls back in at the wrong height pushes the page down, so Home
  // cannot be scrolled up.
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const update = () => {
      setColumns(posterColumnsForWidth(el.clientWidth))
    }
    update()
    const ro = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(update)
    if (el) ro?.observe(el)
    window.addEventListener("resize", update)
    return () => {
      ro?.disconnect()
      window.removeEventListener("resize", update)
    }
  }, [])
  return { ref, columns }
}

function CatalogShelf({
  profileId,
  title,
  items,
  addons,
  onSelect,
  onSeeMore,
}: {
  profileId: string
  title: string
  items: CatalogItem[]
  addons: InstalledAddon[]
  onSelect: (item: CatalogItem) => void
  onSeeMore: () => void
}) {
  if (items.length === 0) return null
  const { ref, columns } = useShelfColumns()
  const visible = items.slice(0, columns)
  const hasMore = items.length > columns
  return (
    <section ref={ref}>
      <div className="mb-4 flex items-center justify-between gap-4">
        <h2 className="font-display text-xl font-semibold">{title}</h2>
        {hasMore && (
          <button
            className="flex items-center gap-0.5 text-sm font-medium text-zinc-400 transition hover:text-white"
            onClick={onSeeMore}
          >
            See all
            <ChevronRight size={15} />
          </button>
        )}
      </div>
      <div
        className="grid gap-x-3 gap-y-6"
        style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
      >
        {visible.map((item) => (
          <div className="group relative" key={`${item.type}:${item.id}`}>
            <button
              className="w-full text-left"
              aria-label={`View ${item.name}`}
              onClick={() => onSelect(item)}
            >
              <div className={posterCoverClass} data-trailer={trailerOf(item)}>
                {item.poster ? (
                  <img
                    className="h-full w-full object-cover"
                    src={item.poster}
                    alt=""
                    loading="lazy"
                    decoding="async"
                    width={300}
                    height={450}
                  />
                ) : (
                  <div className="grid h-full place-items-center text-zinc-600">
                    <Film />
                  </div>
                )}
              </div>
            </button>
            <div className={posterCaptionClass}>
              <button className={posterCaptionButtonClass} onClick={() => onSelect(item)}>
                {/* Shelves are one row, so captions take only the height they need. */}
                <p className={cn(posterTitleClass, "h-auto min-h-4 sm:h-auto sm:min-h-5")}>{item.name}</p>
              </button>
              <BrowsePosterMenu
                profileId={profileId}
                item={item}
                addons={addons}
                onSelect={() => onSelect(item)}
              />
            </div>
            <PosterRating item={item} />
            <div className="pointer-events-none absolute right-2 top-2">
              <PosterWatchStatus item={item} addons={addons} />
            </div>
          </div>
        ))}
      </div>
    </section>
  )
}

function AuthField({
  id,
  label,
  action,
  children,
}: {
  id: string
  label: string
  action?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <div>
      <span className="mb-2 flex items-center justify-between text-xs font-medium text-zinc-400">
        <label htmlFor={id}>{label}</label>
        {action}
      </span>
      {children}
    </div>
  )
}

function AuthMessage({ message, success = false }: { message: string; success?: boolean }) {
  return (
    <p
      role="alert"
      className={`rounded-lg border px-3 py-2.5 text-xs ${
        success
          ? "border-emerald-900/70 bg-emerald-950/40 text-emerald-300"
          : "border-red-900/70 bg-red-950/40 text-red-300"
      }`}
    >
      {message}
    </p>
  )
}

function errorDescription(cause: unknown): string {
  if (cause instanceof Error) return cause.message
  if (typeof cause === "string" && cause.trim()) return cause
  if (cause && typeof cause === "object") {
    try {
      return JSON.stringify(cause)
    } catch {
      // Fall through to the stable generic message.
    }
  }
  return "An unknown desktop error occurred."
}

function GoogleMark() {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className="size-4.5">
      <path
        fill="#4285F4"
        d="M21.6 12.23c0-.71-.06-1.4-.18-2.07H12v3.92h5.38a4.6 4.6 0 0 1-2 3.02v2.54h3.24c1.9-1.75 2.98-4.32 2.98-7.41Z"
      />
      <path
        fill="#34A853"
        d="M12 22c2.7 0 4.98-.9 6.63-2.36l-3.25-2.54c-.9.6-2.05.96-3.38.96-2.61 0-4.82-1.76-5.61-4.13H3.04v2.62A10 10 0 0 0 12 22Z"
      />
      <path
        fill="#FBBC05"
        d="M6.39 13.93A6.02 6.02 0 0 1 6.08 12c0-.67.11-1.32.31-1.93V7.45H3.04A10 10 0 0 0 2 12c0 1.63.39 3.17 1.04 4.55l3.35-2.62Z"
      />
      <path
        fill="#EA4335"
        d="M12 5.94c1.47 0 2.79.5 3.82 1.5l2.88-2.88A9.64 9.64 0 0 0 12 2a10 10 0 0 0-8.96 5.45l3.35 2.62C7.18 7.7 9.39 5.94 12 5.94Z"
      />
    </svg>
  )
}

function RecoveryCodes({ codes, onContinue }: { codes: string[]; onContinue: () => void }) {
  const text = codes.join("\n")
  return (
    <div>
      <h2 className="font-display text-xl font-semibold">Save your recovery codes</h2>
      <p className="mt-2 text-sm text-zinc-400">
        Each code can reset your password once. conduit cannot email you a reset link.
      </p>
      <pre className="mt-4 grid grid-cols-2 gap-2 whitespace-pre-wrap rounded-xl bg-zinc-950 p-4 text-xs text-amber-300">
        {text}
      </pre>
      <p className="mt-4 text-xs text-zinc-400">
        Recovery codes protect account access. Frequent profile exports separately protect your
        library and watch history if the account cannot be recovered.
      </p>
      <Button
        className="mt-4 w-full"
        variant="secondary"
        onClick={() => navigator.clipboard.writeText(text)}
      >
        Copy codes
      </Button>
      <Button className="mt-3 w-full" onClick={onContinue}>
        I saved them
      </Button>
    </div>
  )
}

function RecoverySetup() {
  const [codes, setCodes] = useState<string[]>([])
  const [error, setError] = useState("")
  const [pending, setPending] = useState(false)
  if (codes.length > 0) {
    return (
      <main className="grid min-h-screen place-items-center px-5">
        <Card className="w-full max-w-md p-7">
          <RecoveryCodes
            codes={codes}
            onContinue={() => {
              window.sessionStorage.removeItem("conduit:recovery-setup")
              window.location.reload()
            }}
          />
        </Card>
      </main>
    )
  }
  return (
    <main className="grid min-h-screen place-items-center px-5">
      <Card className="w-full max-w-md p-7">
        <h1 className="font-display text-2xl font-semibold">Protect your account</h1>
        <p className="mt-2 text-sm text-zinc-400">
          conduit does not depend on paid email reset services. Generate ten one-time recovery codes
          before continuing.
        </p>
        {error && <p className="mt-4 text-sm text-red-400">{error}</p>}
        <Button
          className="mt-5 w-full"
          disabled={pending}
          onClick={async () => {
            setPending(true)
            setError("")
            try {
              const result = await api<{ codes: string[] }>("/v1/auth/recovery-codes", {
                method: "POST",
              })
              setCodes(result.codes)
            } catch (cause) {
              setError(cause instanceof Error ? cause.message : "Could not generate codes")
            } finally {
              setPending(false)
            }
          }}
        >
          {pending ? "Generating…" : "Generate recovery codes"}
        </Button>
      </Card>
    </main>
  )
}

interface AdminAuthSettings {
  registrationMode: "open" | "closed"
  oauthProvider: "google" | "oidc"
  oidcEnabled: boolean
  oidcIssuer: string
  oidcClientId: string
  oidcDisplayName: string
  oidcScopes: string
  oidcAutoRegister: boolean
  hasClientSecret: boolean
  googleCallbackUrl: string
  oidcCallbackUrl: string
}

function AdminRecoveryScreen() {
  const token = new URLSearchParams(window.location.search).get("token") ?? ""
  useEffect(() => {
    if (token) window.history.replaceState({}, document.title, "/recover/admin")
  }, [token])
  const recovery = useQuery({
    queryKey: ["admin-recovery", token],
    queryFn: () =>
      api<{ email: string; expiresAt: string }>("/v1/auth/admin-recovery/inspect", {
        method: "POST",
        body: JSON.stringify({ token }),
      }),
    retry: false,
    enabled: token.length > 0,
  })
  const [complete, setComplete] = useState(false)
  const reset = useMutation({
    mutationFn: (password: string) =>
      api("/v1/auth/admin-recovery/password", {
        method: "POST",
        body: JSON.stringify({ token, password }),
      }),
    onSuccess: () => setComplete(true),
  })

  return (
    <main className="grid min-h-screen place-items-center px-5">
      <Card className="w-full max-w-md p-7">
        <Shield className="mb-5 text-amber-400" />
        <h1 className="font-display text-2xl font-semibold">Local account recovery</h1>
        {complete ? (
          <>
            <p className="mt-3 text-sm leading-6 text-zinc-400">
              Local password access has been restored and existing sessions were revoked.
            </p>
            <a className="mt-5 inline-flex text-sm font-medium text-amber-300" href="/">
              Return to sign in
            </a>
          </>
        ) : recovery.isLoading ? (
          <p className="mt-3 text-sm text-zinc-400">Validating this one-time link…</p>
        ) : recovery.isError || !token ? (
          <p className="mt-3 text-sm text-red-300">
            This recovery link is invalid, expired, or has already been used.
          </p>
        ) : (
          <>
            <p className="mt-3 text-sm leading-6 text-zinc-400">
              Set a new local password for{" "}
              <span className="text-zinc-200">{recovery.data!.email}</span>. This link will be
              consumed and all existing sessions will be revoked.
            </p>
            <form
              className="mt-6 space-y-4"
              onSubmit={(event) => {
                event.preventDefault()
                reset.mutate(String(new FormData(event.currentTarget).get("password")))
              }}
            >
              <Input
                name="password"
                type="password"
                autoComplete="new-password"
                minLength={8}
                placeholder="New password"
                required
              />
              {reset.error && <p className="text-sm text-red-300">{reset.error.message}</p>}
              <Button className="w-full" disabled={reset.isPending}>
                {reset.isPending ? "Restoring…" : "Restore local login"}
              </Button>
            </form>
          </>
        )}
      </Card>
    </main>
  )
}

function AdminScreen() {
  const settings = useQuery({
    queryKey: ["admin-auth"],
    queryFn: () => api<AdminAuthSettings>("/v1/admin/auth"),
  })
  const [message, setMessage] = useState("")
  const [oauthProvider, setOauthProvider] = useState<"google" | "oidc">("google")
  useEffect(() => {
    if (settings.data) setOauthProvider(settings.data.oauthProvider)
  }, [settings.data])
  const save = useMutation({
    mutationFn: (values: Record<string, unknown>) =>
      api<{ saved: boolean; restartRequired: boolean }>("/v1/admin/auth", {
        method: "PUT",
        body: JSON.stringify(values),
      }),
    onSuccess: async () => {
      setMessage("Saved. Restart the conduit server to apply authentication changes.")
      await settings.refetch()
    },
  })

  if (settings.isLoading) return <CenteredMessage>Loading instance administration…</CenteredMessage>
  if (settings.isError) {
    return (
      <CenteredMessage>
        This page is only available to the instance owner.{" "}
        <a className="text-amber-300" href="/">
          Return to conduit
        </a>
      </CenteredMessage>
    )
  }
  const value = settings.data!
  return (
    <main className="mx-auto min-h-screen w-full max-w-3xl px-5 py-10">
      <a className="text-sm text-zinc-400 hover:text-white" href="/">
        ← Back to conduit
      </a>
      <div className="mt-6 flex items-center gap-3">
        <Shield className="text-amber-400" />
        <div>
          <h1 className="font-display text-3xl font-semibold">Instance authentication</h1>
          <p className="text-sm text-zinc-400">Owner-only settings for account access.</p>
        </div>
      </div>
      <Card className="mt-8 p-7">
        <form
          className="space-y-6"
          onSubmit={(event) => {
            event.preventDefault()
            setMessage("")
            const data = new FormData(event.currentTarget)
            save.mutate({
              registrationMode: String(data.get("registrationMode")),
              oauthProvider: String(data.get("oauthProvider")),
              oidcEnabled: data.has("oidcEnabled"),
              oidcIssuer: String(data.get("oidcIssuer")),
              oidcClientId: String(data.get("oidcClientId")),
              oidcClientSecret: String(data.get("oidcClientSecret")),
              oidcDisplayName: String(data.get("oidcDisplayName")),
              oidcScopes: String(data.get("oidcScopes")),
              oidcAutoRegister: data.has("oidcAutoRegister"),
            })
          }}
        >
          <label className="block text-sm text-zinc-300">
            Local account registration
            <select
              name="registrationMode"
              defaultValue={value.registrationMode}
              className="mt-2 h-11 w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3"
            >
              <option value="closed">Owner setup only / closed</option>
              <option value="open">Open registration</option>
            </select>
          </label>
          <label className="flex items-center gap-3 text-sm">
            <input name="oidcEnabled" type="checkbox" defaultChecked={value.oidcEnabled} />
            Enable OAuth login
          </label>
          <label className="block text-sm text-zinc-300">
            Login provider
            <select
              name="oauthProvider"
              value={oauthProvider}
              onChange={(event) => setOauthProvider(event.target.value as "google" | "oidc")}
              className="mt-2 h-11 w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3"
            >
              <option value="google">Google</option>
              <option value="oidc">Custom OpenID Connect</option>
            </select>
          </label>
          {oauthProvider === "google" ? (
            <div className="rounded-xl border border-zinc-800 bg-zinc-950 p-4 text-sm">
              <p className="font-medium text-zinc-200">Google defaults</p>
              <dl className="mt-3 grid gap-2 text-xs sm:grid-cols-2">
                <div>
                  <dt className="text-zinc-500">Login button</dt>
                  <dd className="mt-1">Continue with Google</dd>
                </div>
                <div>
                  <dt className="text-zinc-500">Requested access</dt>
                  <dd className="mt-1">Email address only</dd>
                </div>
              </dl>
              <input type="hidden" name="oidcDisplayName" value="Continue with Google" />
              <input type="hidden" name="oidcScopes" value="openid email" />
            </div>
          ) : (
            <div className="grid gap-4 sm:grid-cols-2">
              <Input
                name="oidcDisplayName"
                defaultValue={value.oidcDisplayName}
                placeholder="Button label"
                required
              />
              <Input
                name="oidcScopes"
                defaultValue={value.oidcScopes}
                placeholder="openid email"
                required
              />
            </div>
          )}
          {oauthProvider === "oidc" && (
            <Input
              name="oidcIssuer"
              defaultValue={value.oidcIssuer}
              placeholder="https://id.example.com/.well-known/openid-configuration"
            />
          )}
          {oauthProvider === "google" && <input type="hidden" name="oidcIssuer" value="" />}
          <Input name="oidcClientId" defaultValue={value.oidcClientId} placeholder="Client ID" />
          <Input
            name="oidcClientSecret"
            type="password"
            placeholder={
              value.hasClientSecret
                ? "Client secret saved — leave blank to keep it"
                : "Client secret"
            }
          />
          <label className="flex items-center gap-3 text-sm">
            <input
              name="oidcAutoRegister"
              type="checkbox"
              defaultChecked={value.oidcAutoRegister}
            />
            Automatically create accounts for new OAuth users
          </label>
          <div className="rounded-xl bg-zinc-950 p-4">
            <p className="text-xs text-zinc-400">OIDC callback URL</p>
            <code className="mt-1 block overflow-x-auto text-xs text-zinc-300">
              {oauthProvider === "google" ? value.googleCallbackUrl : value.oidcCallbackUrl}
            </code>
          </div>
          <p className="text-xs leading-5 text-zinc-400">
            Saving does not activate a provider immediately. Restart the conduit server, then sign
            out or use a private browser window to see the login button.
          </p>
          {message && <p className="text-sm text-amber-300">{message}</p>}
          {save.error && <p className="text-sm text-red-400">{save.error.message}</p>}
          <Button disabled={save.isPending}>{save.isPending ? "Saving…" : "Save settings"}</Button>
        </form>
      </Card>
    </main>
  )
}

function CenteredMessage({ children }: { children: React.ReactNode }) {
  return (
    <main className="grid min-h-screen place-items-center px-6 text-center text-zinc-400">
      {children}
    </main>
  )
}
