import { useMemo, type ReactNode } from "react"
import { LoaderCircle, ShieldAlert } from "lucide-react"
import type { CatalogItem } from "../lib/core"
import { KIDS_RATING_LIMIT, catalogTitle, useAllowedTitles } from "../lib/ratings"
import { Button } from "./ui/button"
import { EmptyState } from "./ui/empty-state"
import { Select } from "./ui/select"

const LIMITS = [
  ["6", "All ages (G, TV-G)"],
  ["10", "Older kids (PG, TV-PG)"],
  ["14", "Teens (PG-13, TV-14)"],
] as const

/** The highest rating a profile may see. */
export function RatingLimitField({
  value,
  isKids,
  available,
  onChange,
}: {
  value: number | null
  isKids: boolean
  available: boolean
  onChange: (value: number | null) => void
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 py-1">
      <div className="min-w-0 flex-1 basis-60">
        <p className="text-sm font-medium text-zinc-200">Age limit</p>
        <p className="mt-0.5 text-xs leading-5 text-zinc-400">
          {available
            ? "Hides titles rated above it, and titles without a known rating."
            : "Not available on this server, because it can't look up age ratings. All titles are shown."}
        </p>
      </div>
      {available && (
        <Select
          label="Age limit"
          value={String(value ?? "")}
          options={isKids ? LIMITS : [["", "No limit"], ...LIMITS]}
          onChange={(next) => onChange(next ? Number(next) : null)}
        />
      )}
    </div>
  )
}

/** Stands in for a list whose titles are all hidden, or still being checked. */
export function RatingLimitNotice({ checking, error }: { checking: boolean; error: Error | null }) {
  if (checking) {
    return (
      <div className="flex items-center justify-center gap-3 py-24 text-zinc-400">
        <LoaderCircle className="animate-spin text-amber-400" /> Checking age ratings…
      </div>
    )
  }
  return (
    <EmptyState
      icon={ShieldAlert}
      title={error ? "Age ratings could not be checked" : "Nothing here fits this profile's age limit"}
      description={
        error
          ? "This profile only shows titles with a known rating. Try again in a moment."
          : "Titles rated above it, or without a known rating, are hidden."
      }
    />
  )
}

/** The limit after the kids switch is changed. */
export function limitForKids(isKids: boolean) {
  return isKids ? KIDS_RATING_LIMIT : null
}

/** Shows a title only when the open profile may see it, however it was opened. */
export function RatingGate({
  item,
  onClose,
  children,
}: {
  item: CatalogItem
  onClose: () => void
  children: ReactNode
}) {
  const items = useMemo(() => [{ id: item.id, type: item.type }], [item.id, item.type])
  const { items: allowed, checking, error } = useAllowedTitles(items, catalogTitle)
  if (allowed.length > 0) return children
  return (
    <section
      className="fixed inset-0 z-30 grid place-items-center bg-zinc-950"
      role="dialog"
      aria-modal="true"
      aria-label={item.name}
    >
      {checking ? (
        <p className="flex items-center gap-3 text-zinc-400">
          <LoaderCircle className="animate-spin text-amber-400" /> Checking the age rating…
        </p>
      ) : (
        <EmptyState
          icon={ShieldAlert}
          title={error ? "The age rating could not be checked" : "Not available in this profile"}
          description={
            error
              ? "This profile has an age limit. Try again in a moment."
              : `${item.name} is above this profile's age limit, or its rating is not known.`
          }
          actions={
            <Button variant="secondary" onClick={onClose}>
              Go back
            </Button>
          }
        />
      )}
    </section>
  )
}
