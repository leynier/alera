// Code Mode pilot check: runs the edge MCP handler in workerd with a real Worker Loader
// sandbox, verifies the sandbox boundary, and measures what each mode puts in a model's
// context for the tool definitions and two representative tasks.
//
//   node tool/code_mode_pilot.mjs [--dump <file>]
//
// Sizes are characters of the JSON a client hands the model; tokens are estimated at four
// characters per token unless a tokenizer is applied to the --dump output.
import { Miniflare } from 'miniflare';
import { build } from 'esbuild';
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const edge = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const dumpIndex = process.argv.indexOf('--dump');
const dumpPath = dumpIndex > 0 ? process.argv[dumpIndex + 1] : null;
const bundled = await build({
  entryPoints: [path.join(edge, 'tool/code_mode_pilot_worker.ts')],
  bundle: true,
  format: 'esm',
  platform: 'neutral',
  conditions: ['workerd', 'worker', 'browser'],
  mainFields: ['module', 'main'],
  external: ['cloudflare:workers'],
  write: false,
  logLevel: 'error',
});

const mf = new Miniflare({
  modules: true,
  script: bundled.outputFiles[0].text,
  compatibilityDate: '2026-07-27',
  workerLoaders: { MCP_CODE_LOADER: {} },
});

let failures = 0;
function check(label, ok, detail = '') {
  console.log(`${ok ? 'PASS' : 'FAIL'} ${label}${detail ? `: ${detail}` : ''}`);
  if (!ok) failures++;
}

let nextId = 1;
async function rpc(mode, method, params, scope) {
  const response = await mf.dispatchFetch('http://pilot/', {
    method: 'POST',
    body: JSON.stringify({ mode, scope, message: { jsonrpc: '2.0', id: nextId++, method, params } }),
  });
  return response.json();
}

const resultText = (result) => result.content.map((item) => item.text ?? '').join('\n');

async function call(mode, name, args, scope) {
  const answer = await rpc(mode, 'tools/call', { name, arguments: args }, scope);
  if (!answer.body.result) throw new Error(`${name} failed: ${JSON.stringify(answer.body)}`);
  return { answer, text: resultText(answer.body.result) };
}

async function executeCode(code, scope) {
  return call('code', 'execute', { code }, scope);
}

try {
  // --- Sandbox boundary, in workerd ---
  const network = await executeCode(
    "async () => { try { await fetch('https://example.com/'); return 'network allowed'; } catch (error) { return 'blocked: ' + error.message; } }",
  );
  check('sandbox has no outbound network', network.text.startsWith('blocked:'), network.text);

  const secrets = await executeCode(
    "async () => JSON.stringify({ env: typeof env, origin: typeof ORIGIN_BASE_URL, token: typeof EDGE_ORIGIN_TOKEN, processEnv: typeof process === 'undefined' ? [] : Object.keys(process.env ?? {}) })",
  );
  check('sandbox sees no bindings or secrets', !secrets.text.includes('edge-secret') && secrets.text.includes('"env":"undefined"'), secrets.text);

  const readOnly = await executeCode(
    'async () => { try { await alera.start_workspace_from_prompt({ prompt: "x" }); return "ran"; } catch (error) { return error.message; } }',
    'mcp:read',
  );
  check(
    'per-tool scopes hold inside execute',
    readOnly.text.startsWith('insufficient_scope:') && readOnly.answer.relayCalls.length === 0,
    readOnly.text.slice(0, 80),
  );

  const unknown = await executeCode('async () => alera.no_such_tool({})');
  check('only catalog functions are reachable', unknown.answer.body.result.isError === true, unknown.text);

  // --- Measurement ---
  const segments = {};
  const record = (key, kind, text) => (segments[key] ??= []).push({ kind, text });

  const standardTools = (await rpc('standard', 'tools/list', {})).body.result.tools;
  const codeTools = (await rpc('code', 'tools/list', {})).body.result.tools;
  check('code mode lists two tools', codeTools.length === 2, codeTools.map((tool) => tool.name).join(', '));
  record('definitions.standard', 'definitions', JSON.stringify(standardTools));
  record('definitions.code', 'definitions', JSON.stringify(codeTools));
  // A client with deferred tool loading shows only the names until it loads a schema.
  const deferredNames = standardTools.map((tool) => `mcp__alera__${tool.name}`).join('\n');
  record('definitions.deferred', 'definitions', deferredNames);

  async function standardTask(key, steps) {
    const used = new Set();
    for (const step of steps) {
      const args = typeof step.args === 'function' ? step.args() : step.args;
      const { answer, text } = await call('standard', step.name, args);
      step.after?.(answer.body.result.structuredContent);
      used.add(step.name);
      record(`${key}.standard`, 'call', JSON.stringify({ name: step.name, input: args }));
      record(`${key}.standard`, 'result', text);
    }
    // Deferred loading: names (counted once above), the schemas of the tools used, the same calls.
    const schemas = standardTools.filter((tool) => used.has(tool.name));
    record(`${key}.deferred`, 'definitions', JSON.stringify(schemas));
    for (const segment of segments[`${key}.standard`]) record(`${key}.deferred`, segment.kind, segment.text);
  }

  async function codeTask(key, searches, codes, expectFunctions) {
    let found = '';
    for (const query of searches) {
      const { text } = await call('code', 'search', { query });
      found += text;
      record(`${key}.code`, 'call', JSON.stringify({ name: 'search', input: { query } }));
      record(`${key}.code`, 'result', text);
    }
    const missing = expectFunctions.filter((name) => !found.includes(`\t${name}: (input`));
    check(`${key}: search finds the functions it needs`, missing.length === 0, missing.join(', ') || expectFunctions.join(', '));
    const outputs = [];
    for (const code of codes) {
      const { answer, text } = await executeCode(code);
      if (answer.body.result.isError) throw new Error(`${key} execute failed: ${text}`);
      outputs.push(text);
      record(`${key}.code`, 'call', JSON.stringify({ name: 'execute', input: { code } }));
      record(`${key}.code`, 'result', text);
    }
    return outputs;
  }

  // Task A: which active workspaces of billing-api have a pull request with failing checks.
  let billing;
  let billingWorkspaces;
  await standardTask('taskA', [
    { name: 'list_runtimes', args: {} },
    { name: 'list_projects', args: { runtime: 'laptop' }, after: (value) => (billing = value.items.find((p) => p.name === 'billing-api')) },
    { name: 'list_workspaces', args: () => ({ runtime: 'laptop', projectId: billing.id, archived: 'visible' }), after: (value) => (billingWorkspaces = value.items) },
    { name: 'list_pull_request_summaries', args: { runtime: 'laptop' } },
  ]);
  const [taskA] = await codeTask(
    'taskA',
    ['list projects workspaces', 'pull request summaries checks'],
    [
      `async () => {
  await alera.list_runtimes();
  const { items: projects } = await alera.list_projects({});
  const project = projects.find((p) => p.name === 'billing-api');
  const { items } = await alera.list_workspaces({ projectId: project.id, archived: 'visible' });
  const names = new Map(items.map((w) => [w.id, w.name]));
  const { summaries } = await alera.list_pull_request_summaries({});
  return summaries
    .filter((s) => names.has(s.workspaceId) && s.checkStatus === 'failing')
    .map((s) => ({ workspace: names.get(s.workspaceId), pr: s.number, failing: s.failingCheckNames }));
}`,
    ],
    ['list_projects', 'list_workspaces', 'list_pull_request_summaries'],
  );
  check('taskA: code mode answer matches the fixture', JSON.parse(taskA).length === 2 && billingWorkspaces.length === 14, taskA);

  // Task B: start a workspace from a prompt, then wait for it (two executions: each wait is long).
  let operation;
  await standardTask('taskB', [
    { name: 'list_runtimes', args: {} },
    { name: 'list_projects', args: { runtime: 'laptop' }, after: (value) => (billing = value.items.find((p) => p.name === 'billing-api')) },
    {
      name: 'start_workspace_from_prompt',
      args: () => ({ runtime: 'laptop', projectId: billing.id, prompt: 'Add rate limiting to the invoices endpoint' }),
      after: (value) => (operation = value),
    },
    { name: 'wait_for_workspace_start', args: () => ({ runtime: 'laptop', operationId: operation.operationId, timeoutSeconds: 50 }) },
  ]);
  const [, taskB] = await codeTask(
    'taskB',
    ['list projects', 'start workspace from prompt wait'],
    [
      `async () => {
  await alera.list_runtimes();
  const { items } = await alera.list_projects({});
  const projectId = items.find((p) => p.name === 'billing-api').id;
  const op = await alera.start_workspace_from_prompt({ projectId, prompt: 'Add rate limiting to the invoices endpoint' });
  return { operationId: op.operationId, status: op.status };
}`,
      `async () => {
  const op = await alera.wait_for_workspace_start({ operationId: '${operation.operationId}', timeoutSeconds: 50 });
  return { status: op.status, workspaceId: op.workspace?.id, branch: op.workspace?.branch };
}`,
    ],
    ['list_projects', 'start_workspace_from_prompt', 'wait_for_workspace_start'],
  );
  check('taskB: code mode answer matches the fixture', JSON.parse(taskB).status === 'succeeded', taskB);

  // --- Report ---
  const chars = (key) => (segments[key] ?? []).reduce((sum, segment) => sum + segment.text.length, 0);
  const tokens = (count) => Math.ceil(count / 4);
  const rows = [
    ['Tool definitions', chars('definitions.standard'), chars('definitions.deferred'), chars('definitions.code')],
    ['Task A transcript', chars('taskA.standard'), chars('taskA.deferred'), chars('taskA.code')],
    ['Task B transcript', chars('taskB.standard'), chars('taskB.deferred'), chars('taskB.code')],
  ];
  console.log('\nApproximate tokens (characters / 4):');
  console.log('| Measure | Standard (eager) | Standard (deferred) | Code Mode |');
  console.log('| --- | ---: | ---: | ---: |');
  for (const [label, ...values] of rows) console.log(`| ${label} | ${values.map((v) => tokens(v).toLocaleString('en-US')).join(' | ')} |`);
  console.log(`\nTool calls: task A standard ${segments['taskA.standard'].length / 2}, code ${segments['taskA.code'].length / 2}; task B standard ${segments['taskB.standard'].length / 2}, code ${segments['taskB.code'].length / 2}.`);
  if (dumpPath) {
    writeFileSync(dumpPath, JSON.stringify(segments, null, 2));
    console.log(`Segments written to ${dumpPath}`);
  }
} finally {
  await mf.dispose();
}

if (failures > 0) {
  console.error(`${failures} check(s) failed`);
  process.exit(1);
}
