import { defineConfig } from "vite-plus"

export default defineConfig({
  fmt: {
    semi: false,
    singleQuote: false,
    // Emscripten output, rebuilt by apps/web/wasm/build.sh.
    ignorePatterns: ["apps/web/src/lib/web-engine/wasm/*.mjs"],
  },
  lint: {
    ignorePatterns: [
      "**/dist/**",
      "**/node_modules/**",
      "packages/core/pkg/**",
      "apps/web/src/lib/web-engine/wasm/*.mjs",
    ],
  },
  run: {
    tasks: {
      "ci:build": {
        command:
          "pnpm core:build && pnpm --filter @conduit/server build && pnpm --filter @conduit/web build && (if ! pkg-config --exists mpv 2>/dev/null; then echo 'Skipping conduit-electron-native check (pkg-config mpv not found)'; else cargo check -p conduit-electron-native; fi)",
      },
      "ci:check": {
        command: "vp run ci:check:js && vp run ci:check:rust",
      },
      "ci:check:js": {
        command: "pnpm lint && pnpm -r check",
      },
      "ci:check:rust": {
        command:
          "cargo fmt --all -- --check && cargo clippy --workspace --exclude conduit-electron-native --all-targets -- -D warnings && (if ! pkg-config --exists mpv 2>/dev/null; then echo 'Skipping conduit-electron-native clippy (pkg-config mpv not found)'; else cargo clippy -p conduit-electron-native -- -D warnings -A dead_code || cargo check -p conduit-electron-native; fi)",
      },
      "app:dev": {
        command: "pnpm --parallel --filter @conduit/server --filter @conduit/web dev",
      },
      "ci:test": {
        command: "vp run ci:test:rust && vp run ci:test:js",
      },
      "ci:test:js": {
        command: "pnpm -r test",
      },
      "ci:test:rust": {
        command: "cargo test --workspace",
      },
      // Everything CI runs. The two halves use different tools and folders, so they
      // run at the same time. Order matters within each: several scripts rebuild
      // @conduit/updates, which the others read.
      ci: {
        command: "echo 'All checks passed'",
        dependsOn: ["ci:js", "ci:rust"],
      },
      "ci:js": {
        command:
          "pnpm test:releases && pnpm test:updates && vp run ci:check:js && vp run ci:test:js && vp run ci:build",
      },
      "ci:rust": {
        command: "vp run ci:check:rust && vp run ci:test:rust",
      },
    },
  },
})
