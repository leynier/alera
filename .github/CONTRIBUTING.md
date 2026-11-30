# Contributing To Alera

Thanks for contributing to Alera.

## Before You Start

- Keep changes scoped to a clear user-facing improvement, bug fix, refactor, or infrastructure improvement.
- Alera targets macOS, Windows, and Linux. Avoid platform-specific assumptions in shortcuts, file paths, shell behavior, and process execution.
- UI work must follow `AGENTS.md` and `docs/ui-styleguide.md`.
- GitHub Actions work must follow `.github/AGENTS.md`; release scripts must follow `tool/release/AGENTS.md`.

## Local Setup

All platforms require Flutter 3.50.1 or newer with Dart 3.14.0 or newer, Git, Rustup, and Zig 0.16.0. CI tracks the Flutter 3.50 stable release line and Dart 3.14 patches. Run `make init-submodules` to initialize only the two source dependencies required by the Flutter package; the optional repositories under `reference_projects/` are not part of the build.

Edge and landing CI use the latest Node 24 patch (`check-latest: true`) and latest stable Bun. Their package engines and CI version check require patched Node 22.23.4, 24.22.1 or 26.12.1 within those major lines, and Bun 1.4.4 or newer. These SDK minima include the eMudhra certificate distrust updates. Edge keeps its Miniflare/workerd versions together and overrides only Sharp and Undici with compatible ranges starting at 0.35.5 and 7.30.1; frozen installs retain the reviewed resolutions.

Owned packages use Dart language version 3.14 through their Dart 3.14.0 SDK lower bounds. Run `flutter pub get` before formatting so the formatter reads the resolved package language version. Follow the [Dart modernization conventions](../docs/dart-3.13-modernization.md) when using primary constructors and typed collection APIs.

### Windows

Install Visual Studio 2022 with the **Desktop development with C++** workload and a Windows 10 or 11 SDK, Git for Windows, Flutter, and Rustup. PowerShell 7 is recommended. The repository setup checks those prerequisites, enables Git long paths, installs Zig, LLVM, and the pinned Vulkan SDK when requested, configures LLVM headers for Bindgen, pins native builds to the supported Visual Studio 2022 CMake generator, repairs nested submodules, resolves dependencies, and runs the native-asset preflight:

```powershell
pwsh -File tool/development/setup_windows.ps1 -InstallMissingTools
flutter run -d windows
```

Use `pwsh -File tool/development/setup_windows.ps1 -CheckOnly` for a read-only prerequisite check. The first native preflight can spend several minutes compiling Ghostty without output. GNU Make is optional for initial setup; install it if you want to use the convenience targets documented below.

### Direct Cargo builds on Windows

`flutter run -d windows` and `flutter build windows` configure the native Rust build themselves (`rust_builder/cargokit/cmake/cargokit.cmake` and `windows/CMakeLists.txt`). Cargo commands you run directly, such as `cargo build` or `cargo test` under `rust/`, `make rust-test`, and `make cli-build`, do not. On x64 Windows they compile ggml-vulkan through `whisper-rs-sys`, and with the Visual Studio generator that the setup script pins for Flutter, or with the default `rust\target` directory, the build fails with MSBuild `FTK1011` or `cl.exe` `C1083` path-length errors. Run them from **Developer PowerShell for VS 2022**, which puts `cl.exe` and Visual Studio's bundled Ninja on `PATH`, after setting these for that shell only:

```powershell
$env:CMAKE_GENERATOR = 'Ninja'
$env:CMAKE_GENERATOR_x86_64_pc_windows_msvc = 'Ninja'
$env:_CL_ = '/Z7 /FS'
$env:GGML_CCACHE = 'OFF'
$env:CARGO_TARGET_DIR = "$env:SystemDrive\c\t"
```

`CMAKE_GENERATOR` must be Ninja, not only the target-specific form, because ggml's nested vulkan-shaders-gen CMake build reads only the generic variable. `cl.exe` ignores `CFLAGS` and reads `_CL_`. `GGML_CCACHE=OFF` stops ggml from wrapping `cl.exe` with sccache, which drops object files under Ninja. Keep the target directory a few characters long, like `C:\c\t`: ggml's nested TryCompile objects sit more than 200 characters below it and `cl.exe` fails once the full path passes `MAX_PATH`. It is separate from the `C:\c\n` and `C:\c\cli` directories that the Flutter build uses, so a running `flutter run` does not block it. Do not persist these variables at user scope; the Flutter build keeps the Visual Studio generator.

### Linux

On Ubuntu and Debian, install the native dependencies required by the Linux desktop build:

```bash
sudo apt-get update
sudo apt-get install -y \
  clang \
  cmake \
  ninja-build \
  pkg-config \
  libgtk-3-dev \
  libayatana-appindicator3-dev \
  libasound2-dev \
  libjson-glib-dev \
  libsecret-1-dev \
  libsqlite3-dev \
  libssl-dev \
  libepoxy-dev \
  libvulkan-dev \
  glslc
```

These packages provide the compiler toolchain and the GTK, storage, security, audio, and Vulkan compute libraries used by the desktop app. Cargo builds outside Flutter should set `VULKAN_SDK=/usr`.

### Common setup

```bash
make init-submodules
flutter pub get
flutter analyze
flutter test
make app-debug
```

To develop or review shared UI in isolation, launch the widget previewer (requires Chrome):

```bash
flutter widget-preview start
```

Shared components live in `lib/src/design_system/` (prefixed `Alera`) with co-located `*.preview.dart` files and an aggregate gallery in `lib/src/design_system/gallery/`. See `docs/ui-styleguide.md`.

## Debugging The App And CLI

Alera runs as a Flutter desktop app plus a bundled Rust CLI named `alera`. The app owns UI state and terminal surfaces; the CLI sidecar runs `alera runtime-host`, owns runtime Projects/Workspaces/Tabs graph state plus long-lived PTY sessions, writes host control metadata, and keeps terminal checkpoints alive after the app is closed. `alera terminal-host` is kept as a compatibility alias.

Use the lowercase repository `makefile` for the standard debug flows. These targets call `alera-xtask` (a Rust workspace crate) instead of inline shell snippets, so the same commands work from PowerShell 7 on Windows and from normal Linux/macOS shells without a matching Dart SDK:

```bash
make help
make app-debug
make cli-build
make cli-help
make app-debug-bundled-cli
make host-debug
make host-debug-observe
make app-debug-host-observe
make debug-processes
```

`make app-debug` runs `flutter run` for the current desktop platform (`macos`, `windows`, or `linux`) with the normal development fallback for the CLI. Override the device with `APP_DEVICE=<flutter-device-id>` when targeting a different Flutter desktop device. `make cli-build` compiles the sidecar into `.dart_tool/alera`, and `make app-debug-bundled-cli` runs the app while forcing it to resolve that compiled CLI bundle. Use this when validating behavior closer to a packaged app.

`make help` lists the available repository targets. `make host-debug` runs the runtime host in the foreground using the platform app-support runtime directory so stdout/stderr stay visible. `make host-debug-observe` does the same with a Dart VM service on `127.0.0.1:8181` for debugger attach. If a platform's app-support location differs from the default, set `ALERA_APP_SUPPORT_DIR` before running the target. Foreground host runs accept `ALERA_HOST_EMPTY_SHUTDOWN_SECONDS`, `ALERA_HOST_DETACHED_SHUTDOWN_SECONDS`, and `ALERA_HOST_SCROLLBACK_BYTES`; these are forwarded to the runtime host for lifecycle and scrollback debugging.

`make app-debug-host-observe` generates `.dart_tool/alera-debug-host` (or `.exe` on Windows) and runs the Flutter app with `ALERA_CLI_PATH` pointing to that wrapper. Use it when the bug only appears when the app launches the host itself. Avoid `--pause-isolates-on-start` unless you also raise the app startup timeout, because the app waits for the host control file before attaching terminal sessions.

Use `make debug-processes` to confirm process separation. During a healthy app run, the UI process should be the Flutter app and the persistent sidecar should be a separate `alera runtime-host` process; `alera terminal-host` may appear only for older launchers or compatibility checks. Use `make host-stop` only when intentionally ending the current debug host for this app id.

For landing page work:

```bash
cd landing
bun install
bun run dev      # local preview
bun run check    # unit tests, type check, build, and Playwright
```

Install Playwright's Chromium once with `bunx playwright install chromium`, or set `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH` to reuse one you already have. The product demo on the home page is documented in [`docs/landing-demo.md`](../docs/landing-demo.md), including `bun run media:demo`, which renders the README media from the demo after `bun run build`.

## Branch Naming

Use a clear, descriptive branch name.

Good examples:

- `fix/windows-path-open-workspace`
- `feat/update-settings-panel`
- `docs/contributor-guide`

Avoid vague names like `misc`, `changes`, or `test`.

## Before Opening A PR

Run the relevant checks:

```bash
dart format --set-exit-if-changed lib test integration_test tool
flutter analyze
flutter test --coverage --exclude-tags golden
dart run tool/quality/coverage_report.dart --input coverage/lcov.info --min-lines 100 --worst 25
```

The coverage report requires 100% line coverage for maintained domain sources under `lib/src/features/**/domain/`. Generated mapping/provider output is excluded; presentation, infrastructure, and native surfaces are validated by the widget, golden, E2E, integration, Rust, and native build checks that match those layers.

For visual UI changes, run the golden suite and update snapshots only when the visual diff is intentional:

```bash
flutter test --tags golden
flutter test --update-goldens test/golden
```

For app-shell flows that cross dialogs, persistence, workspaces, or terminal tabs, run the desktop E2E suite on the platform you touched:

```bash
flutter test integration_test -d macos
```

If your change touches a desktop platform or release behavior, run the relevant build:

```bash
flutter build macos
flutter build windows
flutter build linux
```

If your change touches `landing/`, run:

```bash
cd landing
bun run check
```

A change to the app's tokens, icons, agent marks, logo, keyboard shortcuts, or copy that the landing demo quotes must update `landing/` too; `bun test` in `landing/` says what drifted.

## Pull Requests

Each pull request should:

- explain the user-visible change
- stay focused on one topic when possible
- include screenshots or screen recordings for UI changes
- include tests for behavior changes and bug fixes
- include golden updates for intentional visual changes
- include platform-specific notes when behavior differs by OS
- include an AI review summary and a basic security audit when an AI agent helped with the change

If there is no visual change, say that explicitly in the PR description.

Open pull requests against `dev`, the default branch, and squash-merge them after `pr-ready` passes. `main` is the release branch: changes reach it only through a pull request from `dev`, squash-merged, and through the release-writer pull requests that **Cut Release** opens. Neither branch uses a merge queue.

After every squash merge into `main`, from `dev` or from a release, `main` must be merged back into `dev` so the two histories meet again. Skipping it makes the next `dev` pull request into `main` repeat changes `main` already has and conflict on the release version files. **Sync main into dev** (`sync-dev.yml`) runs on every push to `main`: when `dev` is missing commits from `main`, it opens the `chore: merge main into dev` pull request (or reuses the open one) and dispatches PR Checks for `main`'s head, because a pull request opened by `GITHUB_TOKEN` does not start them. It also turns on auto-merge with a merge commit, so the pull request lands by itself once `pr-ready` passes; `protect dev` allows merge commits for exactly this. Never squash it. A conflict keeps it open: resolve it on a branch from `dev` rather than on `main`. To open it by hand, for example before the workflow has reached `main`:

```bash
gh pr create --base dev --head main --title 'chore: merge main into dev' --body 'Brings the latest main back into dev.'
gh pr merge <number> --merge
```

### Validate A Stack Before Merge

Run **Desktop Builds** manually from the top pull request's branch with `full_validation=true` and `source_sha` set to its full, lowercase, 40-character head commit. That branch must contain the validation inputs. For example:

```bash
gh workflow run desktop-build.yml --ref <top-pr-branch> -f source_sha=<top-pr-head-sha> -F full_validation=true
```

The workflow checks out its immutable triggering commit for every native desktop build, golden test, and Linux desktop E2E suite. `source_sha` asserts that this commit matches the one you reviewed: a branch that moves before dispatch fails the assertion instead of validating another commit. It cannot select arbitrary code under another branch's cache scope. The revision summary records both the source and workflow commits. Verify `desktop-validation-ready` and the normal PR checks before handing off the stack. A later push or rebase requires new evidence for the changed commit.

Without the optional inputs, existing callers continue building their triggering commit and do not also run golden tests or Linux desktop E2E. This manual validation does not enqueue, merge, sign, or publish anything.

Native build jobs allow 180 minutes on macOS, 120 on Windows, and 90 on Linux. These budgets include separate native integration-suite rebuilds as well as the release build; macOS previously exhausted 90 minutes after passing its typography and editor suites. All test steps remain required, and a platform failure does not cancel the other platforms.

## Release Process

Version bumps, release tags, update manifests, and published assets are maintainer-managed through the **Cut Release** GitHub Actions workflow. The workflow detects desktop and mobile changes independently and derives their SemVer bumps from Conventional Commit metadata. Do not include release version changes in normal contributions unless a maintainer asks for them.

A non-dry cut must start at the current `main` commit. Its first run creates or reuses an immutable `release/version-*` pull request containing the version files and `tool/release/prepared_release.json`, then explicitly dispatches the required pull request checks. After `pr-ready` passes, squash-merge that bot-owned pull request. The merge event starts a separate Cut Release run, revalidates the plan against the merge parent, and builds, tags, and publishes only from the exact merged commit. A dry run only writes the plan summary and never creates a branch, pull request, tag, or release.

### Main Ruleset Rollout

The `protect main` and `protect dev` rulesets require `pr-ready`, require resolved review threads, and block deletion and force-pushes. `protect main` allows only squash merges; `protect dev` also allows merge commits for the `main` back-merge. Neither has a merge-queue bypass. Both name their branch explicitly rather than the default branch, so changing the default branch never moves the protection. Do not activate it until the release-writer pull request has merged and its writer path is present on `main`.

1. Run **Cut Release** on `main` with `dry_run=true`, preserve its successful run ID, and confirm the run title contains `dry_run=true`.
2. Run `dart tool/github/main_ruleset.dart --repository leynier/alera --dry-run-run-id <run-id>` and review the exact payload. This preflight verifies that `dev` is the default branch, the merged writer, successful dry run, live GitHub App IDs, and current ruleset state without changing the repository.
3. Run the same command with `--apply`. The script creates each ruleset when it is missing, updates one that differs, refuses to touch unexpected extra rulesets, and verifies the effective rules on `main` and `dev`.
4. Prove an ordinary direct push is rejected with a controlled empty-tree commit. The command below does not change the checkout or files. If GitHub unexpectedly accepts it, leave the harmless empty commit in history, fix the ruleset through the API or settings, and do not force-push it away.

```bash
git fetch origin main
probe_sha="$(printf '%s\n' 'test: verify main ruleset rejects direct push' | git commit-tree "$(git rev-parse 'origin/main^{tree}')" -p origin/main)"
if git push origin "$probe_sha:refs/heads/main"; then
  echo 'ERROR: main accepted an ordinary direct push' >&2
  exit 1
fi
```

5. Squash-merge an eligible pull request after `pr-ready` passes on its head.
