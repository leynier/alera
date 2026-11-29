import { describe, expect, test } from 'bun:test';
import type { EdgeEnvironment } from '../src/index';
import { MAX_CALLS_PER_EXECUTION, MAX_CONCURRENT_CALLS } from '../src/mcp/code_mode';
import { listedTools, RUNTIME_TOOLS } from '../src/mcp/tools';
import { accessToken, defaultOrigin, json, mcpHarness } from './mcp_fixture';

/**
 * Runs the sandbox module the executor generates in this process. It checks the host
 * wiring, not isolation; `tool/code_mode_pilot.mjs` runs the same module in workerd.
 */
function fakeLoader() {
  const loads: Array<Record<string, unknown>> = [];
  const loader = {
    load(code: { modules: Record<string, string> } & Record<string, unknown>) {
      loads.push(code);
      const source = code.modules['executor.js']
        .replace('import { WorkerEntrypoint } from "cloudflare:workers";', '')
        .replace('export default class CodeExecutor extends WorkerEntrypoint {', 'return class CodeExecutor {');
      const Executor = new Function('console', source)({ ...console }) as new () => {
        evaluate(dispatchers: unknown, connectors: unknown): Promise<unknown>;
      };
      return {
        getEntrypoint: () => ({ evaluate: (d: unknown, c: unknown) => new Executor().evaluate(d, c) }),
      };
    },
    get() {
      throw new Error('unused');
    },
  };
  return { loader: loader as unknown as WorkerLoader, loads };
}

const CODE_HEADERS = { 'alera-mcp-mode': 'code' };

async function codeHarness(
  options: Parameters<typeof mcpHarness>[0] = {},
  env: Partial<EdgeEnvironment> = {},
) {
  const { loader, loads } = fakeLoader();
  const harness = await mcpHarness({
    ...options,
    env: { MCP_CODE_MODE_ENABLED: 'true', MCP_CODE_LOADER: loader, ...options.env, ...env },
  });
  const rpc = async (method: string, params?: unknown, token?: string) => {
    const response = await harness.send(
      { jsonrpc: '2.0', id: 7, method, ...(params === undefined ? {} : { params }) },
      { headers: CODE_HEADERS, token },
    );
    return { status: response.status, body: (await response.json()) as Record<string, any> };
  };
  const execute = async (code: string, token?: string) =>
    (await rpc('tools/call', { name: 'execute', arguments: { code } }, token)).body;
  return { harness, loads, rpc, execute };
}

const executeTool = Array.from(RUNTIME_TOOLS.values()).find((tool) => tool.access === 'execute')!;

describe('Code Mode selection', () => {
  test('the standard tool list stays the default', async () => {
    const standard = listedTools().length;
    const off = await mcpHarness();
    const response = await off.send(
      { jsonrpc: '2.0', id: 1, method: 'tools/list' },
      { headers: CODE_HEADERS },
    );
    expect(((await response.json()) as any).result.tools).toHaveLength(standard);

    const { loader } = fakeLoader();
    const noLoader = await mcpHarness({ env: { MCP_CODE_MODE_ENABLED: 'true' } });
    expect((await noLoader.send({ jsonrpc: '2.0', id: 1, method: 'tools/list' }, { headers: CODE_HEADERS })).status).toBe(200);
    expect((await noLoader.rpc('tools/list')).result.tools).toHaveLength(standard);

    const notAsked = await mcpHarness({ env: { MCP_CODE_MODE_ENABLED: 'true', MCP_CODE_LOADER: loader } });
    expect((await notAsked.rpc('tools/list')).result.tools).toHaveLength(standard);
  });

  test('the header selects search and execute', async () => {
    const { harness, rpc } = await codeHarness();
    const listed = await rpc('tools/list');
    expect(listed.body.result.tools.map((tool: { name: string }) => tool.name)).toEqual(['search', 'execute']);

    const plain = await harness.send({ jsonrpc: '2.0', id: 1, method: 'tools/list' });
    expect(((await plain.json()) as any).result.tools).toHaveLength(listedTools().length);

    const initialize = await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {} });
    expect(initialize.body.result.instructions).toContain('Code Mode');
    const discover = await rpc('server/discover', {
      _meta: { 'io.modelcontextprotocol/protocolVersion': '2026-07-28' },
    });
    expect(discover.body.result.instructions).toContain('Code Mode');
  });

  test('the mode query works for clients that cannot set headers', async () => {
    const { harness } = await codeHarness();
    const listed = async (init: { headers?: Record<string, string>; url?: string }) => {
      const response = await harness.send({ jsonrpc: '2.0', id: 1, method: 'tools/list' }, init);
      return ((await response.json()) as any).result.tools.length;
    };
    expect(await listed({ url: 'https://api.alera.build/v1/mcp?mode=code' })).toBe(2);
    expect(await listed({ headers: { 'alera-mcp-mode': ' CODE ' } })).toBe(2);
    expect(await listed({ url: 'https://api.alera.build/v1/mcp?mode=standard' })).toBe(listedTools().length);
  });

  test('standard tool names are not callable directly in Code Mode', async () => {
    const { rpc } = await codeHarness();
    const outcome = await rpc('tools/call', { name: 'list_runtimes', arguments: {} });
    expect(outcome.body.error.code).toBe(-32602);
    expect(outcome.body.error.message).toContain('alera.list_runtimes(input)');
  });
});

describe('Code Mode search', () => {
  test('returns typed declarations with the access class', async () => {
    const { rpc } = await codeHarness();
    const outcome = await rpc('tools/call', { name: 'search', arguments: { query: 'list workspaces' } });
    const text = outcome.body.result.content[0].text as string;
    expect(text).toContain('declare const alera:');
    expect(text).toContain('list_workspaces: (input: ListWorkspacesInput)');
    expect(text).toContain('[read]');
    expect(text).toContain('runtime?: string;');
    expect(text).not.toContain('@param');
  });

  test('an exact name returns only that function', async () => {
    const { rpc } = await codeHarness();
    const outcome = await rpc('tools/call', { name: 'search', arguments: { query: 'list_runtimes' } });
    const text = outcome.body.result.content[0].text as string;
    expect(text).toStartWith('// 1 of 1 matching functions.');
    expect(text).toContain('list_runtimes:');
    expect(text).not.toContain('Before using Alera tools');
  });

  test('rejects bad input and reports no match', async () => {
    const { rpc } = await codeHarness();
    const missing = await rpc('tools/call', { name: 'search', arguments: {} });
    expect(missing.body.result.isError).toBe(true);
    const limit = await rpc('tools/call', { name: 'search', arguments: { query: 'x', limit: 99 } });
    expect(limit.body.result.content[0].text).toContain('limit must be');
    const none = await rpc('tools/call', { name: 'search', arguments: { query: 'zzqqxx' } });
    expect(none.body.result.content[0].text).toStartWith('not_found:');
  });
});

describe('Code Mode execute', () => {
  test('runs tools through the gateway and returns only the code result', async () => {
    const { harness, loads, execute } = await codeHarness();
    const body = await execute(`async () => {
      const { runtimes } = await alera.list_runtimes();
      const status = await alera.runtime_status({ runtime: runtimes[0].name });
      console.log('checked', runtimes.length);
      return { runtime: runtimes[0].name, done: status.done };
    }`);
    expect(body.result.isError).toBeUndefined();
    expect(JSON.parse(body.result.content[0].text)).toEqual({ runtime: 'laptop', done: true });
    expect(body.result.content[1].text).toBe('console:\nchecked 1');
    expect(harness.relayCalls).toHaveLength(1);
    expect(harness.relayCalls[0].body).toMatchObject({ tool: 'runtime_status', arguments: {} });
    expect(harness.originBodies).toContainEqual({ runtime: 'laptop', tool: 'runtime_status', access: 'read' });
    // The sandbox gets no network and no bindings.
    expect(loads).toHaveLength(1);
    expect(loads[0].globalOutbound).toBeNull();
    expect(loads[0].env).toBeUndefined();
  });

  test('keeps per-tool scopes: a read token cannot run execute tools', async () => {
    const { harness, execute } = await codeHarness();
    const readOnly = await accessToken(harness.privateKey, { scope: 'mcp:read' });
    const body = await execute(
      `async () => { try { await alera.${executeTool.name}({}); return 'ran'; } catch (error) { return error.message; } }`,
      readOnly,
    );
    // A string result comes back as plain text.
    expect(body.result.content[0].text).toStartWith('insufficient_scope:');
    expect(harness.originRequests.some((request) => new URL(request.url).pathname === '/v1/mcp/calls')).toBe(false);
    expect(harness.relayCalls).toBeEmpty();
  });

  test('a tool error throws inside the sandbox and an uncaught one fails the execution', async () => {
    const { execute } = await codeHarness({
      relay: () => ({ ok: true, result: { content: [{ type: 'text', text: 'not_found: no workspace' }], isError: true } }),
    });
    const body = await execute('async () => alera.show_workspace({ workspaceId: "w-1" })');
    expect(body.result.isError).toBe(true);
    expect(body.result.content[0].text).toBe('error: not_found: no workspace');
  });

  test('unknown functions are not reachable', async () => {
    const { harness, execute } = await codeHarness();
    const body = await execute('async () => alera.not_a_tool({})');
    expect(body.result.isError).toBe(true);
    expect(body.result.content[0].text).toContain('not_a_tool');
    expect(harness.originRequests).toBeEmpty();
  });

  test('bounds the calls of one execution', async () => {
    const { harness, execute } = await codeHarness();
    const body = await execute(`async () => {
      for (let i = 0; i < ${MAX_CALLS_PER_EXECUTION + 5}; i++) await alera.runtime_status({});
    }`);
    expect(body.result.isError).toBe(true);
    expect(body.result.content[0].text).toContain('call_limit:');
    expect(harness.relayCalls).toHaveLength(MAX_CALLS_PER_EXECUTION);
  });

  test('runs at most four calls at once', async () => {
    let active = 0;
    let peak = 0;
    const { harness, execute } = await codeHarness({
      relay: async () => {
        active++;
        peak = Math.max(peak, active);
        await new Promise((resolve) => setTimeout(resolve, 5));
        active--;
        return { ok: true, result: { content: [{ type: 'text', text: '{}' }] } };
      },
    });
    const body = await execute(
      'async () => (await Promise.all(Array.from({ length: 10 }, () => alera.runtime_status({})))).length',
    );
    expect(body.result.content[0].text).toBe('10');
    expect(harness.relayCalls).toHaveLength(10);
    expect(peak).toBe(MAX_CONCURRENT_CALLS);
  });

  test('charges the MCP limiter for every nested call', async () => {
    const { harness, execute } = await codeHarness();
    await execute('async () => { await alera.runtime_status({}); await alera.list_projects({}); }');
    expect(harness.limiterKeys).toHaveLength(3);
    expect(new Set(harness.limiterKeys).size).toBe(1);

    let allowed = 1;
    const limited = await codeHarness({}, {
      MCP_LIMITER: { limit: async () => ({ success: allowed-- > 0 }) },
    });
    const body = await limited.execute('async () => alera.runtime_status({})');
    expect(body.result.content[0].text).toBe('error: rate_limited: Too many requests. Try again shortly.');
    expect(limited.harness.relayCalls).toBeEmpty();
  });

  test('a token revoked mid-execution answers 401', async () => {
    const { rpc } = await codeHarness({
      origin: (request, body) =>
        new URL(request.url).pathname === '/v1/mcp/calls'
          ? json({ error: { code: 'session_revoked', message: 'revoked' } }, 401)
          : defaultOrigin(request, body),
    });
    const outcome = await rpc('tools/call', {
      name: 'execute',
      arguments: { code: 'async () => { try { await alera.runtime_status({}); } catch {} return 1; }' },
    });
    expect(outcome.status).toBe(401);
  });

  test('rejects missing code', async () => {
    const { execute } = await codeHarness();
    const body = await execute('');
    expect(body.result.content[0].text).toBe('invalid_argument: code is required.');
  });
});
