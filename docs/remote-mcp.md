# Remote MCP

Alera exposes one remote Model Context Protocol endpoint, `https://api.alera.build/v1/mcp`, protected by OAuth 2.1. Any runtime signed in to an Alera account, whether started by the desktop app or by `alera runtime start`, can opt in to MCP Control. An MCP client such as Claude, ChatGPT, Cursor, or Claude Code then lists the runtimes the user granted and runs Alera CLI operations on one of them per call.

The same tool catalog is also served locally by `alera mcp serve` over stdio, without the cloud.

The website also distributes this remote connection and the four MCP workflow skills as one [downloadable plugin](https://alera.build/docs/plugin), with a setup skill, listing metadata, and the Alera logo. Its package is generated from `edge/skills/` during the landing build; see [Plugin Bundle](plugin-bundle.md) for packaging and versioning. Installing it does not enable MCP Control or change a runtime's permissions.

## Decisions

- MCP Control is a per-runtime opt-in with four ordered levels: `off` (default), `read`, `full`, and `admin`. Each level allows everything the previous one does: read tools need `read`, execute tools need `full`, and administrative tools need `admin`. A runtime never moves to `admin` on its own; the user has to choose it. Remote Access for the phone stays a separate setting. Either one keeps the cloud link open.
- The privacy boundary differs from the mobile relay. An MCP client sends tool arguments over TLS to the edge, so the edge and the cloud gateway handle tool arguments and results in plaintext while forwarding them. Neither stores them. The audit log keeps metadata only: tool name, runtime, client, time, outcome, and duration. Terminal traffic between a phone and a runtime remains end-to-end encrypted and unchanged.
- The Rust cloud service is the only authorization server. It adds standard OAuth endpoints, Dynamic Client Registration, Client ID Metadata Documents, a consent page, and a device authorization flow for headless runtimes. Google and GitHub remain the identity providers.
- The MCP endpoint lives in the edge Worker, because Cloud Run requests time out after 30 seconds and the runtime socket already lives in the relay Durable Object. The edge is stateless: it builds no MCP session and keeps nothing between requests.
- The runtime is the source of the tool catalog. Each tool maps to one typed `alera` CLI invocation with `--json`, so the MCP tools keep the CLI's exact semantics. The edge serves a generated copy of the catalog and adds the `runtime` argument.
- Every routed call carries a short-lived call grant signed by the cloud for one runtime, account, tool, and call id. The runtime verifies it against the published JWKS and refuses replays before running anything, so a frame without such a grant cannot drive a runtime. The edge stays inside the trust boundary: it serves the JWKS and forwards the arguments, which the grant does not cover.
- A call names its runtime with `runtime` (name or id). When the grant reaches exactly one connected runtime, `runtime` may be omitted. Nothing is remembered between calls, so concurrent conversations cannot move each other.
- The consent page grants a list of runtimes, or every runtime including future ones, plus scopes. `mcp:read` is always granted. `mcp:execute` starts unchecked for dynamically registered clients and checked for clients identified by an HTTPS metadata document. Its explanation says execution can run commands and access files with the runtime user's permissions. `mcp:admin` is offered only when the client requests it, behind an "Allow administrative tools" box that starts unchecked, and it is granted only together with `mcp:execute`. A tool needs both barriers: the scope of its class on the grant and a high enough MCP Control level on the runtime. Existing grants keep the scopes they were given.
- Runtime names are chosen by the user, unique per account (case-insensitive) when set explicitly, and sent again on every sign-in so the cloud never reverts to the host name. Renaming needs a signed-in account so the cloud can reserve the name. Host-name defaults, or a name carried into another account, can still repeat; name-based calls then fail with `runtime_ambiguous` and list the ids.
- `full` is not a sandbox. Execute tools can type into terminals (`write_terminal`, `pulse`), open a tab that runs a command, change a project's setup and run it, or give an automation a precheck command, so a `full` client can run any command the runtime's user can, including the CLI commands no tool exposes. The excluded commands are kept out of the catalog, not out of reach. Grant `full` only to clients trusted with a shell.
- Long operations are bounded. Waiting tools accept at most 50 seconds because hosted MCP clients abandon HTTP calls after about a minute; the agent polls again.

## Architecture

```text
MCP client --OAuth 2.1 (PKCE, DCR or CIMD, resource=/v1/mcp)--> Cloud Run authorization server
   |
   | POST /v1/mcp (JSON-RPC, Bearer access token)
   v
Edge Worker --GET /v1/mcp/runtimes, POST /v1/mcp/calls--> Cloud Run (grant check, audit, call grant)
   |
   | Durable Object fetch /mcp/call
   v
RuntimeRelayDurableObject(runtime) --"~mcp" frame--> runtime host --verifies call grant--> alera <command> --json
```

## Authorization Server

The issuer is `ALERA_ISSUER` (`https://api.alera.build`). The protected resource is `ALERA_MCP_RESOURCE` (default `{ALERA_PUBLIC_BASE_URL}/v1/mcp`).

| Endpoint | Purpose |
| --- | --- |
| `GET /.well-known/oauth-authorization-server` | RFC 8414 metadata, including `client_id_metadata_document_supported` and `authorization_response_iss_parameter_supported` |
| `GET /.well-known/oauth-protected-resource` and `/.well-known/oauth-protected-resource/v1/mcp` | RFC 9728 metadata for the MCP resource |
| `POST /oauth/register` | RFC 7591 registration of public clients (`token_endpoint_auth_method: none`) |
| `GET /oauth/authorize` | Validates the request and shows the sign-in page |
| `GET /oauth/login` | Starts the Google or GitHub leg for a pending authorization or device request |
| `GET /oauth/callback` | Provider callback; shows the consent page |
| `POST /oauth/consent` | Approves or denies; redirects to the client with `code`, `state`, and `iss` |
| `POST /oauth/token` | `authorization_code` and `refresh_token` grants; clients authenticate with `none` (PKCE only) or `private_key_jwt` |
| `POST /oauth/revoke` | RFC 7009 revocation; no client authentication, because holding the token is enough to revoke it |
| `GET /device` | Device sign-in page for headless runtimes (`?user_code=` jumps past code entry) |

Rules:

- PKCE S256 is mandatory. Authorization codes are single-use, stored as hashes, and expire after five minutes. Replaying a code revokes the grant.
- Redirect URIs must match a registered value exactly. Allowed forms: `https`, loopback `http` (`127.0.0.1`, `localhost`, `[::1]`, any port), reverse-domain private-use schemes (RFC 8252), and the known client schemes `cursor`, `vscode`, `vscode-insiders`, `windsurf`, `zed`, and `kiro`. Other schemes, such as OS handlers, are refused.
- Every client registered itself, so any error in an authorization request renders a page instead of redirecting; only the user's Allow or Deny returns to the client.
- The consent page labels application names as self-reported, prominently marks dynamically registered clients as unverified, and shows the destination that receives authorization. It names the publisher of a metadata-document client and warns when its redirect host differs, while making clear that Alera has not reviewed the application. A metadata publisher is not an Alera endorsement.
- No log may hold an authorization code, state, or user code. The edge forwards the query of `/oauth/authorize`, `/oauth/callback`, and `/device` to the origin as a form body, so Cloud Run request logs record only the path; the cloud's own request spans record only the path; and the Worker runs with invocation logs off, because they record full URLs.
- The edge limits sign-in traffic by address with dedicated limiters: `OAUTH_REGISTRATION_LIMITER` (10 per minute) for `/oauth/register`, `OAUTH_LIMITER` (600 per minute) for `/oauth/token`, `/oauth/revoke`, and `/v1/auth/device/token`, and `BROWSER_LIMITER` (30 per minute) for the sign-in, consent, and device pages, which also bounds user-code guessing. Registration remains keyed by address even when an Authorization header is supplied. If its dedicated binding is absent, registration falls back to the address burst limiter instead of the higher OAuth limit.
- A `client_id` that is an `https` URL is a Client ID Metadata Document. The cloud fetches it over HTTPS only, refuses private, loopback, and link-local addresses, caps the response at 16 KiB and five seconds, and requires the document's `client_id` to equal its URL.
- Every client has exactly one token endpoint authentication method, stored in `mcp_clients.token_endpoint_auth_method`, and `POST /oauth/token` enforces that method: a `private_key_jwt` client never redeems without an assertion, and a public client that sends one is refused with `401 invalid_client`. Dynamically registered clients are always public. A metadata document client gets `private_key_jwt` when it declares that method with an `https` `jwks_uri` (and, if present, a `token_endpoint_auth_signing_alg` of `RS256`, `PS256`, or `ES256`); a client that declares no method or `none` is public; a client that declares a method Alera cannot use but lists `none` in `token_endpoint_auth_methods_supported` falls back to public (ChatGPT declares `private_key_jwt` and lists both); anything else is refused at authorization.
- A `private_key_jwt` client sends an RFC 7523 assertion (`client_assertion_type=urn:ietf:params:oauth:client-assertion-type:jwt-bearer`) on both the code and the refresh grant. It must be signed with `RS256`, `PS256`, or `ES256` by a key from the client's `jwks_uri` (named by `kid`, or the only key published), carry `iss` and `sub` equal to the `client_id`, an `aud` that includes the issuer or the token endpoint URL, an `exp` at most five minutes ahead, and a `jti`. Each `jti` is accepted once per client (`mcp_client_assertions`, purged after expiry). The client is authenticated, and must be the client the code was issued to, before the code is consumed or treated as a replay, so a caller without the key cannot spend or revoke a stolen code. The `client_id` form field may be omitted; the assertion subject then names the client.
- Client JWKS are fetched with the same guards as metadata documents and cached per instance for ten minutes. Each JWKS is fetched by one request at a time and at most once a minute, failed attempts included, and requests that miss during a fetch wait for its result, so an unknown `kid` or an unreachable host cannot amplify unauthenticated token requests into fetches. The cache holds up to 1,024 URIs; when every entry is still inside its rate window, a new URI is refused until one frees up rather than evicting another URI's guard.
- Invalid `client_id` or `redirect_uri` renders an error page instead of redirecting.
- `resource` is optional; when present it must equal the MCP resource. `scope` defaults to `mcp:read mcp:execute` and never includes `mcp:admin` by default. A request that names `mcp:admin` also requests `mcp:execute`, and consent still decides whether to grant it. The metadata `scopes_supported` and the registration response `scope` list `mcp:read`, `mcp:execute`, and `mcp:admin`.
- The sign-in, consent, and device pages send `Content-Security-Policy` with `frame-ancestors 'none'` and a `form-action` that admits the client's redirect origin, because the consent form's response redirects there. The edge removes cookies, so the flow carries a single-use consent token in the form instead.
- Access tokens are Ed25519 JWTs (`typ: at+jwt`) valid for 15 minutes with `aud` equal to the MCP resource, `client_kind: mcp`, `client_id` equal to the OAuth client id, `gid` equal to the grant id, `sid` equal to the refresh family, and `scope` from the grant. They are rejected by every other cloud route because the audience differs.
- Refresh tokens reuse the rotating refresh families (`client_kind = 'mcp'`, `client_id = grant id`). Revoking a grant revokes its families, and `POST /oauth/revoke` with any token of a grant revokes the whole grant, because each grant has one session.
- OAuth endpoints use the standard snake_case field names and `{ error, error_description }` errors; every other route keeps camelCase and `{ error: { code, message } }`.
- Unknown scopes such as `offline_access` are ignored, and `mcp:read` is always granted. A token request may omit `redirect_uri`; when present it must match.
- `ALERA_MCP_ENABLED=false` removes the metadata, registration, authorize, token, revoke, and gateway routes. Device sign-in, grant listing, and runtime naming keep working.
- The web login uses `{ALERA_PUBLIC_BASE_URL}/oauth/callback`. Each provider needs a client that admits that redirect. Google desktop clients only accept loopback redirects, so production sets a separate Google web client (`ALERA_WEB_GOOGLE_CLIENT_ID` from `web_google_oauth_client_id`, `ALERA_WEB_GOOGLE_CLIENT_SECRET` from the `alera-web-google-oauth-client-secret` secret). A GitHub OAuth App accepts several redirect URIs, so production reuses the desktop app with that callback added and leaves `ALERA_WEB_GITHUB_CLIENT_ID` and `ALERA_WEB_GITHUB_CLIENT_SECRET` unset. Without web credentials a provider reuses the native client.

### Device Authorization

Headless runtimes (an SSH box without a browser) sign in with a device flow:

1. A runtime that still holds an active session cannot start a device sign-in (`409 runtime_already_signed_in`), because the request is unauthenticated and runtime ids are not secret. The confirmation page warns when the code would reconnect an existing runtime.
2. `POST /v1/auth/device` with `{ "clientId": "<runtime id>", "clientKind": "runtime", "deviceName": "<name>" }` returns `{ deviceCode, userCode, verificationUri, verificationUriComplete, expiresIn: 600, interval: 5 }`. The user code looks like `ABCD-EFGH`.
3. The user opens the verification URI on any device, signs in with Google or GitHub, and confirms the runtime name shown on the page. The confirmation posts to `/oauth/consent` with a `device` field.
4. The runtime polls `POST /v1/auth/device/token` with `{ "deviceCode" }`. Pending polls fail with `authorization_pending`, too-fast polls with `slow_down`, expiry or reuse with `expired_token`, an unknown code with `invalid_device_code`, and denial with `access_denied`. Approval returns the normal token envelope once. The runtime treats an edge `429` like `slow_down`.

## Account And Runtime APIs

These use the existing runtime and mobile access tokens.

| Endpoint | Caller | Result |
| --- | --- | --- |
| `GET /v1/mcp/grants` | runtime or mobile | `{ grants: [{ id, clientId, clientName, redirectHost, scopes, allRuntimes, runtimeIds, createdAt, lastUsedAt }] }` |
| `DELETE /v1/mcp/grants/{id}` | runtime or mobile | Revokes the grant and its refresh families; `204` |
| `PUT /v1/runtime/name` | the runtime itself | `{ name }` (1-64 characters, unique per account ignoring case) returns `{ id, name }`; `409 runtime_name_taken` |
| `PUT /v1/runtime/capabilities` | the runtime itself | `{ mcpAccess, mobileAccess }` returns `204`. Sent when MCP Control changes, because a runtime that turns both features off stops requesting relay grants |
| `POST /v1/relay/grants` | runtime | Adds optional `mcpAccess` (`off`, `read`, `full`, `admin`; absent means `off`) and `mobileAccess` (absent means `true`). The cloud stores both on the runtime row and copies them into the runtime's relay grant claims |
| `GET /v1/mobile/runtimes` | mobile | Excludes runtimes whose last grant reported `mobileAccess: false` |

## Gateway APIs

The edge calls these with the MCP client's own access token.

The edge returns `404` for `/v1/mcp/calls` and everything under it on the public route, so only the edge itself can obtain call grants.

- `GET /v1/mcp/runtimes` returns `{ runtimes: [{ id, name, online, mcpAccess, lastSeenAt }] }` for the runtimes the grant reaches. `online` means the runtime requested a relay grant in the last active window and its last report had MCP Control on. A runtime that stops without reporting stays listed as online until that window passes; calls to it fail fast with `runtime_offline`.
- `POST /v1/mcp/calls` with `{ runtime?, tool, access }` resolves the runtime and records the call:
  - `runtime` matches an id exactly or a name ignoring case. Unknown, ungranted, and transferred runtimes all fail with `404 runtime_not_found`. A name shared by several runtimes fails with `409 runtime_ambiguous`.
  - Without `runtime`, exactly one connected runtime is chosen; none fails with `404 no_runtime_available`, several with `409 runtime_required`. The error message lists the candidate names.
  - `access` is `read`, `execute`, or `admin`. `execute` needs the `mcp:execute` scope and `admin` needs the `mcp:admin` scope (`403 insufficient_scope`; for `admin` the message asks the user to reconnect and allow administrative tools). A runtime reporting `off` fails with `409 runtime_mcp_disabled`; `read` refuses execute tools with `403 runtime_read_only`; any level below `admin` refuses administrative tools with `403 runtime_not_admin`.
  - The response is `{ callId, runtimeId, runtimeName, grant, expiresIn }`. `grant` is an Ed25519 JWT with `typ: mcp-call+jwt`, `aud: alera-runtime-mcp`, a 120-second lifetime, `jti` equal to the call id, and claims `accountId`, `runtimeId`, `grantId`, `clientId`, `clientName`, `tool`, and `access` (`read`, `execute`, or `admin`).
- `POST /v1/mcp/calls/{id}/outcome` with `{ outcome, durationMs }` completes the audit row once and returns `204`; a second outcome returns `409 call_already_completed`. Outcomes are `ok`, `tool_error`, `runtime_offline`, `timeout`, and `failed`.
- Missing or invalid bearers return `401` (`missing_bearer`, `invalid_token`); a revoked grant or session returns `401 session_revoked` or `invalid_session`, which the edge turns into a `401` with `WWW-Authenticate`.

The audit row (`mcp_calls`) is written before the runtime is contacted. A missing outcome never causes a retry. Rows are deleted after 30 days.

## Edge MCP Endpoint

`/v1/mcp` implements stateless Streamable HTTP:

- `POST` accepts one JSON-RPC message and answers with `application/json`. Notifications return `202`. `GET` and `DELETE` return `405` because the server keeps no sessions or streams. `OPTIONS` answers CORS preflight.
- Supported protocol versions: `2026-07-28`, `2025-11-25`, `2025-06-18`, and `2025-03-26`. Handshake clients keep using `initialize`, which negotiates among the three older versions (an unknown requested version gets `2025-11-25`) and answers exactly as before.
- A `2026-07-28` request carries its version in `params._meta["io.modelcontextprotocol/protocolVersion"]` and the `MCP-Protocol-Version` header. A header that disagrees with `_meta`, or an `Mcp-Method` or `Mcp-Name` header (base64 sentinel form accepted) that disagrees with the body, gets `400` with `-32020` (HeaderMismatch). A version the edge does not serve gets `400` with `-32022` and `data: { supported, requested }`. Modern results add `resultType: "complete"`, and an unknown method answers `404` with `-32601`.
- Methods: `initialize`, `server/discover`, `ping`, `tools/list`, and `tools/call`, plus `events/list`, `events/subscribe`, and `events/unsubscribe` while MCP Events is on. Anything else returns `-32601`.
- `server/discover` returns `{ resultType, supportedVersions, capabilities, serverInfo, _meta["io.modelcontextprotocol/serverInfo"], instructions }`; `capabilities` is `{ tools: { listChanged: false } }` and gains `events: {}` only while `MCP_EVENTS_ENABLED=true`.
- A missing or invalid bearer returns `401` with `WWW-Authenticate: Bearer resource_metadata="<resource metadata URL>", scope="mcp:read mcp:execute mcp:admin"`. A token without `mcp:execute` calling an execute tool, or without `mcp:admin` calling an administrative tool, gets a tool error naming the missing scope without contacting the cloud.
- `tools/list` serves `edge/src/mcp/tool_catalog.json` plus the gateway tool `list_runtimes` and the skill tools `list_skills` and `read_skill`. Each runtime tool gains an optional `runtime` string argument.
- Every tool other than the two skill tools ends its description with a reminder to read the matching Alera skill first, and the server instructions say the same.
- Calls are limited per token by the `MCP_LIMITER` binding.
- `tools/call` asks the cloud for a call grant, then calls the runtime's Durable Object at `/mcp/call` with `{ callId, grant, tool, arguments, timeoutMs }`. The object answers `{ ok: true, result }` or `{ ok: false, code, message }`. The edge records the outcome with `waitUntil`.

### Code Mode Pilot

Code Mode is an opt-in alternative tool surface on the same `/v1/mcp` endpoint, built on `@cloudflare/codemode`. Production allows it (`wrangler.jsonc` sets `MCP_CODE_MODE_ENABLED=true` and binds `MCP_CODE_LOADER`), but each client still has to ask for it; every other client keeps the standard tools.

- A request is served in Code Mode only when the Worker has `MCP_CODE_MODE_ENABLED=true`, a `worker_loaders` binding named `MCP_CODE_LOADER` exists, and the client sends `Alera-MCP-Mode: code` or calls `/v1/mcp?mode=code`. Otherwise the request is answered exactly as above, including when a client asks for Code Mode while it is off. The URL, the OAuth resource, and the token audience do not change.
- `tools/list` returns two tools, and `initialize` and `server/discover` return Code Mode instructions:
  - `search { query, limit? }` (read-only, answered by the edge): ranks `list_runtimes`, `list_skills`, `read_skill`, and the catalog tools by keyword and returns TypeScript declarations of the best matches (default 5, at most 25) as `alera.<name>(input)`, each tagged `[read]`, `[execute]`, or `[admin]`, followed by the names of up to 12 further matches. An exact tool name returns only that tool.
  - `execute { code }`: runs a JavaScript async arrow function of at most 64 KiB in a fresh Worker Loader sandbox with `globalOutbound: null` and no bindings, so `fetch()` and `connect()` throw and no token or origin credential is reachable. Each `alera.<name>(input)` call goes through the same path as `tools/call`: the scope check, the call grant, the audit outcome, and the runtime's MCP Control level. It resolves to the tool's `structuredContent` (else its parsed text) and throws an `Error` carrying the tool error text. Unknown names throw `Tool "<name>" not found`.
- Limits per execution: 25 tool calls, 4 at a time, and 55 seconds. Each nested call is also charged to the token's `MCP_LIMITER` key. The return value comes back as text, structurally truncated to about 6,000 tokens, followed by `console` output; an uncaught error returns `isError` with `error: <message>`. When the cloud rejects the token during a nested call, the whole request answers `401` with `WWW-Authenticate`.
- Standard tool names sent to `tools/call` in Code Mode fail with `-32602` and point to `execute`.
- `bun run pilot:code-mode` (from `edge/`) runs the handler in workerd with a real Worker Loader binding and local fixtures, checks the sandbox boundary, and prints the context size of both modes for two representative tasks.
- The Worker Loader binding needs a Workers Paid account with Dynamic Workers (open beta), which the production account has. Every `execute` loads a new Dynamic Worker, billed per unique Dynamic Worker beyond the plan's monthly allowance. Setting `MCP_CODE_MODE_ENABLED` to `false` turns Code Mode off without removing the binding.

## Runtime Link Frames

MCP traffic shares the runtime's existing relay WebSocket. A frame uses the normal relay wire layout (two-byte client id length, client id, payload) with the reserved client id `~mcp` and a UTF-8 JSON payload. Mobile client ids may not start with `~`.

- Durable Object to runtime: `{ "type": "mcp.call", "id", "grant", "tool", "arguments", "timeoutMs" }` and `{ "type": "mcp.cancel", "id" }`.
- Runtime to Durable Object: `{ "type": "mcp.result", "id", "result": { "content", "structuredContent"?, "isError" } }` or `{ "type": "mcp.result", "id", "error": { "code", "message" } }`.
- A single frame is at most 1 MiB; the runtime truncates command output to stay under it, and answers a call frame it cannot read with an `invalid_call` error instead of leaving the caller waiting.
- The object only routes to a runtime socket whose relay grant carries `mcpAccess` `read`, `full`, or `admin`, rejects pending calls when that socket closes, and never forwards `~mcp` frames to phones.
- The relay grant's `mobileAccess: false` makes the object refuse phones with `relay_runtime_unavailable`, and the runtime ignores phone handshakes while Remote Access is off.

## Runtime

- Settings live in `runtimeMetadata`: `settings.mcp.access` (`off`, `read`, `full`, `admin`) and `settings.runtime.name`.
- The relay link starts when an account is signed in and Remote Access or MCP Control is on, and restarts when either changes.
- The runtime verifies each call grant (issuer, audience, signature, expiry, runtime id, account id), checks the tool exists and that its access level is allowed by the local setting, and runs at most four calls at once.
- Each tool runs the runtime's own `alera` binary with `--json` and a bounded timeout. The process inherits the runtime's environment, so it talks to the same runtime.

Host requests (local clients only; never forwarded by a satellite or accepted from a phone):

| Request | Payload | Result |
| --- | --- | --- |
| `mcp.settings.get` | none | `{ access, runtimeName, effectiveRuntimeName, accountConnected, relay }` |
| `mcp.settings.update` | `{ access?, runtimeName? }` | Same shape as `mcp.settings.get`; renames in the cloud when signed in |
| `mcp.grants.list` | none | `{ grants }` from the cloud |
| `mcp.grants.revoke` | `{ grantId }` | `{ revoked: true }` |
| `account.signIn.device.start` | none | `{ userCode, verificationUri, verificationUriComplete, expiresAt }`; completion emits `aleraAccountChanged` |

## CLI

- `alera account status`, `alera account login [--provider github|google] [--device]`, `alera account logout`
- `alera runtime rename <name>`
- `alera mcp status`, `alera mcp enable [--read-only]`, `alera mcp disable`, `alera mcp apps`, `alera mcp revoke <grant-id>`
- `alera mcp tools` prints the catalog; `alera mcp serve [--read-only]` runs the stdio server against the local runtime
- The endpoint printed by `alera mcp status` follows `ALERA_CLOUD_URL`, so a development runtime shows its local cloud

## Tool Catalog

The catalog is defined in `rust/alera-cli/src/mcp_tools/`. `edge/src/mcp/tool_catalog.json` is generated from it and a Rust test fails when they differ. Regenerate it with `ALERA_UPDATE_MCP_CATALOG=1 cargo test -p alera-cli mcp_tool_catalog_matches_edge_copy`.

Each entry has `name`, `title`, `description`, `access` (`read`, `execute`, or `admin`), `timeoutSeconds`, `inputSchema`, and `annotations`. The edge accepts catalog versions 1 and 2; version 2 is the one that may contain `admin` tools.

Tools that read terminal output drop the `dataBase64` copy of the text before returning it.

## Skills

MCP clients get Alera skills written for them: sisters of the CLI skills in `skills/`, but naming MCP tools instead of `alera` commands. They live only in the edge, so runtimes neither ship nor serve them:

- **Sources:** `edge/skills/<name>/SKILL.md` and `references/*.md`. `bun tool/skill_catalog.ts` builds `edge/src/mcp/skill_catalog.json` from them, after checking that each `name` matches its folder, `description` and `metadata.version` are present, and file names and sizes are allowed.
- **Tools:** `list_skills` returns each skill's name, description, version, and files. `read_skill { name, file? }` returns one file with its SHA-256 digest. Both are read-only and answered by the edge without a runtime or a call grant.
- **Tests:** `edge/test/mcp_skills.test.ts` fails when any of the following holds:
  - the generated JSON is stale;
  - a skill names a tool that does not exist;
  - a catalog tool is not explained by any skill;
  - a link does not resolve.

A local `alera mcp serve` does not serve these skills.

The skills coding agents use in Alera terminals (`skills/`) are a separate concern, handled by the runtime tools `check_agent_skills` and `install_agent_skills` (`alera skill status|install`):
- Installs run `skills add https://github.com/leynier/alera/tree/<build commit> --skill ... --agent codex --global --yes`, so they match the runtime's release.
- Status compares each installed SKILL.md's `metadata.version` with the runtime's constant. `skill_version_matches_binary.rs` keeps the versions and a content digest in step.

## Events And Webhooks

Runtime domain events reach two kinds of subscribers through the cloud: generic webhooks that a signed-in runtime creates for its account, and OpenAI MCP Events subscriptions that an MCP client creates through the edge. The runtime forwards events only while the cloud reports active subscriptions for it, so turning MCP Control on does not by itself open a new data flow.

### Payload Policy

Events carry ids and states only, as mobile push does: never prompts, message or reply text, commands, terminal input or output, code, or repository contents. The cloud enforces it twice:

- Ingest refuses `data` that is not a flat object of at most 20 scalar fields (strings at most 512 characters), whose keys are not short identifiers (`[A-Za-z0-9_.]`, at most 64 characters), or whose keys contain `prompt`, `body`, `text`, `output`, `command`, `subject`, `content`, `scrollback`, or `terminalbytes` (case-insensitive): `400 sensitive_event_data`, `invalid_event_data`, or `event_data_too_large`.
- It then keeps only the keys the catalog lists for the event kind, plus `workspaceName` and `projectName`, and drops everything else before storage.

| `kind` | `data` keys | MCP Events filters besides `runtime` and `workspaceId` |
| --- | --- | --- |
| `inbox.reply` | `inbox`, `threadId`, `questionId`, `messageId`, `originClientId` | `threadId`, `questionId` |
| `inbox.question.status` | `questionId`, `threadId`, `status` | `threadId`, `questionId` |
| `agent.status` | `workspaceId`, `tabId`, `sessionId`, `state` | `tabId` |
| `terminal.exit` | `workspaceId`, `tabId`, `sessionId`, `exitCode` | `tabId` |
| `orchestration.task.state` | `taskId`, `runId`, `state` | `taskId`, `runId` |
| `orchestration.gate.created` | `gateId`, `taskId`, `runId` | `taskId`, `runId` |
| `orchestration.escalation` | `taskId`, `runId` | `taskId`, `runId` |
| `automation.run.state` | `automationId`, `runId`, `status` | `automationId`, `runId` |
| `workspace.start.state` | `operationId`, `status`, `phase`, `workspaceId` | `operationId` |
| `workspace.lifecycle` | `workspaceId`, `action` | none |
| `pullRequest.watch` | `workspaceId`, `number`, `action` | none |

The catalog lives in `cloud/src/events/catalog.rs`. `edge/src/mcp/event_catalog.json` is generated from it and a cloud test fails when they differ; regenerate it with `ALERA_UPDATE_EVENT_CATALOG=1 cargo test --lib event_catalog_matches_edge_copy` in `cloud/`.

### Runtime API

These use the runtime's own access token. Runtime tokens now carry the scope `events:send`; tokens issued before it keep working with `push:send`.

| Endpoint | Body | Result |
| --- | --- | --- |
| `POST /v1/runtime/domain-events` | `{ runtimeId, events: [{ eventId, seq, kind, workspaceId?, projectId?, data, occurredAt }] }`, 1 to 100 events, at most 512 KiB | `{ accepted, duplicate, activeSubscriptions, rejected? }`. `accepted` counts newly stored events; `duplicate` counts events already stored for `(runtimeId, eventId)` or repeated in the batch; `rejected` (omitted when empty) lists `[{ eventId, code }]` for events refused by the rules below while the rest of the batch is stored |
| `GET /v1/runtime/event-subscriptions` | none | `{ activeSubscriptions }` |
| `GET /v1/webhooks` | none | `{ webhooks: [{ id, url, kinds, runtimeIds, allRuntimes, status, createdAt, lastDeliveryAt?, lastError? }] }` for the account |
| `POST /v1/webhooks` | `{ url, kinds, runtimeIds?, allRuntimes? }` | `{ webhook, secret }`. `runtimeIds` defaults to the calling runtime; `secret` (`whsec_` + base64 of 32 random bytes) is returned only here |
| `DELETE /v1/webhooks/{id}` | none | `204`; `404 webhook_not_found` |
| `POST /v1/webhooks/{id}/test` | none | `{ deliveryId }` after queueing a signed `alera.test` event (`data: { runtimeId, seq: 0 }`); `409 webhook_inactive` for a stopped webhook |

Rules:

- `runtimeId` must be the calling runtime, still owned by the account (`403 runtime_event_not_owned`). `eventId` is a UUID and events are idempotent by `(runtimeId, eventId)`. `seq` is a non-negative integer, `kind` one of the catalog (`400 unknown_event_kind`), `workspaceId` and `projectId` at most 128 characters, and `occurredAt` RFC 3339 no more than five minutes ahead. An event that breaks one of these rules or the payload policy is listed in `rejected` with its code (`invalid_event_field`, `unknown_event_kind`, `invalid_event_time`, `sensitive_event_data`, `event_data_too_large`, `invalid_event_data`) and the others are still stored, so one bad event, including one from a runtime with a skewed clock, never blocks a runtime's journal. Only a malformed batch (`400 invalid_event_batch`) or an ownership failure refuses the whole request. A `workspaceId` that only appears in `data` also fills the envelope, so workspace filters match it.
- `activeSubscriptions` counts active webhooks that name the runtime (or all runtimes) and, while MCP Events is on, active MCP Events subscriptions whose grant is live and reaches the runtime, while MCP Control on the runtime is not `off`. The runtime should forward only while it is above zero and poll `GET /v1/runtime/event-subscriptions` otherwise. Non-GET requests through the edge share the runtime token's burst limit (10 per minute), so forward in batches.
- The runtime forwarder polls the count every minute, and right away after `webhook.create` succeeds. While the count is zero it marks as handled, without sending, only the events that occurred before the last refresh that reported zero; newer events wait for the next refresh. A subscription created between two refreshes therefore receives the events since the earlier refresh, which can include up to a minute of events from before it was created. A batch the cloud refuses as a whole with a client error other than `401`, `403`, `408`, or `429` (an older cloud refuses every batch with one bad event) is logged and skipped; other failures retry the same batch with backoff. Events the cloud lists in `rejected` are logged.
- Webhook kinds are one or more catalog kinds. A webhook names 1 to 20 runtimes of the account or sets `allRuntimes`; an account keeps at most 20 webhooks (`409 webhook_limit_reached`).
- Without `ALERA_WEBHOOK_SECRET_KEY` the cloud refuses webhook and MCP Events creation with `503 webhooks_not_configured` and delivers nothing; ingest and counts keep working.
- Webhooks are not challenged on creation, because generic receivers such as automation tools cannot echo a challenge; the cloud generates their secret, and the test endpoint confirms the receiver. Their URL is checked like an MCP Events callback before it is stored.

### Callback Rules

Webhook and MCP Events callbacks use the same egress:

- HTTPS on port 443, without credentials or a fragment, at most 2048 bytes. `ALERA_WEBHOOK_ALLOW_ANY_PORT=true` admits other HTTPS ports for development. Plain HTTP and private addresses exist only in a test-only policy that the environment cannot enable.
- The host is resolved and refused when any answer is private, loopback, link-local, multicast, unspecified, shared, documentation, or otherwise non-public (`non_public_destination`), and the connection is pinned to the checked address so a second DNS answer cannot redirect it. Proxy environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`) are ignored, because a proxy would resolve the host itself. Redirects are never followed.
- Each attempt has a ten-second wall-clock limit, response bodies are capped at 16 KiB, and request bodies at 256 KiB. The worker logs neither URLs nor bodies.

### Delivery

- Each event becomes one `POST` per matching subscription: same account, active, not past `refreshBefore`, kind listed, runtime listed or all runtimes, every filter equal to the event's `workspaceId`, `projectId`, or `data` value, and for MCP Events MCP Control on the event's runtime not `off` plus a grant that is not revoked and still reaches the runtime. Webhooks belong to the account owner and do not depend on MCP Control.
- Body: `{ eventId, name, timestamp, data, cursor }`. `name` is the kind, `timestamp` is `occurredAt`, and `data` is the stored data plus `runtimeId`, `seq`, and the envelope `workspaceId` and `projectId`.
- Headers: `content-type: application/json`, `webhook-id` (the `eventId`), `webhook-timestamp` (Unix seconds, new on every attempt), `webhook-signature` (Standard Webhooks `v1,` HMAC-SHA256 of `{id}.{timestamp}.{body}`; while a refreshed MCP Events secret rotates, the old key signs too for five minutes, space-separated), and `X-MCP-Subscription-Id` for MCP Events or `X-Alera-Webhook-Id` for webhooks.
- Outcomes: `2xx` delivers. `410` stops the subscription and its queued deliveries. `413`, `3xx`, and other `4xx` except `408`, `425`, and `429` mark the delivery dead. `5xx`, `408`, `425`, `429`, timeouts, and connection or DNS failures retry after 5 s, doubling to at most 15 minutes, up to 12 attempts inside the 24-hour retention; then the delivery is dead. The subscription keeps the last error code (`http_503`, `timeout`, ...) but never a response body.
- The worker claims due deliveries with `FOR UPDATE SKIP LOCKED` and a 45-second lease, so several Cloud Run instances share the work and an interrupted attempt is retried after the lease. It rechecks the subscription, the grant, and for MCP Events the runtime's MCP Control before each send; a delivery whose runtime has MCP Control `off` is stopped (`runtime_mcp_disabled`) while the subscription stays active.
- The worker runs as a background loop in each instance (`ALERA_EVENT_WORKER_ENABLED`, default on), woken by ingest, new webhooks, and new MCP Events subscriptions. After a pass with no work it waits twice as long as before, from 2 seconds up to 5 minutes, but never past the next queued delivery's `next_attempt_at`, so retries and expiring leases keep their schedule while an idle database sees about one query every 5 minutes; any work or wake-up resets the wait to 2 seconds. Cloud Run with `cpu_idle = true` throttles it between requests; production either keeps CPU allocated, or sets the edge variable `EVENT_DELIVERY_PUMP=true` so the edge's one-minute cron calls `POST /v1/internal/event-deliveries/pump`, which runs one drain of at most 20 seconds. The pump requires the edge origin token (`x-alera-origin-auth`, current or previous) itself, even with `ALERA_ALLOW_DIRECT_ORIGIN=true`, and answers `401 invalid_origin` without it or when no token is configured. The edge never forwards `/v1/internal/*` or `/v1/mcp/event-subscriptions*` from the internet.

### OpenAI MCP Events

MCP Events follows the [OpenAI contract](https://developers.openai.com/plugins/build/mcp-events) behind two switches that default to off: `MCP_EVENTS_ENABLED` on the edge (advertises the capability and serves the methods) and `ALERA_MCP_EVENTS_ENABLED` on the cloud (accepts subscriptions, counts them, and delivers). Turning the cloud switch off pauses MCP Events deliveries without touching webhooks: queued deliveries stay pending (not attempted, not stopped) and their subscriptions stay active, so they resume when the switch comes back on, while they are still inside the 24-hour retention. Events that arrive while the switch is off are not queued for MCP Events.

- `events/list` returns the catalog above, each entry with `name`, `description`, `delivery: ["webhook"]`, `inputSchema` (optional string filters, `runtime` included), and `payloadSchema`. It has one page; a `cursor` is refused.
- `events/subscribe` with `{ name, arguments, delivery: { mode: "webhook", url, secret }, cursor, ttlMs? }` needs `mcp:read`. The secret is `whsec_` plus base64 of 24 to 64 bytes. `runtime` resolves like a tool call among the runtimes the grant reaches (`runtime_not_found`, `runtime_ambiguous`), and a runtime with MCP Control `off` is refused with `409 runtime_mcp_disabled`; without it the subscription follows every runtime the grant reaches, and receives events only from those whose MCP Control is not `off`. The cloud checks the callback URL, then posts a signed `{ "type": "verification", "challenge" }` with `X-MCP-Subscription-Id` and requires a `2xx` JSON echo of the challenge, compared in constant time. A failure is JSON-RPC `-32015` (`CallbackEndpointError`) with `data.reason` (`challenge_failed`, `timeout`, `invalid_url`, `dns_failed`, `non_public_destination`, `connection_failed`, `response_too_large`). A refresh within five minutes with the same secret skips the challenge; a new secret is always challenged.
- The subscription id is `sub_` plus a SHA-256 of the account, grant, callback URL, event name, and canonical arguments, so a refresh updates the same row. The row stores `target_kind = 'mcp_events'`, `owner_grant_id`, the filters, and the encrypted secret. The result is `{ id, refreshBefore, cursor, truncated }`. `ttlMs` is honored between one minute and 24 hours; absent or `null` grants 24 hours. Deliveries stop after `refreshBefore` until the client refreshes.
- Cursors are opaque retention anchors: the receive time of the oldest event that may still be undelivered. Subscribing with a cursor queues every retained matching event since it; deliveries already recorded for the same subscription are not sent again, except those the worker stopped because the subscription passed `refreshBefore` (`subscription_expired`), which a refresh queues again with a fresh retry budget. Deliveries stopped for a revoked grant, MCP Control `off`, or `410 Gone` stay stopped. A cursor older than the 24-hour retention returns `truncated: true` and replays what is retained.
- `events/unsubscribe` with `{ name, arguments, delivery: { mode, url } }` deletes the subscription for that identity and always answers `{}`.
- Revoking the grant (from Alera, `POST /oauth/revoke`, or a detected code or token replay) stops delivery: fan-out skips the subscription, and the worker marks queued deliveries stopped and the subscription `revoked` before sending.
- The edge maps cloud refusals to JSON-RPC: invalid input, unknown runtimes, and conflicts to `-32602`, a revoked token to HTTP `401` with `WWW-Authenticate`, and unavailability to `-32603`.

### Storage

Migration `0025_domain_events.sql` adds `domain_events` (unique by `(runtime_id, event_id)`, deleted 24 hours after `received_at`), `event_subscriptions` (`target_kind` `webhook` or `mcp_events`, `kinds[]`, `runtime_ids[]`, `all_runtimes`, `status` `active`, `stopped`, `revoked`, or `expired`, `refresh_before`, `owner_grant_id`, `filter`, encrypted secrets), and `event_deliveries` (unique by subscription and event, with `status`, `attempts`, `next_attempt_at`, `lease_until`, `last_status`, `last_error`, and `delivered_at`). Inactive MCP Events subscriptions are deleted after seven days; webhooks stay until the user deletes them. Secrets are encrypted with AES-256-GCM bound to the subscription id; `ALERA_WEBHOOK_PREVIOUS_SECRET_KEY` keeps decrypting older rows during a key rotation.

### Production Settings

| Setting | Where | Default | Purpose |
| --- | --- | --- | --- |
| `ALERA_WEBHOOK_SECRET_KEY` | cloud (secret) | unset | Base64 of 32 random bytes; required for webhooks and MCP Events |
| `ALERA_WEBHOOK_PREVIOUS_SECRET_KEY` | cloud (secret) | unset | Only during a key rotation |
| `ALERA_MCP_EVENTS_ENABLED` | cloud | `false` | Accept and deliver MCP Events subscriptions |
| `ALERA_EVENT_WORKER_ENABLED` | cloud | `true` | Background delivery loop |
| `ALERA_WEBHOOK_ALLOW_ANY_PORT` | cloud | `false` | Development only |
| `MCP_EVENTS_ENABLED` | edge var | `false` | Advertise and serve MCP Events |
| `EVENT_DELIVERY_PUMP` | edge var | `false` | Let the one-minute cron drive deliveries when Cloud Run throttles idle CPU |

Rollout order: deploy the cloud (migration 0025) with the secret key, then the edge; turn on `ALERA_MCP_EVENTS_ENABLED` and `MCP_EVENTS_ENABLED` together only after the 8.0 requirements check, and keep polling with cursors (`wait_for_reply`, `list_events`) as the primary path until a real ChatGPT continuation is observed.

## Testing

- `cloud`: `cargo test --workspace`; with `TEST_DATABASE_URL` pointing at an isolated PostgreSQL, `-- --include-ignored` also runs the OAuth, device, gateway, webhook, and MCP Events contracts (the latter deliver to a loopback receiver through the test-only callback policy).
- `edge`: `bun run check` and `bun test` cover the MCP endpoint, `2026-07-28` negotiation, MCP Events with the switch off and on, scope checks, OAuth proxying, and the Durable Object call routing.
- `rust`: `cargo test -p alera-cli -- mcp_tools mcp_settings relay_mcp` covers the catalog, argument checks, the edge catalog copy, and call grant verification on the link.
- Local acceptance: run PostgreSQL, the cloud with GitHub endpoints pointed at a stub provider, the edge with `wrangler dev --local` and the `--var` overrides for `ORIGIN_BASE_URL`, `EDGE_ORIGIN_TOKEN`, `RELAY_ISSUER`, `RELAY_JWKS_URL`, and `MCP_RESOURCE`, and an isolated runtime with `ALERA_CLOUD_URL` at the edge. Sign the runtime in with `alera account login --device`, enable MCP Control, then drive registration, authorization, consent, token, refresh, and tool calls from any MCP client. Production still needs the web OAuth clients described above before the hosted flow can sign in.
