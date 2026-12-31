# Performance

Alera treats performance as a product contract. Optimization work starts with a reproducible profile capture, changes one bounded subsystem at a time, and verifies both timing and behavior before tightening a budget.

## Current Guardrails

- Shell and sidebar consumers select only the state they render; rapidly changing agent status is isolated below stable shell widgets.
- Resize gestures keep transient dimensions locally and persist them once at drag end.
- Markdown editor updates are indexed by workspace path and coalesced to one frame callback.
- `AleraMarkdownView` draws a long text in parts of about 2 KB, so an update of a streaming chat answer parses only the end of it: the parts that later text cannot change keep their parsed spans and layout. A part ends at a blank line that the Markdown parser itself reads as a separator between blocks, never inside a code fence or display math and never after a `\[` that is still open (`alera_markdown_settled_split.dart`). One block longer than that is parsed whole at each update. The parts depend on the text alone, so nothing is parsed again when an answer finishes, and the same answer opened from the history looks, copies and reads to a screen reader the same. The rule relies on every other block and inline construct of `gpt_markdown` ending at a blank line, so check that again when the package is upgraded; `alera_markdown_parts_test.dart` compares the parts with the full parse at every update.
- `AleraMarkdownView` keeps one `GptMarkdownThemeData` by the value of the text theme it is built from. The package parses a document again when that object changes, and `Theme.of` returns equal but new instances as soon as a few other themes are in use, so caching it per `ThemeData` instance parsed long mixed text at every rebuild.
- Filesystem watchers prefer native events, use low-frequency polling only as a recovery watchdog, and discard generated/build-tree churn before it reaches Dart.
- The explorer computes one Git status snapshot per workspace refresh and reuses it for expanded directories.
- The explorer restores its open folders one depth at a time and projects the tree once per depth, because each projection sends every loaded entry through the bridge and back.
- The full diff of a commit loads each changed file once and stops loading at the combined 512 KiB preview limit, so its cost grows with the files it shows rather than with their square. `render_diff_for_path` prints a whole diff to find one path and is only for a diff already limited to that path.
- An open delegated chat task reads its child when an event may change what it decides on, and every 5 seconds otherwise, instead of ten times a second. Streamed text wakes nothing. A new thing the task's monitor decides on needs a wake of its own; `chat_orchestration/readme.md` lists each one.
- Obsolete workspace searches are cancelled in Rust as soon as the query generation changes.
- Search in Files reads and matches files on up to four threads: the one that called it plus at most three helpers that all searches of a process share, never more than half of the processors, and none for a folder with fewer than 32 files to read. One thread walks, and results are taken in walk order, so matches, ids, order and truncation are those of a single thread. Each thread holds the content of one file (at most 5 MiB plus one 256 KiB read), at most 512 walked files wait, and reading ahead stops once the files read so far fill the result. The helpers end before the search returns, also when it is cancelled or fails (`workspace_search/helper_threads.rs`).
- Bundled Inter and JetBrains Mono assets remove runtime font-network and font-loader work.
- Terminal output is batched, byte-bounded in the host, character-bounded before Flutter rendering, and recovered from the host's per-client delivery cursor when a client falls behind, so a tab switch or a backpressure resync costs the bytes that were missed rather than a replay of the scrollback. A cold attach still replays, capped to what the emulator will keep. Restore and control segments are protected from the live-output backlog cap, and restore progress advances only for snapshot characters that reached the emulator. Per-client terminal sequence watermarks keep output included in an attachment snapshot before its control response and later output after it. RPC responses and runtime events use a separate control lane so terminal backpressure cannot disconnect the workbench.
- The scrollback the runtime host keeps for a terminal is stored in pieces of at most 64 KiB, and its limit drops the oldest bytes by moving an offset inside the first piece. An append therefore costs the size of the new output, however much is kept, also in a terminal restored with a full history. A piece is freed when all of it is dropped, so a terminal holds at most 64 KiB of output beyond its limit.
- Runtime command admission has separate bounded work and control budgets. Durable terminal history uses one serial writer per session, at most eight accepted 64 KiB batches, and completion polling rather than actor-side storage waits. Capacity or storage failures pause that session's PTY producer and retain accepted output for ordered retry. Checkpoints and retention trims share a barrier after accepted writes. A due checkpoint runs as soon as those writes end, so the stored history stays within its limit plus the output of one checkpoint interval while a program prints without pause; while it waits and runs, new output stays in the session's live batch, bounded by the same queue budget, and the program keeps printing. Graceful shutdown remains pending until accepted writes complete. Close requests retain their history barrier and retry outside the actor, with at most 32 pending requests and one timer of each history kind per session. Forced process termination or power loss can still lose bytes that have not reached storage.
- General process capture limits combined stdout/stderr to 16 MiB by default. Local callers may request up to 64 MiB and an optional deadline through the output-budget boundary; local long-running commands have no default deadline. The updated remote host retains its fixed capture budget and timeout contract. Overflow and cancellation terminate the process tree, collect the direct child, and cancel owned readers. An inbox response that grows beyond its budget during JSON encoding becomes an explicit completion error.
- Terminal output flushes are paced by a cadence floor (50 ms), so a process writing without pause cannot drive the frame loop at full vsync. The floor is measured from the moment a frame is requested, not from the flush that follows, or the vsync wait would be charged to the next interval too. A terminal that has been quiet still flushes on the very next frame, so echo latency while typing is unchanged. For 300 ms after the user types or sends a wheel report the floor drops to 33 ms, the measured 30 fps point, so a TUI redrawing under the wheel does not step at 20 fps; output nobody is interacting with returns to 50 ms. Delivery and frame scheduling park while the desktop window is hidden and resume from the host's delivery cursor.
- The terminal memory budget counts the allocated typed-data capacity of every xterm line, including capacity retained after a viewport shrink. Only panes currently on screen are pinned, so off-screen tabs in the active workspace obey the same budget as other cold terminals and restore from the host when selected again.
- xterm buffer rows are compacted the moment they scroll into history: the trailing all-zero capacity every row keeps for in-place edits is released, so a 10,000-line scrollback costs what its text actually occupies instead of `lines x columns x 16` bytes. Cells holding only a styled erase survive, wide-character placeholders are kept, and a history row that re-enters the viewport regrows with zero cells. A width resize re-compacts the rebuilt history. The parser also decodes input into preallocated code-point blocks instead of `String.runes.toList()`, and the painter reuses one `Paint` for solid rectangles, so sustained output allocates less on the UI isolate.
- Recurring pollers whose results nobody can see while the window is hidden park through `ForegroundParkedRefresh` (`lib/src/features/app_window/domain/foreground_parked_refresh.dart`): the resource snapshot and runtime host status probes stop their cadence on hide and refresh immediately on return, mirroring the update check scheduler. Stopping the resource poll is also what lets the sidecar's demand-driven sampler go idle.
- The workbench body watches agent status per terminal session of the visible workspace rather than the whole status map, so an agent transition in another workspace no longer rebuilds the active workbench tree.
- The mobile terminal retains its 33 ms sustained-output cadence. Its restore queue advances an offset inside each original chunk instead of allocating the remaining tail after every 64 KiB frame, preserves snapshots separately from the bounded live backlog, and releases the raw snapshot bytes once xterm owns the decoded restore.
- The mobile gateway gets a deeper terminal lane than the desktop socket, because a WAN send can stall for hundreds of milliseconds and the queue depth the local socket was tuned for turns one stall into a permanent pause. Depth only buys time: the mobile client answers the host's backpressure resync the same way the desktop does, which is what actually clears the pause.
- Animations that repeat for as long as work goes on (the spinner of a working agent, a running check, `AleraShimmerText`, and the progress of jobs that can take minutes) take their steps from one `AleraAnimationClock` (`lib/src/design_system/feedback/alera_animation_clock.dart`), 20 per second, so any number of them costs the frames of one. The clock has no timer while the window is hidden or while none of them is on the screen: `TickerMode` covers tabs and pages that are not shown, and a look at the render tree after a frame covers rows that a list keeps mounted beside its visible part. Reduced motion shows a still picture. A short loading state may keep a plain `CircularProgressIndicator`.

## Linux Startup Harness

Run:

```bash
make perf-linux
```

This launches a Linux profile build five times with `ALERA_PERF_TRACE=true`. The report at `.dart_tool/performance/startup_linux.json` contains every trace record, per-run normalized metrics, and median/p95/p99/MAD summaries for `runApp`, first-frame presentation, and first-frame build/raster/total duration.

The checked-in `tool/performance/linux_startup_budget.json` is a calibration ratchet. The default command reports violations without failing so measurements from different developer hardware remain informative. Pass `--enforce` only on a stable, comparable runner. The Startup Performance workflow captures three non-blocking samples under Xvfb on main and on its daily schedule, and uploads the report for trend inspection.

## macOS Resource Harness

Run the desktop app with release-like runtime characteristics and compile-time performance tracing:

```bash
make app-profile
```

In another terminal, capture a named scenario:

```bash
PERF_SCENARIO=idle PERF_DURATION_SECONDS=30 PERF_APP_PID=<profile-pid> make perf-macos-resources
```

The report under `.dart_tool/performance/resources_<scenario>.json` contains 250 ms samples and median, p95, and maximum CPU, RSS, and process counts. It separates the Alera app, runtime host, Flutter tooling, build runner, terminal descendants, provider CLIs, and the tracked total. Pass `PERF_APP_PID` whenever a Debug and Profile instance can coexist so the capture cannot select the wrong process.

Capture idle, a common workbench flow, a terminal-output burst, a quota refresh, and representative agent launches independently. Do not run `build_runner` during final captures. Its memory is development tooling and must be reported separately from the shipped app.

## Source Control Observation

Source Control observes only mounted Git surfaces in the selected workspace. Retained offstage content releases its observation through `TickerMode`, and the app foreground signal stops native watches while the window is hidden. Returning starts the watch before requesting one fresh snapshot. Background Git operations keep their execution lifetime without acquiring a visual watch; Watch and Fix retains its separate PR polling lifetime.

The native watcher discards access events, so reading Git status or a comparison cannot trigger another refresh. It resolves the checkout's actual Git directory and common directory, including linked worktrees, and ignores sibling worktree indexes. A single bounded wake token merges file, repository and catalog changes; batches have a quiet debounce and a maximum wait so sustained writes cannot starve the UI. Dart serializes reloads with one merged pending request. Comparisons also serialize expensive snapshots and merge intermediate revisions.

The changes list builds only the rows near its viewport, in the flat and the tree view and inside an expanded submodule. Rows with an action button share one measured height, so a scrollbar drag does not build the rows it skips. Each row is keyed by its file or folder, never by its position, so a press, a menu or a hover stays with its file when a refresh moves it. In the flat view, a press or a hover is lost when a submodule row without buttons appears above it. The row with the keyboard focus stays mounted while it is scrolled away. When the focused button leaves or is disabled, the focus goes to the same button of the same row, else to the same button of the row that takes its place, and otherwise rests on the list, where Enter does nothing. It never falls back to a button that was used before, because that can be Discard of another file. Typing a commit message rebuilds the message field and the primary button, not the list, and the files are sorted into groups and folders once per Git status, filter and group mode.

File edits refresh status and comparison while reusing repository metadata and the branch/remote catalog. Index changes refresh repository state without reloading the catalog. Ref/config changes and manual refresh invalidate both snapshots. PR busy/check updates recompute presentation from cached Git snapshots; changing the comparison base requests a new comparison. Counts retain their last successful values while a refresh runs.

The combined working tree diff scans the repository once per area and once for submodules, then reads each changed file with a diff limited to its own paths. A file whose state no longer agrees with the scan is looked up again.

A workspace comparison, which the details card and the submit dialog show, writes no objects to the repository. It takes the changed and untracked files into an index of its own, whose object store is in memory and knows the repository's store only as an alternate, which libgit2 never writes (`rust/alera-core/src/source_control/workspace_comparison/`). It holds at most 8 MiB of content. A file above 4 MiB, or one that no longer fits, is counted and dropped, and then it is a rename only when the repository already has its content: a large file that was moved and edited shows as a deleted and a new file. A new file above 4 MiB is hashed and counted piece by piece, unless a line ending or `ident` setting applies to it, which libgit2 can only do with the whole file in memory. A changed file is always read whole, because its lines need both versions. The last comparisons of all checkouts share 32 MiB, so the diff of one file shows the text that was compared. When its content is not kept, the file is read again and has to be the same, or the diff asks for a refresh. A commit of selected files writes their objects itself and checks all of them in the repository before the branch moves.

The Git history of a workspace that is a subfolder keeps the commits that changed a file inside it, compared with their first parent. Per commit it reads only the trees on the way to that folder and goes into the folder only where its id differs, so a commit elsewhere costs only those few trees, however many files it holds. The parents of each shown commit are looked up only among the commits walked up to the last shown one. The walk still reads every commit when the folder changed fewer times than the limit, and the root of a repository compares no trees.

## Resource Sampling Cadence

The sidecar's own process-table sweep is demand-driven: nothing samples until a client asks, and the ticker stops itself once they stop asking. The cadence is not fixed in the host. Each `resources.snapshot` request states the interval the caller polls at (`intervalMs`), and the host both samples at that interval and sizes its idle window around it. Closing the resource panel therefore makes the host proportionally cheaper rather than merely making the app ask less often.

Deriving the idle window from the stated cadence is what keeps it correct. When it was a fixed constant it had to agree with a polling interval chosen in Dart, the two drifted, and the ticker stopped under a chip that was still polling on time - which is what made the panel appear to work only while hovered. A client that states nothing gets the host's own defaults, so an older app is unaffected.

## Where A Frame's CPU Goes On Linux

Measured on a Wayland session with an Intel Arc GPU, Flutter 3.44.8, with `perf` at thread granularity against the installed release build while agents streamed into a visible terminal:

| thread | share of app CPU | what it is doing |
| --- | --- | --- |
| platform (`alera`) | 42.8% | pixman and `__memmove_avx`/`__memset_avx`; 23% of its samples are inside `gdk_cairo_draw_from_gl` |
| `io.flutter.raster` | 27.7% | the Flutter engine drawing |
| Rust threads | ~18% | the filesystem watcher and git work (sha1, zlib) |

`gdk_cairo_draw_from_gl` is GTK3 drawing a GL texture into a cairo context. When it cannot blit directly it reads the rendered surface back to RAM and composites it in software, so its cost scales with the window's pixels rather than with what changed on screen. `GDK_BACKEND=x11`, `GTK_CSD=0` and `GDK_GL=gles` were each measured against the default and all four landed within noise of one another (37-41% of a core), so this is not avoidable from the app side.

The lever that is available is the number of frames. CPU tracks the frame count almost linearly, and a frame that changes nothing still costs about 6 ms of CPU, so producing fewer frames is worth more than making any one of them cheaper. That is why the terminal has a flush cadence floor, and why the terminal painter was left alone: rendering a full screen of streaming text is 2.7-3.1 ms of raster out of 15-21 ms of CPU per frame.

Two benchmarks back this up, both on a real device (Xvfb works but rasterizes in software, so its numbers only compare against other Xvfb runs):

```bash
flutter test integration_test/terminal_render_benchmark.dart -d linux
flutter test integration_test/terminal_flush_cadence_benchmark.dart -d linux
```

The first drives xterm directly and pumps its own frames, reporting what a frame costs (`BENCH_PUMP_MS` sets the cadence). The second feeds output through `XtermTerminalRuntime` and lets the runtime schedule the flushes, reporting flushes per second and process CPU. The 2026-08-01 five-sample comparison reduced the median from 29.0 to 19.5 flushes/s and from 89.9% to 76.7% of one core. Neither is a pass/fail test; run one before and after a rendering change and compare.

## Flutter 3.47 Linux Renderer

Linux explicitly retains Skia in `linux/runner/my_application.cc`. Flutter 3.47 enables Impeller by default, but the upgrade comparison on the development machine found substantially higher terminal CPU and raster time. This uses Flutter's [supported Linux renderer opt-out](https://docs.flutter.dev/perf/impeller); macOS, Windows, and mobile retain their SDK defaults.

The initial comparison used Flutter 3.44.8 and 3.47.2, the same xterm2 revision (`45d34138`), native Linux debug builds, a 162x44-cell terminal, the default 16 ms pump delay, and five eight-second samples per scenario. Values below are medians; CPU is a percentage of one core, not the whole machine.

| Scenario | 3.44.8 CPU | 3.47.2 Impeller CPU | 3.44.8 Raster | 3.47.2 Impeller Raster |
| --- | ---: | ---: | ---: | ---: |
| One line per frame | 47.1% | 84.2% | 4.67 ms | 15.77 ms |
| One screenful per frame | 53.0% | 91.3% | 5.71 ms | 16.92 ms |
| Runtime flush cadence | 65.6% | 116.9% | 5.57 ms | 13.40 ms |

The host is an Intel Core Ultra 9 285H with 16 logical CPUs and Intel graphics on Ubuntu 26.04.1 / Mesa 26.0.8. It is a shared development desktop, not a dedicated benchmark runner. Separate SDK batches showed appreciable variation, so the final comparison alternates SDK order and reports raw samples, medians, and MAD. The no-output render scenario deliberately pumps frames; it must not be presented as idle application CPU. Final comparison results and their source revision are recorded in [upgrade PR #585](https://github.com/leynier/alera/pull/585). Keep the existing three-second restore target and investigate reproducible median CPU or latency regressions above 10% without changing benchmark budgets.

## Terminal Restore Harness

Run:

```bash
flutter test integration_test/terminal_restore_benchmark.dart -d linux
```

The benchmark mounts and starts `TerminalSurface` before timing, sends the default 2.56 MB snapshot with 420,000 ANSI escape characters, immediately follows it with a 1 MiB live-output backlog, and waits through the framework post-frame callback after the restore overlay is removed. It discards one warm-up and reports five measured replays, including accepted, first-chunk and framework post-frame latency, flushes, CPU, build and raster timings. The boundary starts when the snapshot event reaches Flutter, so it isolates the replay bottleneck and intentionally excludes tab selection, host attachment, storage and transport.

On the Linux development machine with Flutter 3.44.8 and the 20 Hz sustained-output cadence, the protected restore queue completed all five samples within the three-second target: 2,074.59 ms median, 2,369.25 ms p95 and maximum, 6.58 ms MAD, and exactly 40 flushes per restore. The three-second target is scoped to the default 10,000-line, 2.56 MB replay budget. Larger user-configured histories preserve their additional content and scale with payload size. This is a comparison benchmark rather than a timing assertion because desktop hardware and display composition materially affect the result.

## Quick Open Search Harness

Run the non-gating 40,000-path Quick Open benchmark on Linux:

```bash
flutter test integration_test/quick_open_benchmark.dart -d linux
```

The harness creates 40,000 files, starts one snapshot index, verifies that every eligible file was indexed, and sends 100 FRB queries. It reports the scan duration and query p50/p95. The query path measures native indexing and ranking plus the FRB call, while the dialog itself is covered by `test/widget/quick_open_dialog_test.dart`; compare results on the same machine and Flutter revision. The working tree is temporary and is removed after the run.

## Measurement Rules

- Compare before and after on the same machine, Flutter revision, build mode, display setup, and power mode.
- Use at least five samples for optimization decisions; use median for typical latency, p95/p99 for tail latency, and MAD for run noise.
- Treat a first-frame total above 16.7 ms as a missed 60 Hz frame and above 8.3 ms as a missed 120 Hz frame.
- Keep tracing compile-time gated. `ALERA_PERF_TRACE` is false in ordinary builds, so instrumentation does not format records or emit timeline events in production.
- Attribute child-process RSS to the CLI or terminal workload that owns it. Do not present Flutter JIT, `flutter run`, build hooks, or `build_runner` memory as shipped application memory.
- Prefer eliminating work, narrowing invalidation, batching, cancellation, and bounded queues before protocol or architecture changes.
- Change the terminal JSON protocol only after profiling shows serialization costs at least 2 ms per frame or 20% of the measured hot path; current evidence does not meet that gate.

## Runtime Admission And Durable History

Runtime work admission has 256 command slots and a combined 64 MiB payload budget. Control admission has 128 slots and 16 MiB. Client lines up to 1 MiB use control capacity; larger lines use work capacity, preserving valid base64 dictation audio up to the existing 25 MiB audio contract. These limits cover admitted commands, not all transport, decoding, active-job or per-client memory. Socket readers wait for capacity in order. Relay peers reserve one control slot for cancellation cleanup before registration; their encrypted envelope limit remains 1 MiB.

Each session has one serial history writer with at most eight accepted 64 KiB batches and retained completion copies. Saturation or storage failure pauses its producer; checkpoint, retention and teardown wait behind the writer barrier. At most 32 close requests can be pending, each with at most 1 MiB of retained request data, and timers are coalesced per session and kind. A permanent storage failure keeps graceful close pending; forced exit or power loss may lose bytes not yet persisted.

Remote retirement captures the local transport process identities before contacting the owner and transfers those shutdown guards through final preparation. A transport failure releases capture without terminating the live pointer; deferred history cleanup retains the original guards. PID, start-time and OS session verification stay strict, and resource removal waits for verified process closure.
