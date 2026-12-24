import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  ArrowDown,
  ArrowUp,
  BadgeInfo,
  Check,
  ChevronRight,
  Database,
  Download,
  ExternalLink,
  Eye,
  Film,
  Heart,
  KeyRound,
  Link2,
  LogOut,
  Palette,
  PlayCircle,
  Puzzle,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Upload,
  UserRound,
  Pencil,
  Plus,
  X,
  type LucideIcon,
} from "lucide-react"
import {
  api,
  apiErrorMessage,
  type Bootstrap,
  type HomeRowSetting,
  type InstalledAddon,
  type Profile,
} from "../lib/api"
import { API_URL, authClient } from "../lib/auth"
import { isDesktop, prepareNativeTextSave } from "../lib/desktop"
import {
  connectApiKey,
  disconnectIntegration,
  integrationsQueryKey,
  pollDeviceSignIn,
  startDeviceSignIn,
  syncIntegration,
  useIntegrations,
  type DeviceSignIn,
  type IntegrationProviderId,
  type IntegrationStatus,
} from "../lib/integrations"
import { withCollections } from "../lib/collections"
import { arrangeHomeRows, homeRowSettings, type HomeRow } from "../lib/home-rows"
import { playbackLanguages } from "../lib/languages"
import { isAccent, readPreferences, writePreferences, type DevicePreferences } from "../lib/preferences"
import { AccentPicker } from "./accent-picker"
import { serverDisplayName as formatServerDisplayName } from "../lib/server"
import { Button } from "./ui/button"
import { Input } from "./ui/input"
import type { AppSection } from "./app-sidebar"
import { MigrateSettings } from "./migrate-settings"
import { ParentalPinField } from "./pin-input"
import { PinSettings } from "./pin-settings"
import { RatingLimitField, limitForKids } from "./rating-limit"
import { KIDS_DESCRIPTION, markUnlocked } from "../lib/profile-lock"
import { canLimitRatings, ratingLimitFields } from "../lib/ratings"
import { AddonSourceRow } from "./addon-source"
import { CollectionsSettings } from "./collections-settings"
import { addonSource, newProfileAddonFields, type AddonChoice } from "../lib/addon-sharing"
import { PROFILE_COLORS, ProfileAvatar, ProfileColorPicker, avatarGradient } from "./profile-switcher"
import { PageHeader, pageClassName } from "./ui/page"
import { SwitchIndicator } from "./ui/switch"
import { Section } from "./ui/section"
import { TmdbCredit } from "./tmdb-credit"

export type SettingsPage =
  | "profile"
  | "account"
  | "appearance"
  | "content"
  | "playback"
  | "integrations"
  | "data"
  | "about"
  | "updates"
  | "advanced"

interface SettingsEntry {
  id: SettingsPage
  group: "Account" | "General" | "About" | "Advanced"
  title: string
  description: string
  keywords: string
  icon: LucideIcon
}

const settingsEntries: SettingsEntry[] = [
  {
    id: "updates",
    group: "About",
    title: "Updates",
    description: "Client and server versions",
    keywords: "stable nightly release version update",
    icon: Download,
  },
  {
    id: "profile",
    group: "Account",
    title: "Profile",
    description: "Identity and viewing profile",
    keywords: "name kids household",
    icon: UserRound,
  },
  {
    id: "account",
    group: "Account",
    title: "Account & security",
    description: "Password and recovery",
    keywords: "login oauth codes sign out",
    icon: ShieldCheck,
  },
  {
    id: "appearance",
    group: "General",
    title: "Appearance & layout",
    description: "Theme, motion, and display",
    keywords: "amoled black accent color poster titles labels animation language",
    icon: Palette,
  },
  {
    id: "content",
    group: "General",
    title: "Content & discovery",
    description: "Add-ons, catalogs, and search",
    keywords: "sources stremio home rows catalogs order rename hide",
    icon: Puzzle,
  },
  {
    id: "playback",
    group: "General",
    title: "Playback",
    description: "Player, subtitles, and behavior",
    keywords:
      "audio language autoplay volume resume stream source auto select forced still watching",
    icon: PlayCircle,
  },
  {
    id: "integrations",
    group: "General",
    title: "Integrations",
    description: "Connected media services",
    keywords: "trakt simkl mdblist scrobble sync watchlist history",
    icon: Link2,
  },
  {
    id: "data",
    group: "General",
    title: "Your data",
    description: "Import, export, and portability",
    keywords: "backup transfer json library history migrate stremio nuvio",
    icon: Database,
  },
  {
    id: "about",
    group: "About",
    title: "About conduit",
    description: "Project, privacy, and licenses",
    keywords: "contributors supporters attribution version",
    icon: BadgeInfo,
  },
  {
    id: "advanced",
    group: "Advanced",
    title: "Advanced settings",
    description: "Performance and diagnostics",
    keywords: "cache hardware read ahead debug server experimental webgpu hdr dolby vision",
    icon: SlidersHorizontal,
  },
]

const groups: SettingsEntry["group"][] = ["Account", "General", "About", "Advanced"]

function serverDisplayName(): string {
  return formatServerDisplayName(API_URL)
}

export function SettingsView({
  profile,
  profiles,
  addons,
  householdId,
  hasParentalPin,
  tmdbEnabled = false,
  tmdbListsEnabled = false,
  onSelectProfile,
  onNavigate,
  onSignedOut,
  initialPage = "profile",
  onPageChange,
}: {
  profile: Profile
  profiles: Profile[]
  /** Undefined while the profile's add-ons load. */
  addons: InstalledAddon[] | undefined
  householdId: string
  /** Undefined when the server has no PINs. */
  hasParentalPin?: boolean
  /** Whether the server can look things up on TMDB. Everything about TMDB stays hidden when not. */
  tmdbEnabled?: boolean
  tmdbListsEnabled?: boolean
  onSelectProfile: (profileId: string) => void
  onNavigate: (section: AppSection) => void
  onSignedOut: () => void
  initialPage?: SettingsPage
  onPageChange?: (page: SettingsPage) => void
}) {
  const [page, setPageState] = useState<SettingsPage>(initialPage)
  const setPage = (next: SettingsPage) => {
    setPageState(next)
    onPageChange?.(next)
  }
  const [query, setQuery] = useState("")
  const [preferences, setPreferences] = useState<DevicePreferences>(readPreferences)
  const [saved, setSaved] = useState(false)

  const update = <K extends keyof DevicePreferences>(key: K, value: DevicePreferences[K]) => {
    const next = { ...preferences, [key]: value }
    setPreferences(next)
    writePreferences(next)
    setSaved(true)
    window.setTimeout(() => setSaved(false), 1200)
  }

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return needle
      ? settingsEntries.filter((entry) =>
          `${entry.group} ${entry.title} ${entry.description} ${entry.keywords}`
            .toLowerCase()
            .includes(needle),
        )
      : settingsEntries
  }, [query])

  return (
    <main className={pageClassName}>
      <PageHeader
        title="Settings"
        description="Profiles, playback, and this device."
        actions={
          saved && (
            <span className="hidden items-center gap-2 text-xs text-emerald-300 sm:flex">
              <Check size={13} /> Saved on this device
            </span>
          )
        }
      />

      <div className="grid min-h-[calc(100vh-11rem)] gap-7 sm:grid-cols-[16rem_minmax(0,1fr)] lg:grid-cols-[18rem_minmax(0,1fr)] 2xl:grid-cols-[20rem_minmax(0,1fr)]">
        <aside className="border-b border-zinc-800 pb-5 sm:border-b-0 sm:border-r sm:pb-0 sm:pr-5 lg:pr-7">
          <div className="relative">
            <Search className="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" size={16} />
            <input
              className="h-10 w-full rounded-lg border border-zinc-800 bg-zinc-950 pl-10 pr-9 text-sm outline-none transition focus:border-amber-400/70 focus:ring-2 focus:ring-amber-400/15"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search settings"
              aria-label="Search settings"
            />
            {query && (
              <button
                className="absolute right-2 top-1/2 grid size-7 -translate-y-1/2 place-items-center rounded-lg text-zinc-400 hover:bg-zinc-800 hover:text-white"
                onClick={() => setQuery("")}
                aria-label="Clear settings search"
              >
                <X size={14} />
              </button>
            )}
          </div>

          <nav className="mt-4 pr-1" aria-label="Settings categories">
            {groups.map((group) => {
              const entries = filtered.filter((entry) => entry.group === group)
              if (!entries.length) return null
              return (
                <div className="mb-5" key={group}>
                  <p className="mb-1.5 px-3 text-xs font-medium text-zinc-500">
                    {group}
                  </p>
                  <div className="space-y-1">
                    {entries.map((entry) => (
                      <SettingsNavItem
                        key={entry.id}
                        entry={entry}
                        active={page === entry.id}
                        onClick={() => setPage(entry.id)}
                      />
                    ))}
                  </div>
                </div>
              )
            })}
            {!filtered.length && (
              <p className="px-3 py-8 text-center text-sm text-zinc-500">
                No settings match “{query}”.
              </p>
            )}
          </nav>
        </aside>

        <section className="min-w-0">

          <div className="w-full">
            {page === "profile" && (
              <ProfileSettings
                profile={profile}
                profiles={profiles}
                householdId={householdId}
                hasParentalPin={hasParentalPin}
                tmdbEnabled={tmdbEnabled}
                onSelectProfile={onSelectProfile}
              />
            )}
            {page === "account" && <AccountSettings onSignedOut={onSignedOut} />}
            {page === "appearance" && (
              <AppearanceSettings preferences={preferences} update={update} />
            )}
            {page === "content" && (
              <ContentSettings
                profile={profile}
                addons={addons}
                tmdbListsEnabled={tmdbListsEnabled}
                onAddons={() => onNavigate("addons")}
              />
            )}
            {page === "playback" && <PlaybackSettings preferences={preferences} update={update} />}
            {page === "integrations" && <IntegrationsSettings profile={profile} />}
            {page === "data" && (
              <DataSettings
                profile={profile}
                preferences={preferences}
                onPreferences={setPreferences}
              />
            )}
            {page === "updates" && (
              <button
                className="border border-white px-3 py-2 text-white"
                onClick={() => onNavigate("updates")}
              >
                Open updates
              </button>
            )}
            {page === "about" && <AboutSettings tmdbEnabled={tmdbEnabled} />}
            {page === "advanced" && (
              <AdvancedSettings preferences={preferences} update={update} profile={profile} />
            )}
          </div>
        </section>
      </div>
    </main>
  )
}

function SettingsNavItem({
  entry,
  active,
  onClick,
}: {
  entry: SettingsEntry
  active: boolean
  onClick: () => void
}) {
  const Icon = entry.icon
  return (
    <button
      className={`group flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left transition ${active ? "bg-amber-400/12 text-zinc-100 ring-1 ring-inset ring-amber-400/10" : "text-zinc-400 hover:bg-white/[.045] hover:text-zinc-100"}`}
      onClick={onClick}
      aria-current={active ? "page" : undefined}
    >
      <Icon
        className={active ? "text-amber-300" : "text-zinc-500 group-hover:text-zinc-400"}
        size={17}
      />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm font-medium">{entry.title}</span>
        <span className="mt-0.5 block truncate text-xs text-zinc-400">{entry.description}</span>
      </span>
      <ChevronRight className={active ? "text-amber-400/70" : "text-zinc-600"} size={15} />
    </button>
  )
}

function ProfileSettings({
  profile,
  profiles,
  householdId,
  hasParentalPin,
  tmdbEnabled,
  onSelectProfile,
}: {
  profile: Profile
  profiles: Profile[]
  householdId: string
  hasParentalPin?: boolean
  tmdbEnabled: boolean
  onSelectProfile: (profileId: string) => void
}) {
  const [editing, setEditing] = useState<Profile | null>(profile)
  const current = editing && (profiles.find(({ id }) => id === editing.id) ?? editing)
  return (
    <div className="space-y-7">
      <Section bare title="Profiles" description="Create a new space or choose one to customize.">
        <div className="grid grid-cols-[repeat(auto-fill,minmax(16rem,1fr))] gap-3">
          {profiles.map((candidate) => (
            <button
              key={candidate.id}
              className={`flex items-center gap-3 rounded-xl border p-3 text-left transition ${editing?.id === candidate.id ? "border-amber-400/60 bg-zinc-900" : "border-zinc-800 bg-zinc-900 hover:border-zinc-700"}`}
              onClick={() => setEditing(candidate)}
            >
              <ProfileAvatar profile={candidate} className="size-11" />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-semibold">{candidate.name}</span>
                <span className="mt-1 block text-xs text-zinc-400">
                  {candidate.isKids
                    ? "Kids profile"
                    : addonSource(candidate, profiles)
                      ? `Uses ${addonSource(candidate, profiles)!.name}'s add-ons`
                      : "Personal profile"}
                </span>
              </span>
              <Pencil size={14} className="text-zinc-500" />
            </button>
          ))}
          <button
            className="flex items-center gap-3 rounded-xl border border-dashed border-zinc-700 p-3 text-left text-zinc-400 transition hover:border-amber-400/40 hover:bg-amber-400/5 hover:text-white"
            onClick={() => setEditing(null)}
          >
            <span className="grid size-11 place-items-center rounded-full bg-zinc-800">
              <Plus size={18} />
            </span>
            <span>
              <span className="block text-sm font-semibold">Add profile</span>
              <span className="mt-1 block text-xs text-zinc-500">Create another space</span>
            </span>
          </button>
        </div>
      </Section>
      <ProfileEditorForm
        key={editing?.id ?? "new"}
        editing={current}
        activeProfileId={profile.id}
        profiles={profiles}
        householdId={householdId}
        hasParentalPin={hasParentalPin}
        canLimit={canLimitRatings(profile, tmdbEnabled)}
        onSelectProfile={onSelectProfile}
      />
      {hasParentalPin !== undefined && (
        <PinSettings
          profile={current}
          activeProfileId={profile.id}
          profiles={profiles}
          householdId={householdId}
          hasParentalPin={hasParentalPin}
        />
      )}
    </div>
  )
}

function ProfileEditorForm({
  editing,
  activeProfileId,
  profiles,
  householdId,
  hasParentalPin,
  canLimit,
  onSelectProfile,
}: {
  editing: Profile | null
  activeProfileId: string
  profiles: Profile[]
  householdId: string
  hasParentalPin?: boolean
  canLimit: boolean
  onSelectProfile: (profileId: string) => void
}) {
  const queryClient = useQueryClient()
  const [name, setName] = useState(editing?.name ?? "")
  const [isKids, setIsKids] = useState(editing?.isKids ?? false)
  const [parentalPin, setParentalPin] = useState("")
  const [limit, setLimit] = useState(editing?.ratingLimit ?? null)
  const limits = canLimit ? ratingLimitFields({ isKids, limit }, editing) : {}
  const needsPin =
    Boolean(hasParentalPin) &&
    (!editing || isKids !== editing.isKids || limits.ratingLimit !== undefined)
  const [newAddons, setNewAddons] = useState<AddonChoice>(null)
  // Null keeps the profile's generated gradient, so an unedited profile previews as it appears elsewhere.
  const [avatarColor, setAvatarColor] = useState<string | null>(
    editing ? (editing.avatarColor ?? null) : PROFILE_COLORS[0]!,
  )
  const [avatarUrl, setAvatarUrl] = useState(editing?.avatarUrl ?? "")
  const [avatarMode, setAvatarMode] = useState<"color" | "image">(
    editing?.avatarUrl ? "image" : "color",
  )
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const preview: Profile = {
    id: editing?.id ?? "new",
    name: name.trim() || "New profile",
    isKids,
    avatarColor: avatarMode === "color" ? avatarColor : null,
    avatarUrl: avatarMode === "image" ? avatarUrl.trim() || null : null,
  }

  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const cleanUrl = avatarMode === "image" ? avatarUrl.trim() : ""
    if (cleanUrl && !/^https?:\/\//i.test(cleanUrl)) {
      setError("Avatar URL must begin with http:// or https://")
      return
    }
    setPending(true)
    setError("")
    try {
      const body = {
        name: name.trim(),
        isKids,
        ...limits,
        ...(needsPin ? { currentPin: parentalPin } : {}),
        avatarColor: avatarMode === "color" ? avatarColor : null,
        avatarUrl: cleanUrl || null,
      }
      const result = editing
        ? await api<{ profile: Profile }>(`/v1/profiles/${editing.id}`, {
            method: "PATCH",
            body: JSON.stringify(body),
          })
        : await api<{ profile: Profile }>(`/v1/households/${householdId}/profiles`, {
            method: "POST",
            body: JSON.stringify({
              ...body,
              ...newProfileAddonFields(newAddons, profiles),
              // Create rejects null; omitting the color keeps the generated gradient.
              avatarColor: avatarMode === "color" ? (avatarColor ?? undefined) : undefined,
              avatarUrl: cleanUrl || undefined,
            }),
          })
      if (needsPin && editing?.id === activeProfileId) markUnlocked(result.profile)
      await queryClient.invalidateQueries({ queryKey: ["bootstrap"] })
      if (!editing) {
        onSelectProfile(result.profile.id)
        markUnlocked(result.profile)
      }
      setParentalPin("")
    } catch (cause) {
      setError(apiErrorMessage(cause, "Unable to save profile"))
    } finally {
      setPending(false)
    }
  }

  return (
    <Section
      className="max-w-[44rem]"
      title={editing ? "Edit profile" : "Add profile"}
      description="Profile appearance and add-on behavior sync across devices."
    >
      <form
        className="grid items-start gap-6 p-5 sm:grid-cols-[5rem_minmax(0,36rem)]"
        onSubmit={save}
      >
        <div className="flex justify-center sm:justify-start">
          <ProfileAvatar profile={preview} className="size-20 text-3xl" />
        </div>
        <div className="space-y-5">
          <label className="block text-sm font-medium text-zinc-300">
            Profile name
            <Input
              className="mt-2"
              maxLength={80}
              value={name}
              onChange={(event) => setName(event.target.value)}
              required
            />
          </label>
          <div className="grid gap-3">
            <ProfileOptionCard
              title="Kids profile"
              description={KIDS_DESCRIPTION}
              checked={isKids}
              onChange={(next) => {
                setIsKids(next)
                setLimit(limitForKids(next))
              }}
            />
            <RatingLimitField
              value={limit}
              isKids={isKids}
              available={canLimit}
              onChange={setLimit}
            />
            {needsPin && <ParentalPinField value={parentalPin} onChange={setParentalPin} />}
            {editing ? (
              <AddonSourceRow target={editing} profiles={profiles} />
            ) : (
              <AddonSourceRow
                target={null}
                profiles={profiles}
                choice={newAddons}
                onChoose={setNewAddons}
              />
            )}
          </div>
          <div>
            <p className="text-sm font-medium text-zinc-300">Avatar</p>
            <div className="mt-2 inline-flex h-10 items-center rounded-lg border border-zinc-800 bg-zinc-950 p-1">
              <button
                type="button"
                className={`h-8 rounded-md px-3 text-sm ${avatarMode === "color" ? "bg-zinc-800 text-white" : "text-zinc-400 hover:text-white"}`}
                onClick={() => setAvatarMode("color")}
              >
                Profile color
              </button>
              <button
                type="button"
                className={`h-8 rounded-md px-3 text-sm ${avatarMode === "image" ? "bg-zinc-800 text-white" : "text-zinc-400 hover:text-white"}`}
                onClick={() => setAvatarMode("image")}
              >
                Custom image
              </button>
            </div>
          </div>
          {avatarMode === "color" ? (
            <ProfileColorPicker
              value={avatarColor}
              onChange={setAvatarColor}
              // A new profile's gradient comes from the id the server assigns, so there is nothing to preview yet.
              onReset={editing ? () => setAvatarColor(null) : undefined}
              defaultBackground={avatarGradient(preview.id)}
            />
          ) : (
            <label className="block text-sm font-medium text-zinc-300">
              Custom image URL
              <Input
                className="mt-2 max-w-2xl"
                type="url"
                placeholder="https://example.com/avatar.png"
                value={avatarUrl}
                onChange={(event) => setAvatarUrl(event.target.value)}
              />
            </label>
          )}
          {error && <p className="text-sm text-red-400">{error}</p>}
          <Button disabled={pending || !name.trim() || (needsPin && parentalPin.length < 4)}>
            {pending ? "Saving…" : editing ? "Save changes" : "Create profile"}
          </Button>
        </div>
      </form>
    </Section>
  )
}

function ProfileOptionCard({
  title,
  description,
  checked,
  onChange,
}: {
  title: string
  description: string
  checked: boolean
  onChange: (value: boolean) => void
}) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-4 py-1">
      <span>
        <span className="block text-sm font-medium text-zinc-200">{title}</span>
        <span className="mt-0.5 block text-xs leading-5 text-zinc-400">{description}</span>
      </span>
      <input
        className="peer sr-only"
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      <SwitchIndicator checked={checked} />
    </label>
  )
}

function AppearanceSettings({ preferences, update }: PreferencePageProps) {
  return (
    <div className="grid items-start gap-7 2xl:grid-cols-2">
      <Section title="Theme">
        <SettingRow
          icon={Palette}
          title="Theme"
          description="Choose how conduit follows your desktop appearance"
        >
          <Select
            value={preferences.theme}
            onChange={(value) => update("theme", value as DevicePreferences["theme"])}
            options={[
              ["dark", "conduit dark"],
              ["system", "System default"],
            ]}
          />
        </SettingRow>
        <Divider />
        <SettingToggle
          label="AMOLED black"
          description="Use pure black backgrounds throughout the app."
          checked={preferences.amoledBlack}
          onChange={(value) => update("amoledBlack", value)}
        />
        <Divider />
        <SettingRow
          icon={Palette}
          title="Accent color"
          description="Buttons, progress, and highlights"
        >
          <AccentPicker value={preferences.accent} onChange={(value) => update("accent", value)} />
        </SettingRow>
      </Section>
      <Section title="Display">
        <SettingToggle
          label="Poster titles"
          description="Show titles under posters."
          checked={preferences.posterTitles}
          onChange={(value) => update("posterTitles", value)}
        />
        <Divider />
        <SettingToggle
          label="Ratings on posters"
          description="Show the IMDb rating when a catalog includes it."
          checked={preferences.posterRatings}
          onChange={(value) => update("posterRatings", value)}
        />
        <Divider />
        <SettingToggle
          label="Home banner"
          description="Show one large title at the top of Home."
          checked={preferences.homeHero}
          onChange={(value) => update("homeHero", value)}
        />
        <Divider />
        <SettingToggle
          label="Trailers on hover"
          description="Play a muted YouTube trailer when the pointer rests on a poster."
          checked={preferences.posterTrailers}
          onChange={(value) => update("posterTrailers", value)}
        />
        <Divider />
        <SettingToggle
          label="Reduce animations"
          description="Use simpler transitions and less interface motion."
          checked={preferences.reducedMotion}
          onChange={(value) => update("reducedMotion", value)}
        />
        <Divider />
        <SettingRow
          icon={Eye}
          title="App language"
          description="conduit currently follows your system language"
        >
          <span className="text-sm text-zinc-400">System default</span>
        </SettingRow>
      </Section>
    </div>
  )
}

function PlaybackSettings({ preferences, update }: PreferencePageProps) {
  return (
    <div className="grid items-start gap-7 2xl:grid-cols-2">
      <div className="space-y-7">
        <Section title="Player">
          <SettingRow
            icon={PlayCircle}
            title="Resume behavior"
            description="What to do when opening something partially watched"
          >
            <Select
              value={preferences.resumeBehavior}
              onChange={(value) =>
                update("resumeBehavior", value as DevicePreferences["resumeBehavior"])
              }
              options={[
                ["ask", "Ask every time"],
                ["always", "Always resume"],
                ["restart", "Start over"],
              ]}
            />
          </SettingRow>
          <Divider />
          <SettingToggle
            label="Auto-select saved streams"
            description="Reuse the last selected stream when it is available."
            checked={preferences.autoSelectSavedStreams}
            onChange={(value) => update("autoSelectSavedStreams", value)}
          />
          <Divider />
          <SettingToggle
            label="Skip intro and outro"
            description="Show community-sourced skip controls when timestamps are available."
            checked={preferences.skipSegments}
            onChange={(value) => update("skipSegments", value)}
          />
          <Divider />
          <SettingRow
            icon={PlayCircle}
            title="Skip button placement"
            description="Place skip controls at the bottom-left or bottom-right"
          >
            <Select
              value={preferences.skipButtonPlacement}
              onChange={(value) =>
                update("skipButtonPlacement", value as DevicePreferences["skipButtonPlacement"])
              }
              options={[
                ["left", "Left"],
                ["right", "Right"],
              ]}
            />
          </SettingRow>
          <Divider />
          <RangeRow
            label="Default volume"
            description="Starting player volume"
            value={preferences.volume}
            min={0}
            max={100}
            suffix="%"
            onChange={(value) => update("volume", value)}
          />
        </Section>
        <Section title="Autoplay">
          <SettingToggle
            label="Automatically continue playback"
            description="Start the next queued item or episode when playback ends."
            checked={preferences.autoplay}
            onChange={(value) => update("autoplay", value)}
          />
          <Divider />
          <SettingToggle
            label="Ask if I'm still watching"
            description="Stop after three episodes in a row with no input."
            checked={preferences.askStillWatching}
            onChange={(value) => update("askStillWatching", value)}
          />
        </Section>
      </div>
      <Section title="Audio & subtitles">
        <SettingRow
          icon={Film}
          title="Preferred audio language"
          description="Automatically select a matching audio track"
        >
          <LanguageSelect
            value={preferences.audioLanguage}
            onChange={(value) => update("audioLanguage", value)}
          />
        </SettingRow>
        <Divider />
        <SettingRow
          icon={Film}
          title="Primary subtitle language"
          description="Automatically select this language first"
        >
          <LanguageSelect
            value={preferences.subtitleLanguage}
            label="Primary subtitle language"
            onChange={(value) => update("subtitleLanguage", value)}
          />
        </SettingRow>
        <Divider />
        <SettingRow
          icon={Film}
          title="Secondary subtitle language"
          description="Used when the primary language is unavailable"
        >
          <LanguageSelect
            value={preferences.secondarySubtitleLanguage ?? ""}
            label="Secondary subtitle language"
            allowNone
            onChange={(value) => update("secondarySubtitleLanguage", value || null)}
          />
        </SettingRow>
        <Divider />
        <SettingToggle
          label="Forced subtitles only"
          description="Only show subtitles for dialogue in another language."
          checked={preferences.forcedSubtitlesOnly}
          onChange={(value) => update("forcedSubtitlesOnly", value)}
        />
        <Divider />
        <SettingToggle
          label="Subtitle outline"
          description="Add a dark edge for readability on bright scenes."
          checked={preferences.subtitleOutline}
          onChange={(value) => update("subtitleOutline", value)}
        />
        <Divider />
        <RangeRow
          label="Subtitle size"
          description="Scale subtitles relative to their authored size"
          value={preferences.subtitleSize}
          min={75}
          max={200}
          suffix="%"
          onChange={(value) => update("subtitleSize", value)}
        />
        <Divider />
        <RangeRow
          label="Subtitle position"
          description="Vertical position within the player"
          value={preferences.subtitlePosition}
          min={10}
          max={100}
          suffix="%"
          onChange={(value) => update("subtitlePosition", value)}
        />
      </Section>
    </div>
  )
}

function ContentSettings({
  profile,
  addons,
  tmdbListsEnabled,
  onAddons,
}: {
  profile: Profile
  addons: InstalledAddon[] | undefined
  tmdbListsEnabled: boolean
  onAddons: () => void
}) {
  return (
    <div className="grid gap-7 2xl:grid-cols-2">
      <Section title="Sources">
        <button
          className="flex w-full items-center gap-4 p-5 text-left transition hover:bg-white/[.035]"
          onClick={onAddons}
        >
          <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-zinc-800 text-zinc-400">
            <Puzzle size={17} />
          </div>
          <div className="min-w-0 flex-1">
            <p className="text-sm font-medium text-zinc-200">Add-ons</p>
            <p className="mt-1 text-xs leading-5 text-zinc-400">
              Install, order, and manage Stremio add-ons.
            </p>
          </div>
          <ChevronRight className="text-zinc-500" size={17} />
        </button>
      </Section>
      {addons && profile.collections && (
        <CollectionsSettings
          key={`collections:${profile.id}`}
          profile={profile}
          addons={addons}
          tmdbListsEnabled={tmdbListsEnabled}
        />
      )}
      {addons && (
        // A new or deleted collection is a row that appears or goes.
        <HomeRowsSettings
          key={`${profile.id}:${JSON.stringify(profile.collections?.map(({ id, name }) => [id, name]))}`}
          profile={profile}
          addons={withCollections(addons, profile.collections)}
        />
      )}
    </div>
  )
}

/** Edits the profile's home catalog rows. Every change saves to the server right away. */
function HomeRowsSettings({ profile, addons }: { profile: Profile; addons: InstalledAddon[] }) {
  const queryClient = useQueryClient()
  const [rows, setRows] = useState(() => arrangeHomeRows(addons, profile.homeRows))
  // One scope runs saves in order, so the last edit is the one that sticks.
  const mutationKey = ["home-rows", profile.id]
  const save = useMutation({
    mutationKey,
    scope: { id: `home-rows:${profile.id}` },
    mutationFn: (homeRows: HomeRowSetting[]) =>
      api(`/v1/profiles/${profile.id}`, {
        method: "PATCH",
        body: JSON.stringify({ homeRows }),
      }),
    // Home and a reopened editor read the new rows before the save finishes.
    onMutate: async (homeRows) => {
      await queryClient.cancelQueries({ queryKey: ["bootstrap"] })
      queryClient.setQueriesData<Bootstrap>({ queryKey: ["bootstrap"] }, (data) =>
        data
          ? {
              ...data,
              households: data.households.map((household) => ({
                ...household,
                profiles: household.profiles.map((candidate) =>
                  candidate.id === profile.id ? { ...candidate, homeRows } : candidate,
                ),
              })),
            }
          : data,
      )
    },
    // Refetching before the last queued save lands would bring back older rows.
    onSettled: () =>
      queryClient.isMutating({ mutationKey }) === 1
        ? queryClient.invalidateQueries({ queryKey: ["bootstrap"] })
        : undefined,
  })
  const saved = useRef(JSON.stringify(homeRowSettings(rows, profile.homeRows)))
  const commit = (next: HomeRow[]) => {
    setRows(next)
    const settings = homeRowSettings(next, profile.homeRows)
    // Leaving a title field unchanged should not save.
    if (JSON.stringify(settings) === saved.current) return
    saved.current = JSON.stringify(settings)
    save.mutate(settings)
  }
  const change = (index: number, values: Partial<HomeRow>) =>
    rows.map((row, current) => (current === index ? { ...row, ...values } : row))
  const move = (index: number, offset: number) => {
    const next = [...rows]
    next.splice(index + offset, 0, ...next.splice(index, 1))
    commit(next)
  }
  const shown = rows.filter((row) => row.enabled).length

  return (
    <Section title="Home rows">
      <div className="flex flex-wrap items-center justify-between gap-3 px-5 py-3">
        <p className="text-xs tabular-nums text-zinc-400">
          {shown} of {rows.length} shown
        </p>
        <div className="flex gap-1">
          <Button
            size="sm"
            variant="ghost"
            disabled={shown === rows.length}
            onClick={() => commit(rows.map((row) => ({ ...row, enabled: true })))}
          >
            Show all
          </Button>
          <Button
            size="sm"
            variant="ghost"
            disabled={shown === 0}
            onClick={() => commit(rows.map((row) => ({ ...row, enabled: false })))}
          >
            Hide all
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setRows(arrangeHomeRows(addons))
              saved.current = "[]"
              save.mutate([])
            }}
          >
            Reset
          </Button>
        </div>
      </div>
      {save.error && (
        <p role="alert" className="px-5 pb-3 text-sm text-red-400">
          {apiErrorMessage(save.error, "Unable to save home rows")}
        </p>
      )}
      {rows.length === 0 && (
        <p className="px-5 pb-4 text-sm text-zinc-400">No enabled add-on offers home catalogs.</p>
      )}
      {rows.map((row, index) => (
        <div key={row.key}>
          <Divider />
          <div className="flex items-center gap-3 px-5 py-2.5">
            <div className="flex shrink-0">
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`Move ${row.title} up`}
                disabled={index === 0}
                onClick={() => move(index, -1)}
              >
                <ArrowUp size={15} />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                className="size-8"
                aria-label={`Move ${row.title} down`}
                disabled={index === rows.length - 1}
                onClick={() => move(index, 1)}
              >
                <ArrowDown size={15} />
              </Button>
            </div>
            <div className={`min-w-0 flex-1 ${row.enabled ? "" : "opacity-50"}`}>
              <input
                className="-mx-1.5 w-full rounded-md bg-transparent px-1.5 py-1 text-sm font-medium text-zinc-200 outline-none transition hover:bg-white/[.04] focus:bg-zinc-950 focus:ring-1 focus:ring-amber-400/60"
                value={row.title}
                placeholder={row.defaultTitle}
                aria-label={`Rename ${row.defaultTitle}`}
                maxLength={120}
                onChange={(event) => setRows(change(index, { title: event.target.value }))}
                onKeyDown={(event) => {
                  if (event.key === "Enter") event.currentTarget.blur()
                }}
                onBlur={() =>
                  commit(change(index, { title: row.title.trim() || row.defaultTitle }))
                }
              />
              <p className="truncate text-xs text-zinc-400">
                {row.title === row.defaultTitle
                  ? row.addonName
                  : `${row.addonName} · ${row.defaultTitle}`}
              </p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={row.enabled}
              aria-label={`Show ${row.title} on Home`}
              className="shrink-0 rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-300"
              onClick={() => commit(change(index, { enabled: !row.enabled }))}
            >
              <SwitchIndicator checked={row.enabled} />
            </button>
          </div>
        </div>
      ))}
    </Section>
  )
}

function IntegrationsSettings({ profile }: { profile: Profile }) {
  const integrations = useIntegrations(profile.id)
  const queryClient = useQueryClient()
  const syncedAt = integrations.data?.map((item) => item.connection?.lastSyncedAt).join()
  // Pulled history, watchlists, and playback land in the profile's progress and library.
  useEffect(() => {
    if (!syncedAt) return
    void queryClient.invalidateQueries({ queryKey: ["progress", profile.id] })
    void queryClient.invalidateQueries({ queryKey: ["library", profile.id] })
  }, [profile.id, queryClient, syncedAt])

  return (
    <div className="space-y-7">
      <Section title="Tracking">
        {integrations.isError && (
          <p className="p-5 text-sm text-red-300">
            {apiErrorMessage(integrations.error, "Unable to load integrations")}
          </p>
        )}
        {integrations.data?.map((integration, index) => (
          <div key={integration.id}>
            {index > 0 && <Divider />}
            <IntegrationRow profileId={profile.id} integration={integration} />
          </div>
        ))}
      </Section>
      <Section title="Add-ons">
        <InfoAction
          icon={Link2}
          title="Stremio add-ons"
          description="conduit uses the add-ons installed for your active profile directly."
        />
      </Section>
    </div>
  )
}

const INTEGRATION_SETUP: Record<IntegrationProviderId, string> = {
  trakt: "Set TRAKT_CLIENT_ID on the server to enable Trakt.",
  simkl: "Set SIMKL_CLIENT_ID on the server to enable Simkl.",
  mdblist: "",
}

const syncedAtFormat = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
})

function IntegrationRow({
  profileId,
  integration,
}: {
  profileId: string
  integration: IntegrationStatus
}) {
  const queryClient = useQueryClient()
  const [signIn, setSignIn] = useState<DeviceSignIn | null>(null)
  const [apiKey, setApiKey] = useState<string | null>(null)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const { id, connection } = integration
  const refresh = () => queryClient.invalidateQueries({ queryKey: integrationsQueryKey(profileId) })

  const run = async (action: () => Promise<unknown>, fallback: string) => {
    setPending(true)
    setError("")
    try {
      await action()
      await refresh()
    } catch (cause) {
      setError(apiErrorMessage(cause, fallback))
    } finally {
      setPending(false)
    }
  }

  // Poll at the interval the service asked for until the code is approved or expires.
  useEffect(() => {
    if (!signIn) return
    let cancelled = false
    let delay = signIn.interval * 1000
    let timer = 0
    const deadline = Date.now() + signIn.expiresIn * 1000
    const finish = (message = "") => {
      setSignIn(null)
      setError(message)
    }
    const poll = async () => {
      if (cancelled) return
      if (Date.now() > deadline) return finish("The code expired. Connect again to get a new one.")
      try {
        const { status } = await pollDeviceSignIn(profileId, id, signIn.handle)
        if (cancelled) return
        if (status === "authorized") {
          finish()
          await queryClient.invalidateQueries({ queryKey: integrationsQueryKey(profileId) })
          return
        }
        if (status === "expired") return finish("The code expired. Connect again to get a new one.")
        if (status === "denied") return finish("Access was denied.")
        if (status === "slow_down") delay += 5_000
      } catch (cause) {
        if (!cancelled) finish(apiErrorMessage(cause, "Sign-in failed"))
        return
      }
      timer = window.setTimeout(poll, delay)
    }
    timer = window.setTimeout(poll, delay)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [id, profileId, queryClient, signIn])

  const status = connection
    ? connection.lastSyncedAt
      ? `${connection.accountName} · synced ${syncedAtFormat.format(new Date(connection.lastSyncedAt))}`
      : connection.lastError
        ? connection.accountName
        : `${connection.accountName} · syncing`
    : integration.available
      ? "Scrobbles playback and syncs history, watchlist, and Continue Watching."
      : INTEGRATION_SETUP[id]

  return (
    <div className="p-5">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-center">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium text-zinc-200">{integration.name}</p>
          <p className="mt-1 text-xs leading-5 text-zinc-400">{status}</p>
          {(error || connection?.lastError) && (
            <p className="mt-1 text-xs leading-5 text-red-300">{error || connection?.lastError}</p>
          )}
        </div>
        <div className="flex shrink-0 gap-2">
          {connection ? (
            <>
              <Button
                size="sm"
                variant="secondary"
                disabled={pending}
                onClick={() =>
                  void run(async () => {
                    queryClient.setQueryData(
                      integrationsQueryKey(profileId),
                      (await syncIntegration(profileId, id)).integrations,
                    )
                  }, "Sync failed")
                }
              >
                Sync now
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={pending}
                onClick={() =>
                  void run(() => disconnectIntegration(profileId, id), "Unable to disconnect")
                }
              >
                Disconnect
              </Button>
            </>
          ) : signIn || apiKey !== null ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setSignIn(null)
                setApiKey(null)
              }}
            >
              Cancel
            </Button>
          ) : (
            <Button
              size="sm"
              disabled={!integration.available || pending}
              onClick={() =>
                integration.auth === "apiKey"
                  ? setApiKey("")
                  : void run(
                      async () => setSignIn(await startDeviceSignIn(profileId, id)),
                      "Unable to start sign-in",
                    )
              }
            >
              Connect
            </Button>
          )}
        </div>
      </div>
      {signIn && (
        <p className="mt-4 text-sm text-zinc-300">
          Enter <span className="font-mono font-semibold text-white">{signIn.userCode}</span> at{" "}
          <a
            className="text-amber-300 underline-offset-4 hover:underline"
            href={signIn.verificationUrl}
            target="_blank"
            rel="noreferrer"
          >
            {signIn.verificationUrl.replace(/^https?:\/\//, "")}
          </a>
        </p>
      )}
      {apiKey !== null && !connection && (
        <form
          className="mt-4 flex flex-col gap-2 sm:flex-row"
          onSubmit={(event) => {
            event.preventDefault()
            void run(async () => {
              await connectApiKey(profileId, id, apiKey.trim())
              setApiKey(null)
            }, "Unable to connect")
          }}
        >
          <Input
            className="sm:max-w-sm"
            type="password"
            autoComplete="off"
            placeholder="API key from mdblist.com/preferences"
            aria-label={`${integration.name} API key`}
            value={apiKey}
            onChange={(event) => setApiKey(event.target.value)}
            required
          />
          <Button type="submit" size="sm" className="h-10" disabled={pending || !apiKey.trim()}>
            Save
          </Button>
        </form>
      )}
    </div>
  )
}

function AboutSettings({ tmdbEnabled }: { tmdbEnabled: boolean }) {
  return (
    <div className="space-y-7">
      <Section title="About">
        <InfoAction
          icon={Heart}
          title="Supporters & contributors"
          description="conduit is open source and built by its community."
          href="https://github.com/davidvanderklay/conduit"
        />
        <Divider />
        <InfoAction
          icon={ShieldCheck}
          title="Privacy policy"
          description="Your account, profile, library, and viewing data stay on the server you choose."
          href="https://github.com/davidvanderklay/conduit#data-and-privacy-model"
        />
        <Divider />
        <InfoAction
          icon={BadgeInfo}
          title="Licenses & attribution"
          description="conduit is MIT licensed and includes open-source software listed in THIRD_PARTY_NOTICES.md."
          href="https://github.com/davidvanderklay/conduit/blob/main/THIRD_PARTY_NOTICES.md"
        />
      </Section>
      <Section title="Application">
        <div className="grid gap-4 p-5 text-sm sm:grid-cols-2">
          <Stat label="Application" value="conduit" />
          <Stat label="Client" value={isDesktop() ? "Desktop" : "Web"} />
        </div>
      </Section>
      {tmdbEnabled && <TmdbCredit />}
    </div>
  )
}

function AdvancedSettings({
  preferences,
  update,
  profile,
}: PreferencePageProps & { profile: Profile }) {
  return (
    <div className="space-y-7">
      <Section title="Startup">
        <SettingToggle
          label="Remember last profile"
          description="Return to the profile last used on this device."
          checked={preferences.rememberLastProfile}
          onChange={(value) => update("rememberLastProfile", value)}
        />
      </Section>
      <Section title="Performance">
        <SettingToggle
          label="Desktop hardware acceleration"
          description="Use the GPU decoder exposed by libmpv when available."
          checked={preferences.hardwareAcceleration}
          onChange={(value) => update("hardwareAcceleration", value)}
        />
        <Divider />
        <RangeRow
          label="Network read-ahead"
          description="Bounded temporary memory for smoother playback"
          value={preferences.readAheadSeconds}
          min={10}
          max={120}
          step={10}
          suffix="s"
          onChange={(value) => update("readAheadSeconds", value)}
        />
      </Section>
      {!isDesktop() && (
        <Section title="Experimental">
          <SettingToggle
            label="Advanced web player"
            description="Plays HDR, Dolby Vision, TrueHD, DTS, and other formats browsers can't play on their own. May be unstable."
            checked={preferences.webEngine}
            onChange={(value) => update("webEngine", value)}
          />
        </Section>
      )}
      <Section title="Cache">
        <InfoAction
          icon={Database}
          title="Continue Watching cache"
          description="Viewing progress comes directly from your server; there is no separate local cache to clear."
          muted
        />
      </Section>
      <Section title="Diagnostics">
        <SettingToggle
          label="Debug logging"
          description="Collect additional local diagnostic information."
          checked={preferences.debugLogging}
          onChange={(value) => update("debugLogging", value)}
        />
        <Divider />
        <div className="grid gap-4 p-5 text-sm sm:grid-cols-2">
          <Stat label="Client" value={isDesktop() ? "Desktop" : "Web"} />
          <Stat label="Profile" value={profile.name} />
          <Stat label="Server" value={serverDisplayName()} />
          <Stat label="Debug logging" value={preferences.debugLogging ? "Enabled" : "Disabled"} />
        </div>
      </Section>
    </div>
  )
}

interface PreferencePageProps {
  preferences: DevicePreferences
  update: <K extends keyof DevicePreferences>(key: K, value: DevicePreferences[K]) => void
}

function AccountSettings({ onSignedOut }: { onSignedOut: () => void }) {
  const [password, setPassword] = useState("")
  const [codes, setCodes] = useState<string[]>([])
  const [message, setMessage] = useState("")
  const methods = useQuery({
    queryKey: ["auth-methods"],
    queryFn: () =>
      api<{
        passwordEnabled: boolean
        linkedProviders: string[]
        configuredProviderName: string | null
      }>("/v1/auth/methods"),
  })
  const generateCodes = async () => {
    if (!window.confirm("Replace any existing recovery codes with a new set?")) return
    try {
      const result = await api<{ codes: string[] }>("/v1/auth/recovery-codes", { method: "POST" })
      setCodes(result.codes)
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Could not generate codes")
    }
  }
  return (
    <div className="space-y-7">
      <Section title="Status">
        <div className="flex items-center gap-4 p-5">
          <div className="grid size-10 place-items-center rounded-full bg-emerald-400/10 text-emerald-300">
            <ShieldCheck size={19} />
          </div>
          <div>
            <p className="font-medium">Signed in</p>
            <p className="mt-1 text-sm text-zinc-400">Server: {serverDisplayName()}</p>
          </div>
        </div>
      </Section>
      <Section title="Security">
        <div className="p-5">
          <div className="flex flex-wrap gap-2 text-xs">
            <Pill enabled={Boolean(methods.data?.passwordEnabled)}>
              Password {methods.data?.passwordEnabled ? "enabled" : "disabled"}
            </Pill>
            {methods.data?.linkedProviders.map((provider) => (
              <Pill enabled key={provider}>
                {provider} connected
              </Pill>
            ))}
          </div>
          {methods.data && !methods.data.passwordEnabled && (
            <form
              className="mt-5 flex max-w-xl gap-2"
              onSubmit={async (event) => {
                event.preventDefault()
                await api("/v1/auth/password-mode", {
                  method: "PUT",
                  body: JSON.stringify({ enabled: true, password }),
                })
                setPassword("")
                await methods.refetch()
              }}
            >
              <Input
                type="password"
                minLength={8}
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder="New local password"
                required
              />
              <Button>Enable</Button>
            </form>
          )}
          {methods.data?.passwordEnabled && methods.data.linkedProviders.length > 0 && (
            <Button
              className="mt-5"
              variant="destructive"
              onClick={async () => {
                if (!window.confirm("Disable local password login?")) return
                await api("/v1/auth/password-mode", {
                  method: "PUT",
                  body: JSON.stringify({ enabled: false }),
                })
                await methods.refetch()
              }}
            >
              Disable password
            </Button>
          )}
        </div>
        <Divider />
        <div className="p-5">
          <p className="font-medium">Recovery codes</p>
          <p className="mt-1 text-sm text-zinc-400">
            Each code works once. Generating a new set invalidates the old one.
          </p>
          {codes.length > 0 && (
            <pre className="mt-4 whitespace-pre-wrap rounded-xl border border-amber-900/40 bg-amber-950/20 p-4 text-xs leading-6 text-amber-200">
              {codes.join("\n")}
            </pre>
          )}
          <Button className="mt-4" variant="secondary" onClick={() => void generateCodes()}>
            <KeyRound size={15} /> Generate new codes
          </Button>
          {message && <p className="mt-3 text-sm text-red-400">{message}</p>}
        </div>
      </Section>
      <Section title="Session">
        <div className="p-5">
          <Button
            variant="destructive"
            onClick={async () => {
              const result = await authClient.signOut()
              if (!result.error) onSignedOut()
            }}
          >
            <LogOut size={15} /> Sign out
          </Button>
        </div>
      </Section>
    </div>
  )
}

function DataSettings({
  profile,
  preferences,
  onPreferences,
}: {
  profile: Profile
  preferences: DevicePreferences
  onPreferences: (value: DevicePreferences) => void
}) {
  const queryClient = useQueryClient()
  const [includeSecrets, setIncludeSecrets] = useState(false)
  const [importData, setImportData] = useState<Record<string, unknown> | null>(null)
  const [preview, setPreview] = useState<ImportPreview | null>(null)
  const [mode, setMode] = useState<"merge" | "replace">("merge")
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [importFilename, setImportFilename] = useState("")
  const chooseImport = async (file: File) => {
    setImportFilename(file.name)
    setBusy(true)
    setError("")
    try {
      if (file.size > 10 * 1024 * 1024) throw new Error("Import exceeds the 10 MiB limit")
      const data = JSON.parse(await file.text()) as Record<string, unknown>
      const result = await api<ImportPreview>(`/v1/profiles/${profile.id}/import/preview`, {
        method: "POST",
        body: JSON.stringify(data),
      })
      setImportData(data)
      setPreview(result)
    } catch (cause) {
      setImportData(null)
      setPreview(null)
      setError(cause instanceof Error ? cause.message : "Invalid import")
    } finally {
      setBusy(false)
    }
  }
  const exportProfile = async () => {
    const save = await prepareJsonSave(`conduit-${safeFilename(profile.name)}.json`)
    if (!save) return
    const data = await api<Record<string, unknown>>(
      `/v1/profiles/${profile.id}/export?includeSecrets=${includeSecrets}`,
    )
    data.preferences = preferences
    await save(data)
  }
  return (
    <div className="space-y-7">
      <Section title="Migrate" description="Bring a Stremio account or Nuvio profile into this profile.">
        <MigrateSettings profile={profile} onBackup={exportProfile} />
      </Section>
      <Section title="Export" description="Move this profile between conduit servers.">
        <div className="p-5">
          <p className="text-sm leading-6 text-zinc-400">
            Exports include the profile, library, watch history, add-on order, and device
            preferences.
          </p>
          <label className="mt-4 flex max-w-2xl cursor-pointer items-center justify-between gap-6 text-sm text-zinc-200">
            <span>
              Include add-on URLs
              <span className="mt-1 block text-xs text-warning-300">
                URLs can contain credentials. Store this file securely.
              </span>
            </span>
            <input
              className="peer sr-only"
              type="checkbox"
              checked={includeSecrets}
              onChange={(event) => setIncludeSecrets(event.target.checked)}
            />
            <SwitchIndicator checked={includeSecrets} />
          </label>
          <Button
            className="mt-5"
            variant="secondary"
            disabled={busy}
            onClick={async () => {
              setBusy(true)
              setError("")
              try {
                await exportProfile()
              } catch (cause) {
                setError(cause instanceof Error ? cause.message : "Export failed")
              } finally {
                setBusy(false)
              }
            }}
          >
            <Download size={15} /> Export profile
          </Button>
        </div>
      </Section>
      <Section title="Import" description="Preview changes before applying them.">
        <div className="p-5">
          <label className="flex max-w-3xl cursor-pointer items-center gap-4 rounded-xl border border-dashed border-zinc-700 bg-zinc-950/50 p-4 transition hover:border-amber-400/50 hover:bg-amber-400/[.03]">
            <span className="grid size-11 shrink-0 place-items-center rounded-xl bg-zinc-800 text-zinc-300">
              <Upload size={19} />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium text-zinc-200">
                {importFilename || "Choose a conduit export"}
              </span>
              <span className="mt-1 block text-xs text-zinc-400">
                JSON files up to 10 MiB · changes are previewed first
              </span>
            </span>
            <span className="rounded-lg bg-zinc-800 px-4 py-2 text-sm font-medium text-zinc-200">
              Browse
            </span>
            <input
              className="sr-only"
              type="file"
              accept="application/json,.json"
              onChange={(event) => {
                const file = event.target.files?.[0]
                if (file) void chooseImport(file)
              }}
            />
          </label>
          {preview && (
            <div className="mt-5 max-w-3xl rounded-xl border border-zinc-800 bg-zinc-950 p-4 text-sm">
              <p className="font-medium">{preview.profile.name}</p>
              <p className="mt-1 text-zinc-400">
                {preview.counts.library} library · {preview.counts.progress} history ·{" "}
                {preview.importableAddons}/{preview.counts.addons} add-ons importable
                {preview.counts.collections !== undefined &&
                  ` · ${preview.counts.collections} collections`}
              </p>
              {preview.warnings.map((warning) => (
                <p className="mt-2 text-warning-300" key={warning}>
                  {warning}
                </p>
              ))}
              <div className="mt-4 flex flex-wrap gap-3">
                <Select
                  value={mode}
                  onChange={(value) => setMode(value as "merge" | "replace")}
                  options={[
                    ["merge", "Merge with existing"],
                    ["replace", "Replace existing"],
                  ]}
                />
                <Button
                  variant={mode === "replace" ? "destructive" : "default"}
                  disabled={busy}
                  onClick={async () => {
                    if (!importData) return
                    setBusy(true)
                    try {
                      await api(`/v1/profiles/${profile.id}/import`, {
                        method: "POST",
                        body: JSON.stringify({ mode, data: importData }),
                      })
                      if (isRecord(importData.preferences)) {
                        const next = importedPreferences(preferences, importData.preferences)
                        onPreferences(next)
                        writePreferences(next)
                      }
                      await queryClient.invalidateQueries()
                      setPreview(null)
                      setImportData(null)
                      setImportFilename("")
                    } catch (cause) {
                      setError(cause instanceof Error ? cause.message : "Import failed")
                    } finally {
                      setBusy(false)
                    }
                  }}
                >
                  <Upload size={15} /> Import profile
                </Button>
              </div>
            </div>
          )}
        </div>
      </Section>
      {error && <p className="text-sm text-red-400">{error}</p>}
    </div>
  )
}

function Divider() {
  return <div className="mx-5 border-t border-zinc-800/80" />
}
function SettingRow({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: LucideIcon
  title: string
  description: string
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-4 p-5 sm:flex-row sm:items-center">
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-zinc-800/80 text-zinc-400">
          <Icon size={17} />
        </div>
        <div>
          <p className="text-sm font-medium text-zinc-200">{title}</p>
          <p className="mt-1 text-xs leading-5 text-zinc-400">{description}</p>
        </div>
      </div>
      <div className="shrink-0 sm:max-w-xs">{children}</div>
    </div>
  )
}
function SettingToggle({
  label,
  description,
  checked,
  onChange,
  defaultChecked,
  name,
}: {
  label: string
  description: string
  checked?: boolean
  onChange?: (value: boolean) => void
  defaultChecked?: boolean
  name?: string
}) {
  const [localChecked, setLocalChecked] = useState(defaultChecked ?? false)
  const enabled = checked ?? localChecked
  return (
    <label className="flex cursor-pointer items-center justify-between gap-6 p-5">
      <span>
        <span className="block text-sm font-medium text-zinc-200">{label}</span>
        <span className="mt-1 block text-xs leading-5 text-zinc-400">{description}</span>
      </span>
      <input
        className="peer sr-only"
        type="checkbox"
        name={name}
        checked={enabled}
        onChange={(event) => {
          setLocalChecked(event.target.checked)
          onChange?.(event.target.checked)
        }}
      />
      <SwitchIndicator checked={enabled} />
    </label>
  )
}
function RangeRow({
  label,
  description,
  value,
  min,
  max,
  step,
  suffix,
  onChange,
}: {
  label: string
  description: string
  value: number
  min: number
  max: number
  step?: number
  suffix: string
  onChange: (value: number) => void
}) {
  return (
    <div className="p-5">
      <div className="flex items-start justify-between gap-4">
        <div>
          <p className="text-sm font-medium text-zinc-200">{label}</p>
          <p className="mt-1 text-xs text-zinc-400">{description}</p>
        </div>
        <span className="rounded-lg bg-zinc-800 px-2.5 py-1 text-xs font-semibold tabular-nums text-zinc-300">
          {value}
          {suffix}
        </span>
      </div>
      <input
        className="mt-4 w-full accent-amber-400"
        type="range"
        value={value}
        min={min}
        max={max}
        step={step}
        onChange={(event) => onChange(Number(event.target.value))}
        aria-label={label}
      />
    </div>
  )
}
function Select({
  value,
  options,
  onChange,
  label,
}: {
  value: string
  label?: string
  options: string[][]
  onChange: (value: string) => void
}) {
  return (
    <select
      className="h-10 min-w-44 rounded-xl border border-zinc-700 bg-zinc-950 px-3 text-sm text-zinc-200 outline-none focus:border-amber-400"
      aria-label={label}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    >
      {options.map(([id, label]) => (
        <option value={id} key={id}>
          {label}
        </option>
      ))}
    </select>
  )
}
function LanguageSelect({
  value,
  onChange,
  allowNone = false,
  label,
}: {
  value: string
  onChange: (value: string) => void
  allowNone?: boolean
  label?: string
}) {
  return (
    <Select
      value={value}
      label={label}
      onChange={onChange}
      options={[
        ...(allowNone ? [["", "None"]] : []),
        ["auto", "System default"],
        ...playbackLanguages().map(({ code, name }) => [code, name]),
      ]}
    />
  )
}
function InfoAction({
  icon: Icon,
  title,
  description,
  href,
  muted,
}: {
  icon: LucideIcon
  title: string
  description: string
  href?: string
  muted?: boolean
}) {
  const content = (
    <>
      <div
        className={`grid size-9 shrink-0 place-items-center rounded-lg ${muted ? "bg-zinc-800/40 text-zinc-500" : "bg-zinc-800 text-zinc-400"}`}
      >
        <Icon size={17} />
      </div>
      <div className="min-w-0 flex-1">
        <p className={`text-sm font-medium ${muted ? "text-zinc-400" : "text-zinc-200"}`}>
          {title}
        </p>
        <p className="mt-1 text-xs leading-5 text-zinc-400">{description}</p>
      </div>
      {href && <ExternalLink className="text-zinc-500" size={16} />}
    </>
  )
  return href ? (
    <a
      className="flex items-center gap-4 p-5 transition hover:bg-white/[.025]"
      href={href}
      target="_blank"
      rel="noreferrer"
    >
      {content}
    </a>
  ) : (
    <div className="flex items-center gap-4 p-5">{content}</div>
  )
}
function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <p className="text-xs text-zinc-500">{label}</p>
      <p className="mt-1 truncate text-zinc-300">{value}</p>
    </div>
  )
}
function Pill({ enabled, children }: { enabled: boolean; children: ReactNode }) {
  return (
    <span
      className={`rounded-full px-2.5 py-1 ${enabled ? "bg-emerald-950 text-emerald-300" : "bg-zinc-800 text-zinc-400"}`}
    >
      {children}
    </span>
  )
}

interface ImportPreview {
  profile: { name: string; isKids: boolean }
  counts: { library: number; progress: number; addons: number; collections?: number }
  importableAddons: number
  warnings: string[]
}
type JsonSaver = (data: unknown) => Promise<void>
interface SaveFileHandle {
  createWritable(): Promise<{ write(data: Blob): Promise<void>; close(): Promise<void> }>
}
async function prepareJsonSave(filename: string): Promise<JsonSaver | null> {
  if (isDesktop()) {
    const save = await prepareNativeTextSave(filename)
    return save ? async (data) => save(JSON.stringify(data, null, 2)) : null
  }
  const picker = (
    window as Window & {
      showSaveFilePicker?: (options: {
        suggestedName: string
        types: Array<{ description: string; accept: Record<string, string[]> }>
      }) => Promise<SaveFileHandle>
    }
  ).showSaveFilePicker
  if (picker) {
    try {
      const handle = await picker.call(window, {
        suggestedName: filename,
        types: [
          { description: "conduit profile export", accept: { "application/json": [".json"] } },
        ],
      })
      return async (data) => {
        const writable = await handle.createWritable()
        await writable.write(jsonBlob(data))
        await writable.close()
      }
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return null
      throw error
    }
  }
  return async (data) => {
    const url = URL.createObjectURL(jsonBlob(data))
    const link = document.createElement("a")
    link.href = url
    link.download = filename
    link.click()
    URL.revokeObjectURL(url)
  }
}
function jsonBlob(data: unknown) {
  return new Blob([JSON.stringify(data, null, 2)], { type: "application/json" })
}
function safeFilename(value: string) {
  return (
    value
      .trim()
      .replace(/[^a-z0-9_-]+/gi, "-")
      .replace(/^-|-$/g, "") || "profile"
  )
}
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}
function importedPreferences(
  current: DevicePreferences,
  value: Record<string, unknown>,
): DevicePreferences {
  const next = { ...current }
  for (const key of ["audioLanguage", "subtitleLanguage"] as const)
    if (typeof value[key] === "string") next[key] = value[key]
  if (
    value.secondarySubtitleLanguage === null ||
    typeof value.secondarySubtitleLanguage === "string"
  )
    next.secondarySubtitleLanguage = value.secondarySubtitleLanguage || null
  for (const [key, min, max] of [
    ["subtitleSize", 75, 200],
    ["subtitlePosition", 10, 100],
    ["readAheadSeconds", 10, 120],
    ["volume", 0, 100],
  ] as const)
    if (typeof value[key] === "number" && Number.isFinite(value[key]))
      next[key] = Math.max(min, Math.min(max, value[key]))
  for (const key of [
    "autoSelectSavedStreams",
    "skipSegments",
    "autoplay",
    "askStillWatching",
    "forcedSubtitlesOnly",
    "hardwareAcceleration",
    "webEngine",
    "reducedMotion",
    "amoledBlack",
    "posterTitles",
    "posterRatings",
    "homeHero",
    "posterTrailers",
    "subtitleOutline",
    "rememberLastProfile",
    "debugLogging",
  ] as const)
    if (typeof value[key] === "boolean") next[key] = value[key]
  if (["ask", "always", "restart"].includes(String(value.resumeBehavior)))
    next.resumeBehavior = value.resumeBehavior as DevicePreferences["resumeBehavior"]
  if (["left", "right"].includes(String(value.skipButtonPlacement)))
    next.skipButtonPlacement = value.skipButtonPlacement as DevicePreferences["skipButtonPlacement"]
  if (["dark", "system"].includes(String(value.theme)))
    next.theme = value.theme as DevicePreferences["theme"]
  if (isAccent(value.accent)) next.accent = value.accent
  return next
}
