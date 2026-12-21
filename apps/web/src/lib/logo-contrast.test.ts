import { describe, expect, it } from "vitest"
import { isDarkLogo } from "./logo-contrast"

/** `count` pixels of one RGBA color. */
const pixels = (count: number, ...rgba: [number, number, number, number]) =>
  Array.from({ length: count }, () => rgba).flat()

describe("logo contrast", () => {
  it("flags dark lettering and ignores the transparent pixels around it", () => {
    expect(
      isDarkLogo(
        new Uint8ClampedArray([...pixels(100, 20, 30, 60, 255), ...pixels(500, 255, 255, 255, 0)]),
      ),
    ).toBe(true)
  })

  it("keeps saturated brand colors, whose luminance alone would read as dark", () => {
    expect(isDarkLogo(new Uint8ClampedArray(pixels(100, 220, 20, 30, 255)))).toBe(false)
  })

  it("leaves an effectively empty image alone", () => {
    expect(isDarkLogo(new Uint8ClampedArray(pixels(10, 0, 0, 0, 255)))).toBe(false)
  })
})
