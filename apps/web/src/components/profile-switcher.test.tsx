// @vitest-environment jsdom

import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act } from "react"
import { createRoot, type Root } from "react-dom/client"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { Profile } from "../lib/api"
import { ProfileColorPicker, ProfileSwitcher, type CreateProfileValues } from "./profile-switcher"

;(
  globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }
).IS_REACT_ACT_ENVIRONMENT = true

const profiles: Profile[] = [
  { id: "profile-one", name: "Alex", isKids: false },
  { id: "profile-two", name: "Movie Night", isKids: false },
  { id: "profile-kids", name: "Kids", isKids: true },
]

describe("ProfileSwitcher", () => {
  let host: HTMLDivElement
  let root: Root

  beforeEach(() => {
    host = document.createElement("div")
    document.body.append(host)
    root = createRoot(host)
  })

  afterEach(() => {
    act(() => root.unmount())
    host.remove()
  })

  it("shows a dark custom profile menu and reports a selection", () => {
    const onSelect = vi.fn()
    render(onSelect)

    click(button("Switch profile, current profile Alex"))
    const menu = document.querySelector<HTMLElement>('[role="listbox"]')

    expect(menu).not.toBeNull()
    expect(menu?.className).toContain("bg-zinc-950")
    expect(document.querySelector('[role="option"][aria-selected="true"]')?.textContent).toContain(
      "Alex",
    )

    click(button("Movie Night"))

    expect(onSelect).toHaveBeenCalledWith("profile-two")
    expect(document.querySelector('[role="listbox"]')).toBeNull()
  })

  it("dismisses with Escape without changing profiles", () => {
    const onSelect = vi.fn()
    render(onSelect)
    click(button("Switch profile, current profile Alex"))

    act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })))

    expect(document.querySelector('[role="listbox"]')).toBeNull()
    expect(onSelect).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(button("Switch profile, current profile Alex"))
  })

  it("creates a profile from the switcher", async () => {
    const onCreate = vi.fn(async () => undefined)
    render(vi.fn(), onCreate)

    click(button("Switch profile, current profile Alex"))
    click(button("Add profile"))

    expect(document.querySelector('[role="dialog"]')).not.toBeNull()
    const name = document.querySelector<HTMLInputElement>('input[placeholder="Who’s watching?"]')!
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(name, "Taylor")
      name.dispatchEvent(new Event("input", { bubbles: true }))
    })

    await act(async () => {
      button("Create profile").click()
    })

    expect(onCreate).toHaveBeenCalledWith({
      name: "Taylor",
      isKids: false,
      addons: { action: "merge", sourceId: "profile-one" },
      avatarColor: "#FFC107",
      avatarUrl: null,
    })
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })

  it("offers add-ons only from the household the new profile joins", () => {
    render(vi.fn(), vi.fn(), profiles.slice(0, 2))
    click(button("Switch profile, current profile Alex"))
    click(button("Add profile"))
    click(button("Change…"))

    const sources = [...document.querySelectorAll('input[name="addon-source"]')]
    expect(sources.map((input) => input.closest("label")?.textContent)).toEqual([
      "AAlex",
      "MMovie Night",
    ])
  })

  it("collapses large profile lists until requested", () => {
    const manyProfiles = [
      ...profiles,
      { id: "profile-four", name: "Taylor", isKids: false },
      { id: "profile-five", name: "Friends", isKids: false },
      { id: "profile-six", name: "Parents", isKids: false },
    ]
    act(() => {
      root.render(
        <ProfileSwitcher
          profiles={manyProfiles}
          activeProfile={manyProfiles[0]!}
          onSelect={vi.fn()}
        />,
      )
    })

    click(button("Switch profile, current profile Alex"))
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(4)
    click(button("Show 2 more profiles"))
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(6)
  })

  it("selects the custom color option when the value is not a preset", () => {
    act(() => {
      root.render(<ProfileColorPicker value="#123456" onChange={vi.fn()} />)
    })

    const customInput = document.querySelector<HTMLInputElement>(
      'input[aria-label="Choose custom profile color"]',
    )
    expect(customInput).not.toBeNull()
    expect(customInput?.parentElement?.className).toContain("ring-2")
    expect(document.querySelectorAll('button[class*="ring-2"]')).toHaveLength(0)
  })

  function render(
    onSelect: (profileId: string) => void,
    onCreate?: (values: CreateProfileValues) => Promise<void>,
    householdProfiles?: Profile[],
  ) {
    act(() => {
      root.render(
        <QueryClientProvider client={new QueryClient()}>
          <ProfileSwitcher
            profiles={profiles}
            householdProfiles={householdProfiles}
            activeProfile={profiles[0]!}
            onSelect={onSelect}
            onCreate={onCreate}
          />
        </QueryClientProvider>,
      )
    })
  }
})

function button(label: string): HTMLButtonElement {
  const match = [...document.querySelectorAll("button")].find(
    (candidate) =>
      candidate.getAttribute("aria-label") === label || candidate.textContent?.includes(label),
  )
  if (!(match instanceof HTMLButtonElement)) throw new Error(`Could not find button "${label}"`)
  return match
}

function click(target: HTMLButtonElement) {
  act(() => target.dispatchEvent(new MouseEvent("click", { bubbles: true })))
}
