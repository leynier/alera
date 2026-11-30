# Alera API Edge

This Cloudflare Worker is the only supported public route to the Alera Cloud Run service. It admits `/v1/*`, `/.well-known/jwks.json`, the OAuth metadata routes under `/.well-known/`, `/oauth/*`, `/device`, and `/health`; applies a short mutation burst limit; removes cookies; overwrites the origin-authentication header; and proxies the request without interpreting Alera protocol payloads. The `/v1/relay/{runtimeId}` route is the exception in transport only: it verifies a short-lived cloud grant and forwards opaque WebSocket frames to one per-runtime Durable Object.

The relay control-plane endpoints, `POST /v1/relay/identity` and `POST /v1/relay/grants`, remain ordinary HTTP requests proxied to Cloud Run. Only the runtime-id route enters the Durable Object WebSocket path.

## Remote MCP

`POST /v1/mcp` is answered by the Worker itself (see [Remote MCP](../docs/remote-mcp.md)). It verifies the OAuth access token against the cloud JWKS, serves `src/mcp/tool_catalog.json` plus `list_runtimes`, asks Cloud Run for a call grant at `/v1/mcp/calls`, and calls the runtime's Durable Object at `/mcp/call`, which forwards a `~mcp` frame over the existing runtime socket and waits for the runtime's `mcp.result`. Pending calls live only in Object memory. `/v1/mcp/calls*` is not reachable through the public route. The endpoint is exposed only when `MCP_ENABLED=true`, uses `MCP_RESOURCE` as the token audience, and is limited per token by the `MCP_LIMITER` binding instead of the mutation burst limit. OAuth metadata, token, registration, revocation, and `/v1/mcp` answer CORS preflight at the edge. `/v1/mcp` also serves MCP `2026-07-28` (`server/discover`) next to the handshake versions, and OpenAI MCP Events (`events/list` from `src/mcp/event_catalog.json`, `events/subscribe`, `events/unsubscribe`) only when `MCP_EVENTS_ENABLED=true`; subscriptions are forwarded to `/v1/mcp/event-subscriptions*`, which, like `/v1/internal/*`, is not reachable through the public route. A one-minute cron calls the origin's delivery pump only when `EVENT_DELIVERY_PUMP=true`.

`tool_catalog.json` is generated from the Rust catalog; do not edit it by hand.

Public Agent Chat query/control tools expose independent transcript/native conversation rewind, file rewind, checkpoint configuration, operation reads and explicit reconciliation. An uncertain native result is observed through its durable operation before recovery; the runtime MCP executor marks native rewind, file rewind, and reconciliation failures non-retryable so clients do not repeat provider I/O. Human chat-task controls include receipt-backed acknowledgements when a retry ID is supplied. Injected agent tools remain a separate lineage-bound catalog, with no provider Settings administration. The maintained MCP skills describe exact operation bodies and permissions.

The Code Mode pilot (`src/mcp/code_mode.ts`) serves `search` and `execute` instead of the catalog when `MCP_CODE_MODE_ENABLED=true`, an `MCP_CODE_LOADER` Worker Loader binding exists, and the client sends `Alera-MCP-Mode: code` or `?mode=code`. Production has both the variable and the binding, so it serves Code Mode to clients that ask for it; `MCP_CODE_MODE_ENABLED=false` turns it off. `bun run pilot:code-mode` checks it in workerd and measures both modes; see [Code Mode Pilot](../docs/remote-mcp.md#code-mode-pilot).

Production deployment is owned by `.github/workflows/cloud-deploy.yml`. Wrangler receives a dedicated `cloud-production` Environment token limited to `Workers Scripts: Edit` on the Leynier account and `Workers Routes: Edit` on `alera.build`. Local `wrangler deploy` is a break-glass operation.

## Local Validation

```sh
bun install
bun run check
bun test
```

Relay checks use the WebSocket Hibernation API. Each Object accepts one runtime connection and at most eight mobile connections, forwards only between opposite roles, enforces a 1 MiB frame bound, and keeps only verified claims in WebSocket attachments. It does not use Durable Object storage, alarms, recurring timers, outbound WebSockets, or payload logging; the only timer bounds an in-flight MCP call. Negotiated authorization renewal uses bounded HTTP JWKS validation and serialized WebSocket attachments. The runtime and mobile endpoints provide the E2E encryption layer; the Worker and Object never decrypt protocol content. Only the exact value `RELAY_ENABLED=true` exposes the relay route; every other value preserves the ordinary backend proxy behavior.

## Renewal Rollout And Rollback

Deploy the compatible edge first, then the runtime, then mobile. Both the `alera-relay-control-v1` subprotocol and `relayAuthorizationRenewalV1` runtime capability are required for seamless mobile renewal. Older peers retain reconnect-on-expiry behavior. Do not change strict protocol versions or the 120-second grant lifetime.

Set Worker variable `RELAY_RENEWAL_ENABLED=false` to stop negotiating and accepting renewal without disabling Remote Access. Runtime environment `ALERA_RELAY_RENEWAL_ENABLED=false` disables its offer; mobile builds support `--dart-define=ALERA_RELAY_RENEWAL_ENABLED=false`. Existing negotiated sockets can reconnect once when the edge switch changes. The separate `RELAY_ENABLED` switch controls the entire relay route and is not the renewal rollback switch.

From this directory, `bun run test:integration` runs Dart + Rust + workerd for 20 seconds, `bun run test:adversarial` exercises stalled peers, and `bun run test:soak` runs eight clients for one hour. These commands use local fixture keys and an ephemeral HTTP authority, never real accounts. Cargo and Flutter must be installed; `FLUTTER_BIN` can select Flutter. See [relay design and validation](../docs/remote-access-relay.md).

## Production Secrets

Wrangler manages both runtime values so neither appears in source or OpenTofu state:

```sh
bunx wrangler secret put ORIGIN_BASE_URL
bunx wrangler secret put EDGE_ORIGIN_TOKEN
```

The relay issuer and JWKS URL are non-secret Worker variables in `wrangler.jsonc`. They must match `ALERA_ISSUER` and the public cloud JWKS route. During grant verification, the Worker resolves that JWKS path through the authenticated Cloud Run origin instead of fetching its own public route recursively. The relay WebSocket path is derived from `ALERA_RELAY_BASE_URL`; keep its host on the Worker route and require clients to connect with `wss://` using the repository's Rustls TLS provider.

`ORIGIN_BASE_URL` is the generated Cloud Run `run.app` URL. `EDGE_ORIGIN_TOKEN` must match the latest version of the `alera-edge-origin-token` Google Secret Manager secret. Deploy only after both values are set:

```sh
bun run deploy
```

The backend rejects every route except `/health` unless the edge token matches. `ALERA_ALLOW_DIRECT_ORIGIN=true` is reserved for explicit local development and must never be enabled in production.
