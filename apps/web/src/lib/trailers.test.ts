import { expect, it } from "vitest"
import { trailerBox, trailerOf } from "./trailers"

it("takes the first usable YouTube id", () => {
  const trailerStreams = [{ title: "Dune", ytId: "8g18jFHCLXk" }]
  expect(trailerOf({ trailers: [{ source: "w0HgHet0sxg" }], trailerStreams })).toBe("w0HgHet0sxg")
  expect(trailerOf({ trailers: [{ source: "https://x.example" }, null], trailerStreams })).toBe("8g18jFHCLXk")
  expect(trailerOf({ trailers: "none" })).toBeUndefined()
})

it("keeps the trailer beside its poster and on the screen", () => {
  const screen = { width: 1440, height: 900 }
  const poster = { left: 90, top: 400, width: 180, height: 270 }
  expect(trailerBox(poster, screen)).toEqual({ left: 8, top: 167, width: 400, height: 225 })
  expect(trailerBox({ ...poster, top: 120 }, screen)?.top).toBe(398)
  expect(trailerBox({ ...poster, left: 1250 }, screen)?.left).toBe(1032)
  const short = { width: 1280, height: 720 }
  expect(trailerBox({ ...poster, top: 280 }, short)).toMatchObject({ left: 278, top: 280 })
  expect(trailerBox({ ...poster, top: 280, left: 1090 }, short)).toMatchObject({ left: 682 })
  expect(trailerBox({ ...poster, top: 280 }, { width: 400, height: 720 })).toBeUndefined()
})
