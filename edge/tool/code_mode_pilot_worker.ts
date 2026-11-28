/**
 * Worker used by `tool/code_mode_pilot.mjs`. It drives the real edge handler with a real
 * Worker Loader binding, while the origin, the signing keys, and the runtime are local
 * fixtures. Fixture shapes and sizes follow real `alera --json` output (pretty-printed);
 * every value is synthetic.
 */
import { handleRequest, type EdgeEnvironment } from '../src/index';

interface PilotEnv {
  MCP_CODE_LOADER: WorkerLoader;
}

const MCP_URL = 'https://api.alera.build/v1/mcp';
const PROJECTS = 12;
const WORKSPACES_PER_PROJECT = 14;
const ISO = '2026-11-20T10:00:00.000Z';

function base64Url(value: string | Uint8Array): string {
  const bytes = typeof value === 'string' ? new TextEncoder().encode(value) : value;
  return btoa(String.fromCharCode(...bytes)).replace(/=/g, '').replace(/\+/g, '-').replace(/\//g, '_');
}

function uuid(seed: number): string {
  const hex = (seed * 2654435761 >>> 0).toString(16).padStart(8, '0');
  return `${hex}-${hex.slice(0, 4)}-4${hex.slice(1, 4)}-8${hex.slice(5, 8)}-${hex}${hex.slice(0, 4)}`;
}

const projectId = (p: number) => uuid(1000 + p);
const workspaceId = (p: number, w: number) => uuid(5000 + p * 100 + w);
const projectName = (p: number) => ['billing-api', 'web-app', 'mobile', 'infra', 'docs-site', 'search', 'payments', 'auth', 'analytics', 'notifications', 'admin', 'cli'][p];

function project(p: number) {
  return {
    checkouts: [{ hostId: 'local', path: `/home/dev/Projects/${projectName(p)}`, primary: true }],
    createdAt: ISO,
    id: projectId(p),
    kind: 'git',
    name: projectName(p),
    primaryHostId: 'local',
    repoPath: `/home/dev/Projects/${projectName(p)}`,
    updatedAt: ISO,
  };
}

function workspace(p: number, w: number) {
  const branch = `feat/${projectName(p)}-task-${w}-improve-request-validation`;
  return {
    branch,
    childCount: 0,
    createdAt: ISO,
    hostId: 'local',
    id: workspaceId(p, w),
    instanceId: uuid(9000 + p * 100 + w),
    isArchived: false,
    isPinned: w < 2,
    kind: 'worktree',
    name: `Improve request validation ${w}`,
    parentWorkspaceId: null,
    path: `/home/dev/.alera/worktrees/${projectName(p)}/${branch.replace(/\//g, '-')}`,
    projectId: projectId(p),
    reusesExistingBranch: false,
    sectionId: null,
    sourceBranch: 'main',
    status: w % 3 === 0 ? 'asleep' : 'active',
    tagIds: [],
    tagNames: [],
    updatedAt: ISO,
  };
}

function summaries() {
  const rows = [];
  for (let p = 0; p < PROJECTS; p++) {
    for (let w = 0; w < 5; w++) {
      const failing = (p + w) % 4 === 0;
      rows.push({
        workspaceId: workspaceId(p, w),
        number: 400 + p * 10 + w,
        title: `Improve request validation ${w}`,
        state: 'open',
        isDraft: w === 4,
        checkStatus: failing ? 'failing' : 'passing',
        failingCheckNames: failing ? ['test (ubuntu-latest)', 'lint'] : [],
        url: `https://github.com/example/${projectName(p)}/pull/${400 + p * 10 + w}`,
      });
    }
  }
  const ids = rows.map((row) => row.workspaceId);
  return { summaries: rows, evaluatedWorkspaceIds: ids, eligibleWorkspaceIds: ids };
}

function startOperation(status: 'running' | 'succeeded') {
  return {
    operationId: uuid(77),
    status,
    prompt: 'Add rate limiting to the invoices endpoint',
    projectId: projectId(0),
    profile: 'claude',
    mode: 'worktree',
    createdAt: ISO,
    updatedAt: ISO,
    ...(status === 'succeeded'
      ? {
          workspace: { ...workspace(0, 99), name: 'Add invoice rate limiting', branch: 'feat/invoice-rate-limiting' },
          terminal: { sessionId: uuid(88), tabId: uuid(89), agent: 'claude' },
        }
      : {}),
  };
}

function runtimeAnswer(tool: string, args: Record<string, unknown>): unknown {
  switch (tool) {
    case 'list_projects':
      return { kind: 'projects', items: Array.from({ length: PROJECTS }, (_, p) => project(p)) };
    case 'list_workspaces': {
      const p = Array.from({ length: PROJECTS }, (_, i) => i).find((i) => projectId(i) === args.projectId) ?? 0;
      return {
        kind: 'workspaces',
        filters: { archived: args.archived ?? null, hostId: null, parentWorkspaceId: null, sectionId: null, tagId: null },
        items: Array.from({ length: WORKSPACES_PER_PROJECT }, (_, w) => workspace(p, w)),
      };
    }
    case 'list_pull_request_summaries':
      return summaries();
    case 'start_workspace_from_prompt':
      return startOperation('running');
    case 'wait_for_workspace_start':
      return startOperation('succeeded');
    default:
      return { ok: true };
  }
}

let keys: Promise<{ privateKey: CryptoKey; jwk: JsonWebKey }> | null = null;
function signingKeys() {
  keys ??= (async () => {
    const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, ['sign', 'verify'])) as CryptoKeyPair;
    return { privateKey: pair.privateKey, jwk: (await crypto.subtle.exportKey('jwk', pair.publicKey)) as JsonWebKey };
  })();
  return keys;
}

async function accessToken(scope: string): Promise<string> {
  const { privateKey } = await signingKeys();
  const now = Math.floor(Date.now() / 1000);
  const header = base64Url(JSON.stringify({ alg: 'EdDSA', typ: 'at+jwt', kid: 'key-1' }));
  const claims = base64Url(
    JSON.stringify({
      iss: 'https://api.alera.build', sub: 'account-1', aud: MCP_URL, exp: now + 900, iat: now,
      client_id: 'client-1', client_kind: 'mcp', scope,
    }),
  );
  const signature = await crypto.subtle.sign({ name: 'Ed25519' }, privateKey, new TextEncoder().encode(`${header}.${claims}`));
  return `${header}.${claims}.${base64Url(new Uint8Array(signature))}`;
}

function json(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), { status, headers: { 'content-type': 'application/json' } });
}

export default {
  async fetch(request: Request, pilot: PilotEnv): Promise<Response> {
    const { message, mode, scope } = (await request.json()) as { message: unknown; mode: string; scope?: string };
    const relayCalls: Array<{ tool: string; arguments: unknown }> = [];
    const env: EdgeEnvironment = {
      EDGE_BURST_LIMITER: { limit: async () => ({ success: true }) },
      EDGE_ORIGIN_TOKEN: 'edge-secret',
      ORIGIN_BASE_URL: 'https://origin.invalid',
      MCP_ENABLED: 'true',
      MCP_RESOURCE: MCP_URL,
      MCP_CODE_MODE_ENABLED: 'true',
      MCP_CODE_LOADER: pilot.MCP_CODE_LOADER,
      RELAY_ISSUER: 'https://api.alera.build',
      RELAY_JWKS_URL: 'https://api.alera.build/.well-known/jwks.json',
      RELAY_OBJECTS: {
        idFromName: (name: string) => ({ name }) as unknown as DurableObjectId,
        get: () =>
          ({
            async fetch(_url: string, init: RequestInit) {
              const call = JSON.parse(String(init.body)) as { tool: string; arguments: Record<string, unknown> };
              relayCalls.push({ tool: call.tool, arguments: call.arguments });
              const value = runtimeAnswer(call.tool, call.arguments);
              return json({
                ok: true,
                result: { content: [{ type: 'text', text: JSON.stringify(value, null, 2) }], structuredContent: value, isError: false },
              });
            },
          }) as unknown as DurableObjectStub,
      },
    };
    const origin = async (originRequest: Request) => {
      const path = new URL(originRequest.url).pathname;
      if (path === '/v1/mcp/runtimes') {
        return json({ runtimes: [{ id: 'runtime-1', name: 'laptop', online: true, mcpAccess: 'full', lastSeenAt: ISO }] });
      }
      if (path === '/v1/mcp/calls') {
        const body = (await originRequest.json()) as { tool: string };
        return json({ callId: crypto.randomUUID(), runtimeId: 'runtime-1', runtimeName: 'laptop', grant: `grant-${body.tool}` });
      }
      return new Response(null, { status: 204 });
    };
    const jwks = async () => json({ keys: [{ ...(await signingKeys()).jwk, kid: 'key-1', alg: 'EdDSA' }] });
    const url = mode === 'code' ? `${MCP_URL}?mode=code` : MCP_URL;
    const response = await handleRequest(
      new Request(url, {
        method: 'POST',
        headers: { authorization: `Bearer ${await accessToken(scope ?? 'mcp:read mcp:execute')}`, 'content-type': 'application/json' },
        body: JSON.stringify(message),
      }),
      env,
      origin,
      jwks,
    );
    return json({ status: response.status, body: await response.json(), relayCalls });
  },
};
