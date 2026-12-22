import { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { useQuery, useQueryClient } from "@tanstack/react-query"
import { X } from "lucide-react"
import {
  addonActions,
  addonSource,
  applyAddonChoice,
  type AddonAction,
  type AddonChoice,
} from "../lib/addon-sharing"
import { api, type InstalledAddon, type Profile } from "../lib/api"
import { cn } from "../lib/utils"
import { ProfileAvatar } from "./profile-switcher"
import { Button } from "./ui/button"

/** The add-ons line of a profile form. Existing profiles change right away, new ones on creation. */
export function AddonSourceRow({
  className,
  ...props
}: AddonSourceProps & { className?: string }) {
  const { target, profiles } = props
  const source = target
    ? addonSource(target, profiles)
    : profiles.find((profile) => profile.id === props.choice?.sourceId)
  const description = target
    ? source
      ? `Uses ${source.name}'s add-ons.`
      : "Uses its own add-ons."
    : source
      ? props.choice?.action === "link"
        ? `Links to ${source.name}'s add-ons.`
        : `Starts with a copy of ${source.name}'s add-ons.`
      : "Starts with the default add-ons."
  return (
    <div className={cn("flex items-center justify-between gap-4", className)}>
      <span className="min-w-0">
        <span className="block text-sm font-medium text-zinc-200">Add-ons</span>
        <span className="mt-0.5 block text-xs leading-5 text-zinc-400">{description}</span>
      </span>
      <AddonSourceButton {...props} />
    </div>
  )
}

type AddonSourceProps = { profiles: Profile[] } & (
  | { target: Profile; choice?: undefined; onChoose?: undefined }
  | { target: null; choice: AddonChoice; onChoose: (choice: AddonChoice) => void }
)

export function AddonSourceButton({ target, profiles, choice, onChoose }: AddonSourceProps) {
  const queryClient = useQueryClient()
  const [open, setOpen] = useState(false)
  const trigger = useRef<HTMLButtonElement>(null)
  const linked = target && addonSource(target, profiles)
  const current: AddonChoice = target
    ? linked
      ? { action: "link", sourceId: linked.id }
      : null
    : choice
  if (!current && !profiles.some((source) => addonActions(target, source, profiles).length > 0)) {
    return null
  }
  const close = () => {
    setOpen(false)
    trigger.current?.focus()
  }
  return (
    <>
      <Button
        ref={trigger}
        type="button"
        size="sm"
        variant="secondary"
        className="shrink-0"
        onClick={() => setOpen(true)}
      >
        {current || !target ? "Change…" : "Use another profile's…"}
      </Button>
      {open && (
        <AddonSourceDialog
          target={target}
          profiles={profiles}
          current={current}
          onClose={close}
          onApply={async (next) => {
            if (target) {
              await applyAddonChoice(target, next, profiles)
              // Profiles linked to this one change with it.
              await Promise.all([
                queryClient.invalidateQueries({ queryKey: ["bootstrap"] }),
                queryClient.invalidateQueries({ queryKey: ["addons"] }),
              ])
            } else onChoose(next)
            close()
          }}
        />
      )}
    </>
  )
}

function AddonSourceDialog({
  target,
  profiles,
  current,
  onApply,
  onClose,
}: {
  target: Profile | null
  profiles: Profile[]
  current: AddonChoice
  onApply: (choice: AddonChoice) => Promise<void>
  onClose: () => void
}) {
  const sources = profiles.filter((profile) => profile.id !== target?.id)
  const [sourceId, setSourceId] = useState(
    current?.sourceId ??
      sources.find((source) => addonActions(target, source, profiles).length > 0)?.id,
  )
  const [picked, setPicked] = useState<AddonAction>(current?.action ?? "link")
  const [confirming, setConfirming] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState("")
  const source = sources.find((profile) => profile.id === sourceId)
  const actions = source ? addonActions(target, source, profiles) : []
  const action = actions.includes(picked) ? picked : actions[0]
  const linked = target !== null && current !== null
  const sourceCount = useAddonCount(source?.id)
  // A linked profile lists its source's add-ons, so its own are not known here.
  const targetCount = useAddonCount(linked ? undefined : target?.id)
  const unchanged = action === current?.action && sourceId === current?.sourceId

  useEffect(() => {
    const dismiss = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return
      // The profile form behind this dialog closes on Escape too.
      event.stopImmediatePropagation()
      if (pending) return
      if (confirming) setConfirming(false)
      else onClose()
    }
    window.addEventListener("keydown", dismiss, true)
    return () => window.removeEventListener("keydown", dismiss, true)
  }, [onClose, pending, confirming])

  const apply = async (choice: AddonChoice) => {
    setPending(true)
    setError("")
    try {
      await onApply(choice)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not change add-ons")
      setPending(false)
    }
  }

  const name = target?.name ?? "the new profile"
  const doomed = linked
    ? `the add-ons ${name} had before linking`
    : targetCount
      ? `the ${addonCount(targetCount)} ${name} has now`
      : `the add-ons ${name} has now`
  const options: Record<AddonAction, { title: string; detail: string }> = {
    link: {
      title: `Link to ${source?.name}`,
      detail: `Always the same as ${source?.name}'s. Changes there show up here.`,
    },
    merge: target
      ? {
          title: `Copy, keep ${name}'s add-ons`,
          detail: linked
            ? `Stops linking, then adds the ones ${name} is missing.`
            : `Adds the ones ${name} is missing. Nothing is removed.`,
        }
      : {
          title: `Copy from ${source?.name}`,
          detail: "Starts with the same add-ons. Each profile changes on its own after that.",
        },
    replace: {
      title: `Copy, replace ${name}'s add-ons`,
      detail: `Deletes ${doomed}, then copies ${source?.name}'s${sourceCount ? ` ${sourceCount}` : ""}.`,
    },
  }

  // Opened from inside profile forms, which Enter would otherwise submit.
  return createPortal(
    <div
      className="fixed inset-0 z-[110] grid place-items-center overflow-y-auto bg-black/75 p-4 backdrop-blur-sm"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget && !pending) onClose()
      }}
    >
      <div
        className="w-full max-w-md rounded-2xl border border-zinc-800 bg-zinc-950 p-5 text-left text-white shadow-[0_30px_100px_rgba(0,0,0,0.8)] sm:p-6"
        role="dialog"
        aria-modal="true"
        aria-labelledby="addon-source-title"
      >
        {confirming && source ? (
          <>
            <h2 id="addon-source-title" className="font-display text-lg font-semibold">
              Replace {name}'s add-ons?
            </h2>
            <p className="mt-2 text-sm leading-6 text-zinc-400">
              This deletes {doomed} and copies {sourceCount ? addonCount(sourceCount) : "add-ons"}{" "}
              from {source.name}. You can't undo this.
            </p>
            {error && <p role="alert" className="mt-3 text-sm text-red-400">{error}</p>}
            <div className="mt-6 flex justify-end gap-3">
              <Button
                type="button"
                variant="ghost"
                autoFocus
                disabled={pending}
                onClick={() => setConfirming(false)}
              >
                Cancel
              </Button>
              <Button
                type="button"
                variant="destructive"
                disabled={pending}
                onClick={() => void apply({ action: "replace", sourceId: source.id })}
              >
                {pending ? "Replacing…" : "Replace"}
              </Button>
            </div>
          </>
        ) : (
          <>
            <div className="flex items-start justify-between gap-4">
              <h2 id="addon-source-title" className="font-display text-lg font-semibold">
                Add-ons for {name}
              </h2>
              <button
                type="button"
                className="grid size-8 shrink-0 place-items-center rounded-lg text-zinc-400 hover:bg-zinc-900 hover:text-white"
                aria-label="Close add-on choices"
                disabled={pending}
                onClick={onClose}
              >
                <X size={17} />
              </button>
            </div>
            <fieldset className="mt-3">
              <legend className="text-xs text-zinc-400">Use add-ons from</legend>
              <div className="mt-2 flex flex-wrap gap-2">
                {sources.map((profile) => {
                  const available = addonActions(target, profile, profiles).length > 0
                  return (
                    <label
                      key={profile.id}
                      title={available ? undefined : unavailableReason(target, profile, profiles)}
                      className={cn(
                        "flex max-w-full cursor-pointer items-center gap-2 rounded-full border border-zinc-700 py-1 pl-1 pr-3 text-sm has-[:checked]:border-amber-400 has-[:checked]:bg-amber-400/10 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-amber-300",
                        !available && "cursor-not-allowed opacity-45",
                      )}
                    >
                      <input
                        className="sr-only"
                        type="radio"
                        name="addon-source"
                        checked={profile.id === sourceId}
                        autoFocus={profile.id === sourceId}
                        disabled={!available || pending}
                        onChange={() => setSourceId(profile.id)}
                      />
                      <ProfileAvatar profile={profile} className="size-7 text-xs" />
                      <span className="truncate">{profile.name}</span>
                    </label>
                  )
                })}
              </div>
            </fieldset>
            <fieldset className="mt-4 space-y-2">
              <legend className="sr-only">What to do with them</legend>
              {actions.map((option) => (
                <label
                  key={option}
                  className="flex cursor-pointer items-start gap-3 rounded-xl border border-zinc-800 p-3 has-[:checked]:border-amber-400/60 has-[:checked]:bg-amber-400/5 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-amber-300"
                >
                  <input
                    className="mt-0.5 size-4 shrink-0 accent-amber-400"
                    type="radio"
                    name="addon-action"
                    checked={option === action}
                    disabled={pending}
                    onChange={() => setPicked(option)}
                  />
                  <span className="min-w-0">
                    <span className="block text-sm font-medium">{options[option].title}</span>
                    <span
                      className={cn(
                        "mt-0.5 block text-xs leading-5",
                        option === "replace" ? "text-red-300" : "text-zinc-400",
                      )}
                    >
                      {options[option].detail}
                    </span>
                  </span>
                </label>
              ))}
            </fieldset>
            {error && <p role="alert" className="mt-3 text-sm text-red-400">{error}</p>}
            <div className="mt-5 flex flex-wrap justify-end gap-3">
              {current && (
                <Button
                  type="button"
                  variant="ghost"
                  className="mr-auto"
                  disabled={pending}
                  onClick={() => void apply(null)}
                >
                  {target ? "Stop linking" : "Use the defaults"}
                </Button>
              )}
              <Button
                type="button"
                disabled={pending || !source || !action || unchanged}
                onClick={() => {
                  if (!source || !action) return
                  if (action === "replace") setConfirming(true)
                  else void apply({ action, sourceId: source.id })
                }}
              >
                {pending
                  ? "Saving…"
                  : action === "replace"
                    ? "Replace…"
                    : action === "merge"
                      ? `Copy from ${source?.name}`
                      : `Link to ${source?.name}`}
              </Button>
            </div>
          </>
        )}
      </div>
    </div>,
    document.body,
  )
}

function unavailableReason(target: Profile | null, source: Profile, profiles: Profile[]) {
  return target && addonSource(source, profiles)
    ? `${source.name} already uses ${target.name}'s add-ons`
    : "This server needs an update to use this profile's add-ons"
}

function useAddonCount(profileId: string | undefined): number | undefined {
  return useQuery({
    queryKey: ["addons", profileId],
    queryFn: () => api<{ addons: InstalledAddon[] }>(`/v1/profiles/${profileId}/addons`),
    enabled: profileId !== undefined,
  }).data?.addons.length
}

function addonCount(count: number): string {
  return count === 1 ? "1 add-on" : `${count} add-ons`
}
