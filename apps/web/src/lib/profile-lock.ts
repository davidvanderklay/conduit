import { useSyncExternalStore } from "react"
import { api, type Household, type Profile } from "./api"

// The PINs already entered for the open profile. Kept per tab, so a reload does not ask again but a
// new tab does.
const STORAGE_KEY = "conduit.unlocked"

let unlocked: readonly string[] = read()
const listeners = new Set<() => void>()

export const KIDS_DESCRIPTION = "Labels a child's profile. It does not hide any titles yet."

/** Fields that prove a change is allowed. An empty password is for accounts that have none. */
export type PinProof = { currentPin: string } | { accountPassword: string } | Record<string, never>

export function useUnlocked(): readonly string[] {
  return useSyncExternalStore(subscribe, () => unlocked)
}

export function isLocked(profile: Profile, open: readonly string[]): boolean {
  return Boolean(profile.lock) && !open.includes(unlockKey(profile))
}

/**
 * Keeps the open profile open under its current PIN, also when that PIN was just changed here. Never
 * call it for another profile: a reload can land on one that was picked in another tab.
 */
export function markUnlocked(active: Profile) {
  if (active.lock) update([...unlocked, unlockKey(active)])
}

/** Called when a profile is left, so going back to it asks for the PIN again. */
export function clearUnlocked() {
  update([])
}

export function unlockProfile(profileId: string, proof: PinProof) {
  return api<void>(`/v1/profiles/${profileId}/unlock`, {
    method: "POST",
    body: JSON.stringify(proof),
  })
}

/** Sets a PIN, or removes it with null. `path` is the profile's or the household's PIN. */
export async function savePin(
  path: string,
  pin: string | null,
  proof: PinProof,
  activeProfileId: string,
) {
  const { household } = await api<{ household: Household }>(path, {
    method: "PUT",
    body: JSON.stringify({ pin, ...proof }),
  })
  // Whoever just changed a PIN that opens the active profile stays in it.
  const opens = path.startsWith("/v1/households/") || path.includes(activeProfileId)
  const active = opens && household.profiles.find(({ id }) => id === activeProfileId)
  if (active) markUnlocked(active)
}

function unlockKey(profile: Profile): string {
  return `${profile.id}:${profile.lock}`
}

function update(next: readonly string[]) {
  unlocked = next
  try {
    window.sessionStorage.setItem(STORAGE_KEY, JSON.stringify(next))
  } catch {
    // Without storage, a reload asks for the PIN again.
  }
  for (const listener of listeners) listener()
}

function read(): readonly string[] {
  try {
    const saved: unknown = JSON.parse(window.sessionStorage.getItem(STORAGE_KEY) ?? "[]")
    return Array.isArray(saved) ? saved.filter((key) => typeof key === "string") : []
  } catch {
    return []
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}
