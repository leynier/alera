# antigravity provider

This crate adapts the Antigravity CLI's ACP server, `agy acp` 1.5 or newer, to the shared Rust provider contract through `alera-provider-acp`.

Launch, authentication, profile isolation, permission modes, and resume behavior follow the development reference at [reference_projects/t3code](../../reference_projects/t3code), whose revision is recorded by the repository gitlink, primarily `apps/server/src/provider/Drivers/AntigravityDriver.ts`, `provider/antigravityAuthSupport.ts`, `provider/acp/AntigravityAcpSupport.ts`, and `AntigravityProtocol.ts`. It runs `agy acp --gemini-dir <profile> --app-data-dir antigravity-acp` with `agy` found on PATH (`--gemini-dir` is the profile directory, else a configured `GEMINI_HOME`, else omitted so the CLI uses `~/.gemini`), then the configured arguments. Configured arguments that already start with `acp`, and a custom executable named `agy_acp_server*`, run exactly as configured. Profile launches set `GEMINI_HOME`, `AGY_ACP_FORCE_FILE_STORAGE`, and an isolated temporary directory with explicit environment overrides preserved, and link `AGENTS.md`, `GEMINI.md`, `config/skills.json`, `config/skills` and `antigravity-cli/skills` from `~/.gemini` into the profile, after T3 Code `e923b5d8d8`, so threads keep the user's global rules and skills; a file or folder the profile owns is left alone and a link whose target is gone is removed.

# Runtime Version

`initialize` refuses a runtime that reports a version below 1.5.0, before any sign-in, with what to install (`unsupported_runtime_message`): the 1.4 `agy_acp_server` reports `agy_acp_server_1.4.x`. A runtime that reports no parseable version is let through. On 1.5.0 and newer a message sent during a running turn is a second `session/prompt`, which agy reads as a steer; the turn then ends with that prompt's response, and nothing is cancelled, so subagents and running commands keep going (T3 Code `cfd24da4a7`).

# Permission Modes

The 1.5 CLI lists `default`, `accept-edits`, `auto` and `plan` and rejects the 1.4 `yolo` and `auto_edit`. As in T3 Code's `antigravitySessionMode`, a session runs in `default`, or in agy's `auto` for Auto when the session lists it, and Alera answers permission requests from the runtime mode: Full access allows every request, Auto-accept edits allows reads and edits, deletes and moves whose every path resolves inside the thread's folder (links resolved, anything unreadable asks), and Supervised and Auto ask.

The crate does not bundle or copy the proprietary host. The executable, working directory, profile path, and environment are configurable; ACP wire handling remains in the shared Rust client/runtime.

# Questions

Antigravity asks a question through `session/request_permission` with a `toolCall.toolCallId` of `interaction_*`, and its options are answers rather than approvals. As in T3 Code's `AntigravityProtocol.ts`, such a request with unique, non-blank `optionId`s opens one single-choice question (`allowCustomAnswer: false`) with the tool call's title (cut to 8000 characters) and the option names as labels (cut to 512). The answer is sent as the selected `optionId`; a label only one option carries resolves to its id, Skip (no answers) and Stop answer `cancelled`, and any other answer is refused while the question stays open. An approval cannot answer it. A malformed interaction, and every other agent's permission request, stays an approval.

# Client Identity

The adapter identifies as `alera` (`ANTIGRAVITY_CLIENT_NAME`, with the crate version), as T3 Code does since `agy acp` 1.5.1 offers every model to every ACP client; older runtimes offered Claude and GPT only to allowlisted editors such as Zed, which Alera no longer impersonates. Client file reads and writes stay off (`fs.readTextFile` and `fs.writeTextFile` false), so the agent keeps its native diff edits instead of whole-file client writes.

# Models And Thinking Levels

The runtime has no session-free model listing, so `discover_models` starts a short-lived session: it spawns the configured runtime with no model in a new private temporary working directory, reads the session's model option (`session_model_choices`, the current model as the provider default, a name several models share labelled with each id) and the `thought_level` option of the current model. When that option exists (runtime 1.4 reports thinking as its own option, 1.3 encoded it in model ids such as `gemini-3.8-flash-high`), it selects every other model in turn to read its levels, a model the runtime refuses getting none, and selects the current model again. It then closes the runtime, removes the session's `antigravity-acp/conversations/<uuid>.*` files and `brain/<uuid>` directory under the profile root (the profile directory, else `GEMINI_HOME`, else `~/.gemini`) only when the session's `.meta` records the probe's own working directory, and removes that directory. Each probe request waits at most 20 seconds.

A thinking level is a canonical `reasoningEffort` written to the session's `thought_level` option after the model, at start and before a turn. Before a session exists the adapter reports that wire support, so the runtime may pass a level the catalog verified; a live session reports its current model's levels, and a model without levels refuses one.

# Missing Runtime

When the configured executable does not exist, `spawn` fails with `MISSING_RUNTIME_MESSAGE`, "The Antigravity CLI (agy) was not found. Install Antigravity CLI 1.5 or newer so `agy` is on PATH, or set a custom executable path in Providers Settings.". It names no path and keeps "not found", so the runtime still reads it as a missing provider; other spawn failures keep their transport error. The provider catalog gives the same reason when the executable is not installed, and Providers Settings names the CLI it looks for.
