// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act } from "react"
import { createRoot, type Root } from "react-dom/client"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { Profile } from "../lib/api"
import { AddonSourceRow } from "./addon-source"

;(
  globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({ api: vi.fn() }))

vi.mock("../lib/api", async (original) => ({ ...(await original<object>()), api: mocks.api }))

const rowan: Profile = { id: "rowan", name: "Rowan", isKids: false, addonSourceProfileId: null }
const juno: Profile = { id: "juno", name: "Juno", isKids: false, addonSourceProfileId: "kids" }
const kids: Profile = { id: "kids", name: "Kids", isKids: true, addonSourceProfileId: null }

describe("AddonSourceRow", () => {
  let host: HTMLDivElement
  let root: Root

  beforeEach(() => {
    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)
    mocks.api.mockImplementation(async (path: string) =>
      path === "/v1/profiles/kids/addons" ? { addons: [{}, {}, {}] } : { addons: [{}] },
    )
  })

  afterEach(async () => {
    await act(async () => root.unmount())
    host.remove()
    mocks.api.mockReset()
  })

  it("replaces only after a second confirmation that names what is deleted", async () => {
    await render(kids)
    await click("Use another profile's…")
    await pick("Copy, replace Kids's add-ons")
    expect(dialog().textContent).toContain("Deletes the 3 add-ons Kids has now")
    await click("Replace…")
    expect(dialog().textContent).toContain("Replace Kids's add-ons?")
    expect(writes()).toEqual([])
    await click("Replace")
    expect(writes()).toEqual([
      ["/v1/profiles/kids/addons/copy", "POST", { sourceProfileId: "rowan", mode: "replace" }],
    ])
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })

  it("links by default and disables sources that would make a loop", async () => {
    await render(kids)
    await click("Use another profile's…")
    expect(radio("Juno").disabled).toBe(true)
    await click("Link to Rowan")
    expect(writes()).toEqual([
      [
        "/v1/profiles/kids",
        "PATCH",
        { addonSourceProfileId: "rowan", usesPrimaryAddons: true },
      ],
    ])
  })

  it("stops linking and keeps a failed change open", async () => {
    await render({ ...kids, addonSourceProfileId: "rowan" })
    expect(host.textContent).toContain("Uses Rowan's add-ons.")
    await click("Change…")
    mocks.api.mockRejectedValueOnce(new Error("Offline"))
    await click("Stop linking")
    expect(document.querySelector('[role="alert"]')?.textContent).toBe("Offline")
    expect(writes()).toEqual([
      ["/v1/profiles/kids", "PATCH", { addonSourceProfileId: null, usesPrimaryAddons: false }],
    ])
  })

  async function render(target: Profile) {
    await act(async () =>
      root.render(
        <QueryClientProvider client={new QueryClient()}>
          <AddonSourceRow target={target} profiles={[rowan, juno, target]} />
        </QueryClientProvider>,
      ),
    )
  }

  function dialog() {
    return document.querySelector('[role="dialog"]')!
  }

  async function click(label: string) {
    const buttons = [...document.querySelectorAll("button")]
    const match = buttons.find((button) => button.textContent === label)
    if (!match) throw new Error(`Could not find button "${label}"`)
    await act(async () => match.click())
    await act(async () => new Promise((resolve) => setTimeout(resolve, 10)))
  }

  function radio(label: string): HTMLInputElement {
    const match = [...document.querySelectorAll("label")].find((element) =>
      element.textContent?.includes(label),
    )
    return match!.querySelector("input")!
  }

  async function pick(label: string) {
    await act(async () => radio(label).click())
  }

  function writes() {
    return mocks.api.mock.calls
      .filter(([, init]) => init)
      .map(([path, init]) => [path, init.method, JSON.parse(init.body)])
  }
})
