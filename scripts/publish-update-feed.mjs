import crypto from "node:crypto"
import fs from "node:fs"
import path from "node:path"
import os from "node:os"
import { execFileSync } from "node:child_process"
import { pathToFileURL } from "node:url"
import { gt } from "semver"
import { stringify } from "yaml"
import { parseReleaseTag } from "./release-context.mjs"

/** Lists the packages the way electron-updater does: the Electron version updates to them too. */
export function desktopMetadata(release, directory) {
  const metadata = (...endings) => {
    const files = endings.map((ending) => {
      const name = `conduit-${release.version}-${ending}`
      const url = release.assets.find((asset) => asset.name === name)?.browser_download_url
      const file = path.join(directory, name)
      if (!url || !fs.existsSync(file)) throw new Error(`Missing desktop package: ${name}`)
      const content = fs.readFileSync(file)
      const sha512 = crypto.createHash("sha512").update(content).digest("base64")
      return { url, sha512, size: content.length }
    })
    return { version: release.version, files, releaseDate: release.published_at }
  }
  return {
    windows: metadata("windows-x64.exe"),
    mac: metadata("macos-arm64.zip", "macos-x64.zip"),
    linux: metadata("linux-x86_64.AppImage"),
  }
}

/** A release changes only its component feeds. Stable also advances Nightly when newer. */
export function writeFeeds(release, component, directory, artifactDirectory) {
  const parsed = parseReleaseTag(release.tag_name, component)
  if (release.draft || parsed.prerelease !== release.prerelease)
    throw new Error("Release must be public with the correct prerelease flag")
  if (parsed.prerelease && !parsed.version.includes("-nightly."))
    throw new Error("Only nightly prereleases enter the Nightly feed")
  if (!/^[a-f0-9]{40}$/.test(release.commit)) throw new Error("Invalid release revision")
  release = { ...release, version: parsed.version }
  const metadata = component === "desktop" ? desktopMetadata(release, artifactDirectory) : undefined
  const tracks = parsed.prerelease ? ["nightly"] : ["stable", "nightly"]
  for (const track of tracks) {
    const target = path.join(directory, component, track)
    const summaryPath = path.join(target, "updates.json")
    const prior = fs.existsSync(summaryPath)
      ? JSON.parse(fs.readFileSync(summaryPath, "utf8"))
      : undefined
    if (prior && !gt(parsed.version, prior.version)) continue
    fs.mkdirSync(target, { recursive: true })
    const summary = {
      schemaVersion: 1,
      component,
      track,
      version: parsed.version,
      commit: release.commit,
      publishedAt: release.published_at,
      // Installed apps from before the move reject any other owner. GitHub redirects these links.
      notesUrl: `https://github.com/davidvanderklay/conduit/releases/tag/${encodeURIComponent(parsed.tag)}`,
      apiLevel: 1,
      minimumApiLevel: 1,
    }
    fs.writeFileSync(summaryPath, `${JSON.stringify(summary, null, 2)}\n`)
    if (metadata) {
      const channel = track === "stable" ? "latest" : "nightly"
      fs.writeFileSync(path.join(target, `${channel}.yml`), stringify(metadata.windows))
      fs.writeFileSync(path.join(target, `${channel}-mac.yml`), stringify(metadata.mac))
      fs.writeFileSync(path.join(target, `${channel}-linux.yml`), stringify(metadata.linux))
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { component, tag } = parseReleaseTag(process.env.RELEASE_TAG, process.env.COMPONENT)
  const repository = process.env.GITHUB_REPOSITORY
  if (!["davidvanderklay/conduit", "conduit-media/conduit"].includes(repository))
    throw new Error("Unexpected update repository")
  const release = JSON.parse(
    execFileSync("gh", ["api", `repos/${repository}/releases/tags/${encodeURIComponent(tag)}`], {
      encoding: "utf8",
    }),
  )
  release.commit = process.env.RELEASE_REVISION
  // GitHub concurrency queues retain only one pending job. Retry branch races
  // instead of allowing a third component to cancel a pending publisher.
  for (let attempt = 0; attempt < 5; attempt++) {
    const temporary = fs.mkdtempSync(path.join(os.tmpdir(), "conduit-update-feeds-"))
    const git = (...args) =>
      execFileSync("git", ["-C", temporary, ...args], {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "pipe"],
        env: {
          ...process.env,
          GIT_CONFIG_COUNT: "1",
          GIT_CONFIG_KEY_0: "http.https://github.com/.extraheader",
          GIT_CONFIG_VALUE_0: `AUTHORIZATION: basic ${Buffer.from(`x-access-token:${process.env.GH_TOKEN}`).toString("base64")}`,
        },
      }).trim()
    try {
      git("init")
      git("remote", "add", "origin", `https://github.com/${repository}.git`)
      if (git("ls-remote", "--heads", "origin", "update-feeds")) {
        git("fetch", "--depth=1", "origin", "update-feeds")
        git("checkout", "--detach", "FETCH_HEAD")
      }
      writeFeeds(release, component, temporary, process.env.ARTIFACT_DIRECTORY ?? "artifacts")
      git("add", "--all")
      if (git("diff", "--cached", "--name-only")) {
        git(
          "-c",
          "user.name=github-actions",
          "-c",
          "user.email=41898282+github-actions[bot]@users.noreply.github.com",
          "commit",
          "-m",
          `Update ${tag} feed`,
        )
        git("push", "origin", "HEAD:refs/heads/update-feeds")
      }
      break
    } catch (error) {
      if (attempt === 4 || !/\[rejected\]|non-fast-forward|fetch first/.test(String(error.stderr)))
        throw error
    } finally {
      fs.rmSync(temporary, { recursive: true, force: true })
    }
  }
}
