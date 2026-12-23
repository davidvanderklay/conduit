// Adds the release to the Flatpak metadata. The build gets the version by itself.
import fs from "node:fs"

const version = process.argv[2]
if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version ?? "")) {
  throw new Error(`Invalid release version: ${version ?? "(missing)"}`)
}

const metainfoPath = new URL("../flatpak/media.conduit.desktop.metainfo.xml", import.meta.url)

const releaseDate = process.env.RELEASE_DATE ?? new Date().toISOString().slice(0, 10)
if (!/^\d{4}-\d{2}-\d{2}$/.test(releaseDate)) {
  throw new Error(`Invalid release date: ${releaseDate}`)
}

const metainfo = fs.readFileSync(metainfoPath, "utf8")
const releases = `  <releases>\n    <release version="${version}" date="${releaseDate}" />\n  </releases>`
const updatedMetainfo = metainfo.includes("  <releases>")
  ? metainfo.replace(/  <releases>[\s\S]*?  <\/releases>/, releases)
  : metainfo.replace("  <content_rating", `${releases}\n  <content_rating`)

if (updatedMetainfo === metainfo) {
  throw new Error("Could not update Flatpak release metadata")
}
fs.writeFileSync(metainfoPath, updatedMetainfo)
