import { describe, expect, it } from "vitest"
import { addonActions, addonSource, newProfileAddonFields } from "./addon-sharing"
import type { Profile } from "./api"

const profile = (id: string, link: Partial<Profile>): Profile => ({
  id,
  name: id,
  isKids: false,
  ...link,
})

describe("add-on sharing", () => {
  it("offers everything except sources that already use the target", () => {
    const rowan = profile("rowan", { addonSourceProfileId: null })
    const juno = profile("juno", { addonSourceProfileId: "rowan" })
    const kids = profile("kids", { addonSourceProfileId: "juno" })
    const profiles = [rowan, juno, kids]
    expect(addonSource(kids, profiles)).toBe(juno)
    expect(addonActions(kids, rowan, profiles)).toEqual(["link", "merge", "replace"])
    expect(addonActions(rowan, kids, profiles)).toEqual([])
    expect(addonActions(rowan, rowan, profiles)).toEqual([])
    expect(addonActions(null, kids, profiles)).toEqual(["link", "merge"])
  })

  it("offers only what older servers can do", () => {
    const rowan = profile("rowan", { usesPrimaryAddons: false })
    const juno = profile("juno", { usesPrimaryAddons: false })
    const kids = profile("kids", { usesPrimaryAddons: true })
    const profiles = [rowan, juno, kids]
    expect(addonSource(kids, profiles)).toBe(rowan)
    expect(addonActions(juno, rowan, profiles)).toEqual(["link"])
    expect(addonActions(juno, kids, profiles)).toEqual([])
    expect(addonActions(null, juno, profiles)).toEqual(["merge"])
    // They read only the older flag, so it goes along with every link.
    expect(newProfileAddonFields({ action: "link", sourceId: "rowan" }, profiles)).toEqual({
      addonSourceProfileId: "rowan",
      usesPrimaryAddons: true,
    })
  })
})
