import { api, type Profile } from "./api"

export type AddonAction = "link" | "merge" | "replace"

/** Where a profile gets its add-ons from. Null means it keeps its own. */
export type AddonChoice = { action: AddonAction; sourceId: string } | null

/** The profile whose add-ons this one uses, or undefined when it has its own. */
export function addonSource(profile: Profile, profiles: Profile[]): Profile | undefined {
  const sourceId = supportsAddonSharing(profiles)
    ? profile.addonSourceProfileId
    : profile.usesPrimaryAddons && profiles[0]?.id
  return sourceId === profile.id ? undefined : profiles.find(({ id }) => id === sourceId)
}

/**
 * What can be done with a source's add-ons. A null target is a profile being created, which has
 * nothing to replace. Empty when the source already uses the target's add-ons.
 */
export function addonActions(
  target: Profile | null,
  source: Profile,
  profiles: Profile[],
): AddonAction[] {
  if (target && usesAddonsOf(source, target, profiles)) return []
  if (supportsAddonSharing(profiles)) {
    return target ? ["link", "merge", "replace"] : ["link", "merge"]
  }
  const link: AddonAction[] = source.id === profiles[0]?.id ? ["link"] : []
  return target ? link : [...link, "merge"]
}

/** Servers from before addonSourceProfileId link only to the primary, and copy only on creation. */
function supportsAddonSharing(profiles: Profile[]): boolean {
  return profiles.some((profile) => profile.addonSourceProfileId !== undefined)
}

function usesAddonsOf(profile: Profile, target: Profile, profiles: Profile[]): boolean {
  const visited = new Set<string>()
  for (
    let current: Profile | undefined = profile;
    current && !visited.has(current.id);
    current = addonSource(current, profiles)
  ) {
    if (current.id === target.id) return true
    visited.add(current.id)
  }
  return false
}

export async function applyAddonChoice(target: Profile, choice: AddonChoice, profiles: Profile[]) {
  if (choice && choice.action !== "link") {
    await api(`/v1/profiles/${target.id}/addons/copy`, {
      method: "POST",
      body: JSON.stringify({ sourceProfileId: choice.sourceId, mode: choice.action }),
    })
  } else {
    await api(`/v1/profiles/${target.id}`, {
      method: "PATCH",
      body: JSON.stringify(linkFields(choice?.sourceId ?? null, profiles)),
    })
  }
}

/** Fields for creating a profile. Without any, it starts with the default add-ons. */
export function newProfileAddonFields(choice: AddonChoice, profiles: Profile[]) {
  if (!choice) return {}
  return choice.action === "link"
    ? linkFields(choice.sourceId, profiles)
    : { copyAddonsFromProfileId: choice.sourceId }
}

/** Servers that know addonSourceProfileId ignore the older flag next to it. */
function linkFields(sourceId: string | null, profiles: Profile[]) {
  return {
    addonSourceProfileId: sourceId,
    usesPrimaryAddons: sourceId !== null && sourceId === profiles[0]?.id,
  }
}
