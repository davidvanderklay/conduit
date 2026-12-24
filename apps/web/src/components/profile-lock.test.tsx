// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act, type ReactNode } from "react"
import { createRoot, type Root } from "react-dom/client"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { api, type Profile } from "../lib/api"
import { clearUnlocked, isLocked, markUnlocked, useUnlocked } from "../lib/profile-lock"
import { PinSettings } from "./pin-settings"
import { ProfileLockScreen } from "./profile-lock-screen"

vi.mock("../lib/api", async () => ({
  ...(await vi.importActual<typeof import("../lib/api")>("../lib/api")),
  api: vi.fn(),
}))

;(
  globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
).IS_REACT_ACT_ENVIRONMENT = true

const adult: Profile = { id: "adult", name: "Alex", isKids: false, hasPin: true, lock: "1:0" }
const kids: Profile = { id: "kids", name: "Juno", isKids: true, hasPin: false, lock: null }

let host: HTMLDivElement
let root: Root

beforeEach(() => {
  vi.mocked(api).mockReset()
  clearUnlocked()
  host = document.createElement("div")
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe("a locked profile", () => {
  function Gate({ profile }: { profile: Profile }) {
    return isLocked(profile, useUnlocked()) ? (
      <ProfileLockScreen
        profile={profile}
        profiles={[adult, kids]}
        onSelect={() => undefined}
        onSignOut={() => undefined}
      />
    ) : (
      <p>open</p>
    )
  }

  it("opens after the right PIN and locks again after a change elsewhere", async () => {
    render(<Gate profile={adult} />)
    vi.mocked(api).mockRejectedValueOnce(new Error('{"message":"That PIN is not right"}'))
    await type("PIN for Alex", "0000")
    expect(host.textContent).toContain("That PIN is not right")

    vi.mocked(api).mockResolvedValueOnce(undefined)
    await type("PIN for Alex", "1234")
    expect(api).toHaveBeenLastCalledWith("/v1/profiles/adult/unlock", {
      method: "POST",
      body: JSON.stringify({ currentPin: "1234" }),
    })
    expect(host.textContent).toBe("open")

    render(<Gate profile={{ ...adult, lock: "2:0" }} />)
    expect(host.textContent).toContain("Alex")
    expect(host.textContent).not.toBe("open")
  })

  it("stays locked when the answer comes after switching away and back", async () => {
    let answer = () => {}
    vi.mocked(api).mockReturnValueOnce(new Promise<void>((resolve) => (answer = resolve)))
    render(<Gate key="first" profile={adult} />)
    await type("PIN for Alex", "1234")
    render(<Gate key="again" profile={adult} />)
    await act(async () => answer())
    expect(host.textContent).not.toBe("open")
  })

  it("never stores the PIN", async () => {
    render(<Gate profile={adult} />)
    vi.mocked(api).mockResolvedValueOnce(undefined)
    await type("PIN for Alex", "1234")
    expect(JSON.stringify({ ...sessionStorage, ...localStorage })).not.toContain("1234")
  })

  it("asks again after leaving the profile", () => {
    markUnlocked(adult)
    render(<Gate profile={adult} />)
    expect(host.textContent).toBe("open")
    act(() => clearUnlocked())
    expect(host.textContent).not.toBe("open")
  })
})

describe("PIN settings", () => {
  it("asks for the current PIN, and keeps the open profile open after the change", async () => {
    render(
      <PinSettings
        profile={adult}
        activeProfileId="adult"
        profiles={[adult, kids]}
        householdId="home"
        hasParentalPin={false}
      />,
    )
    await click("Change")
    await type("Current PIN or parental PIN", "1234")
    await type("New PIN", "5678")
    const changed = { ...adult, lock: "2:0" }
    vi.mocked(api).mockResolvedValueOnce({ household: { profiles: [changed, kids] } })
    await click("Save PIN")
    expect(api).toHaveBeenCalledWith("/v1/profiles/adult/pin", {
      method: "PUT",
      body: JSON.stringify({ pin: "5678", currentPin: "1234" }),
    })
    const open = JSON.parse(sessionStorage.getItem("conduit.unlocked")!) as string[]
    expect(isLocked(changed, open)).toBe(false)
  })

  it("does not open another profile whose PIN was changed", async () => {
    render(
      <PinSettings
        profile={adult}
        activeProfileId="kids"
        profiles={[adult, kids]}
        householdId="home"
        hasParentalPin={false}
      />,
    )
    await click("Change")
    await type("Current PIN or parental PIN", "1234")
    await type("New PIN", "5678")
    const changed = { ...adult, lock: "2:0" }
    // The open profile got a PIN on another device, which this change says nothing about.
    const active = { ...kids, lock: "3:0" }
    vi.mocked(api).mockResolvedValueOnce({ household: { profiles: [changed, active] } })
    await click("Save PIN")
    const open = JSON.parse(sessionStorage.getItem("conduit.unlocked") ?? "[]") as string[]
    expect(isLocked(changed, open)).toBe(true)
    expect(isLocked(active, open)).toBe(true)
  })

  it("asks for the account password to add a parental PIN over a profile's PIN", async () => {
    render(
      <PinSettings
        profile={null}
        activeProfileId="kids"
        profiles={[adult, kids]}
        householdId="home"
        hasParentalPin={false}
      />,
    )
    await click("Add PIN")
    expect(host.textContent).toContain("Account password")
  })
})

function render(node: ReactNode) {
  act(() =>
    root.render(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>),
  )
}

async function type(label: string, value: string) {
  const input = host.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, value)
    input.dispatchEvent(new Event("input", { bubbles: true }))
  })
}

async function click(text: string) {
  const button = [...host.querySelectorAll("button")].find((entry) => entry.textContent === text)!
  await act(async () => button.click())
}
