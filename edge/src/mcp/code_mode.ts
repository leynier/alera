import type { EdgeEnvironment } from '../index';
import type { McpAccess } from './access_token';
import { isJsonObject, toolError, type ToolResult } from './protocol';
import { SKILL_TOOL_DEFINITIONS, SKILLS_REMINDER } from './skills';
import { callTool, type GatewayContext, type ToolCallOutcome } from './tool_call';
import { LIST_RUNTIMES_DEFINITION, RUNTIME_TOOLS, withRuntimeArgument, type CatalogTool } from './tools';

/**
 * Code Mode pilot. Instead of listing every Alera tool, the endpoint lists `search`, which
 * returns TypeScript declarations for matching tools, and `execute`, which runs a JavaScript
 * async function in a Worker Loader sandbox where each tool is `alera.<name>(input)`. Every
 * sandbox call goes through `callTool`, so scopes, call grants, the audit row, and the
 * runtime's own MCP Control level apply exactly as for a direct `tools/call`.
 */

export const CODE_MODE_HEADER = 'alera-mcp-mode';
export const CODE_MODE_QUERY = 'mode';
export const SEARCH_TOOL = 'search';
export const EXECUTE_TOOL = 'execute';
/** Sandbox namespace that holds the Alera tools. */
const NAMESPACE = 'alera';
/** Hosted MCP clients abandon a call after about a minute; waiting tools take at most 50 seconds. */
export const EXECUTE_TIMEOUT_MS = 55_000;
/** Each nested call mints a call grant and an audit row, so one execution is bounded. */
export const MAX_CALLS_PER_EXECUTION = 25;
/** The runtime runs at most four calls at once, so the sandbox cannot queue more. */
export const MAX_CONCURRENT_CALLS = 4;
export const MAX_CODE_CHARS = 64 * 1024;
const DEFAULT_SEARCH_LIMIT = 5;
const MAX_SEARCH_LIMIT = 25;
/** Further matches listed by name only, so a model can refine without another broad search. */
const MORE_NAMES = 12;
/** Token budget for the value `execute` returns to the model. */
const RESULT_MAX_TOKENS = 6000;

/** True when the Worker allows Code Mode and the client asked for it on this request. */
export function codeModeRequested(request: Request, env: EdgeEnvironment): boolean {
  if (env.MCP_CODE_MODE_ENABLED !== 'true' || !env.MCP_CODE_LOADER) return false;
  const query = new URL(request.url).searchParams.get(CODE_MODE_QUERY);
  const header = request.headers.get(CODE_MODE_HEADER);
  return query === 'code' || header?.trim().toLowerCase() === 'code';
}

export const CODE_MODE_INSTRUCTIONS =
  'Alera controls coding workspaces, terminals, and agents on the runtimes this connection was granted. ' +
  'This connection uses Code Mode: find the Alera API with `search`, then write one JavaScript async function ' +
  'for `execute` that calls `alera.<tool>(input)` and returns only what you need. Start with ' +
  '`alera.list_runtimes()`, and pass `runtime` (name or id) to every other call whenever more than one runtime ' +
  'is online. Nothing is remembered between executions. Alera skills explain each kind of task: before the ' +
  'first Alera task of a conversation, read the matching one with `alera.list_skills()` and ' +
  '`alera.read_skill({ name, file })`; the tools a skill names are the `alera.*` functions.';

const READ_ONLY = { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false };

export const CODE_MODE_TOOL_DEFINITIONS = [
  {
    name: SEARCH_TOOL,
    title: 'Search Alera API',
    description:
      'Search the Alera API by keywords (for example "workspace pull request" or an exact tool name). Returns TypeScript declarations of the matching `alera.*` functions, with their inputs and access class, to call inside execute. Needs no runtime.',
    inputSchema: {
      type: 'object',
      properties: {
        query: { type: 'string', minLength: 1, description: 'Keywords or a tool name.' },
        limit: {
          type: 'integer',
          minimum: 1,
          maximum: MAX_SEARCH_LIMIT,
          description: `Most functions to return (default ${DEFAULT_SEARCH_LIMIT}).`,
        },
      },
      required: ['query'],
      additionalProperties: false,
    },
    annotations: { title: 'Search Alera API', ...READ_ONLY },
  },
  {
    name: EXECUTE_TOOL,
    title: 'Execute Alera Code',
    description:
      'Run a JavaScript async arrow function, such as `async () => { const { runtimes } = await alera.list_runtimes(); return runtimes; }`, in an isolated sandbox without network access. ' +
      'Each `alera.<tool>(input)` call runs one Alera tool with the same permissions as calling it directly and resolves to its JSON result; a tool error throws an Error with its message. ' +
      `Return only what you need: the return value (at most about ${RESULT_MAX_TOKENS} tokens) and console.log output come back. ` +
      `Limits: ${MAX_CALLS_PER_EXECUTION} tool calls (${MAX_CONCURRENT_CALLS} at a time) and ${EXECUTE_TIMEOUT_MS / 1000} seconds per execution, so start long waits in their own execution.`,
    inputSchema: {
      type: 'object',
      properties: {
        code: { type: 'string', minLength: 1, maxLength: MAX_CODE_CHARS, description: 'The async arrow function.' },
      },
      required: ['code'],
      additionalProperties: false,
    },
    annotations: {
      title: 'Execute Alera Code',
      readOnlyHint: false,
      destructiveHint: true,
      idempotentHint: false,
      openWorldHint: false,
    },
  },
];

interface ApiFunction {
  name: string;
  title: string;
  description: string;
  access: string;
  inputSchema: Record<string, unknown>;
}

function apiFunctions(tools: Map<string, CatalogTool>): ApiFunction[] {
  const fixed: ApiFunction[] = [LIST_RUNTIMES_DEFINITION, ...SKILL_TOOL_DEFINITIONS].map((tool) => ({
    name: tool.name,
    title: tool.title,
    // Code Mode instructions cover skills once, so the per-tool reminder is dropped.
    description: tool.description.replace(` ${SKILLS_REMINDER}`, ''),
    access: 'read',
    inputSchema: tool.inputSchema,
  }));
  return [
    ...fixed,
    ...Array.from(tools.values(), (tool) => ({
      name: tool.name,
      title: tool.title,
      description: tool.description,
      access: tool.access,
      inputSchema: withRuntimeArgument(tool.inputSchema),
    })),
  ];
}

function words(text: string): string[] {
  return text.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
}

function score(fn: ApiFunction, terms: string[]): number {
  const nameWords = new Set(words(fn.name));
  const title = fn.title.toLowerCase();
  const description = fn.description.toLowerCase();
  let total = 0;
  for (const term of terms) {
    if (nameWords.has(term)) total += 5;
    else if (fn.name.includes(term)) total += 3;
    if (title.includes(term)) total += 2;
    if (description.includes(term)) total += 1;
  }
  return total;
}

type Codemode = typeof import('@cloudflare/codemode');

// Loaded on first use, so the standard endpoint never evaluates the sandbox library.
let codemodeModule: Promise<Codemode> | null = null;
function codemode(): Promise<Codemode> {
  codemodeModule ??= import('@cloudflare/codemode');
  return codemodeModule;
}

/**
 * Declarations without the per-parameter JSDoc, which repeats the property comments, and
 * without output aliases: the catalog has no output schemas, so each one is `unknown`.
 */
async function declarations(functions: ApiFunction[]): Promise<string> {
  const { generateTypesFromJsonSchema } = await codemode();
  const descriptors: Record<string, { description: string; inputSchema: Record<string, unknown> }> = {};
  for (const fn of functions) {
    descriptors[fn.name] = { description: `[${fn.access}] ${fn.description}`, inputSchema: fn.inputSchema };
  }
  return generateTypesFromJsonSchema(descriptors as never)
    .split('\n')
    .filter((line) => !/^\s*\*\s*@param\s/.test(line) && !/^type \w+Output = unknown$/.test(line))
    .join('\n')
    .replace(/Promise<\w+Output>/g, 'Promise<unknown>')
    .replace(/^declare const codemode:/m, `declare const ${NAMESPACE}:`);
}

export async function searchApi(
  args: Record<string, unknown>,
  tools: Map<string, CatalogTool> = RUNTIME_TOOLS,
): Promise<ToolResult> {
  if (typeof args.query !== 'string' || !args.query.trim()) return toolError('invalid_argument: query is required.');
  const limit = args.limit ?? DEFAULT_SEARCH_LIMIT;
  if (!Number.isInteger(limit) || (limit as number) < 1 || (limit as number) > MAX_SEARCH_LIMIT) {
    return toolError(`invalid_argument: limit must be an integer from 1 to ${MAX_SEARCH_LIMIT}.`);
  }
  const functions = apiFunctions(tools);
  const query = args.query.trim();
  const exact = functions.find((fn) => fn.name === query);
  const terms = words(query);
  const ranked = exact
    ? [exact]
    : functions
        .map((fn, index) => ({ fn, index, score: score(fn, terms) }))
        .filter((entry) => entry.score > 0)
        .sort((left, right) => right.score - left.score || left.index - right.index)
        .map((entry) => entry.fn);
  if (ranked.length === 0) {
    return toolError(`not_found: No Alera function matches "${query}". Try broader keywords.`);
  }
  const shown = ranked.slice(0, limit as number);
  const header =
    `// ${shown.length} of ${ranked.length} matching functions. Call them inside execute as ` +
    `${NAMESPACE}.<name>(input); [read], [execute], and [admin] name the access each one needs.`;
  const more = ranked.slice(shown.length, shown.length + MORE_NAMES).map((fn) => fn.name);
  const footer = more.length > 0 ? `\n// Also matching (search an exact name for its declaration): ${more.join(', ')}` : '';
  return { content: [{ type: 'text', text: `${header}\n${await declarations(shown)}${footer}` }] };
}

function toolErrorText(result: ToolResult): string {
  const text = result.content
    .map((item) => (typeof item.text === 'string' ? item.text : ''))
    .filter(Boolean)
    .join('\n');
  return text || 'The tool failed.';
}

/** What a sandbox call resolves to: the structured result, else the parsed or raw text. */
function sandboxValue(result: ToolResult): unknown {
  if (result.structuredContent !== undefined) return result.structuredContent;
  const texts = result.content.filter((item) => item.type === 'text' && typeof item.text === 'string');
  if (texts.length === 1 && result.content.length === 1) {
    const text = texts[0].text as string;
    try {
      return JSON.parse(text);
    } catch {
      return text;
    }
  }
  return result.content;
}

export interface CodeModeContext {
  gateway: GatewayContext;
  access: McpAccess;
  /** Charges the per-token MCP limiter for one nested call. */
  limit(): Promise<boolean>;
}

function serialized(value: unknown): string {
  if (value === undefined) return 'undefined';
  try {
    return typeof value === 'string' ? value : JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export async function executeCode(
  context: CodeModeContext,
  args: Record<string, unknown>,
  tools: Map<string, CatalogTool> = RUNTIME_TOOLS,
): Promise<ToolCallOutcome> {
  if (typeof args.code !== 'string' || !args.code.trim()) {
    return { kind: 'result', result: toolError('invalid_argument: code is required.') };
  }
  if (args.code.length > MAX_CODE_CHARS) {
    return { kind: 'result', result: toolError(`invalid_argument: code exceeds ${MAX_CODE_CHARS} characters.`) };
  }
  const loader = context.gateway.env.MCP_CODE_LOADER;
  if (!loader) return { kind: 'result', result: toolError('code_mode_unavailable: Code Mode is not configured.') };

  let calls = 0;
  let unauthorized = false;
  let running = 0;
  const waiting: Array<() => void> = [];
  const slot = async (): Promise<() => void> => {
    if (running >= MAX_CONCURRENT_CALLS) await new Promise<void>((resolve) => waiting.push(resolve));
    running++;
    return () => {
      running--;
      waiting.shift()?.();
    };
  };
  const fns: Record<string, (...input: unknown[]) => Promise<unknown>> = {};
  for (const fn of apiFunctions(tools)) {
    fns[fn.name] = async (input: unknown = {}) => {
      if (unauthorized) throw new Error('unauthorized: The access token is no longer valid.');
      if (!isJsonObject(input)) throw new Error(`invalid_argument: ${fn.name} takes one input object.`);
      if (++calls > MAX_CALLS_PER_EXECUTION) {
        throw new Error(`call_limit: An execution may make at most ${MAX_CALLS_PER_EXECUTION} tool calls.`);
      }
      if (!(await context.limit())) throw new Error('rate_limited: Too many requests. Try again shortly.');
      const release = await slot();
      let outcome: ToolCallOutcome;
      try {
        outcome = await callTool(context.gateway, context.access, { name: fn.name, arguments: input });
      } finally {
        release();
      }
      if (outcome.kind === 'unauthorized') {
        unauthorized = true;
        throw new Error('unauthorized: The access token is no longer valid.');
      }
      if (outcome.kind === 'invalid') throw new Error(`invalid_argument: ${outcome.message}`);
      if (outcome.result.isError) throw new Error(toolErrorText(outcome.result));
      return sandboxValue(outcome.result);
    };
  }

  const { DynamicWorkerExecutor, truncateResult } = await codemode();
  // globalOutbound null: fetch() and connect() throw inside the sandbox. It gets no bindings,
  // so tokens and origin credentials stay on this side of the RPC boundary.
  const executor = new DynamicWorkerExecutor({ loader, timeout: EXECUTE_TIMEOUT_MS, globalOutbound: null });
  let outcome: Awaited<ReturnType<typeof executor.execute>>;
  try {
    outcome = await executor.execute(args.code, [{ name: NAMESPACE, fns }]);
  } catch {
    return { kind: 'result', result: toolError('code_mode_unavailable: The sandbox could not start.') };
  }
  // A token revoked mid-execution must still reach the client as a 401 so it signs in again.
  if (unauthorized) return { kind: 'unauthorized' };
  const content: Array<Record<string, unknown>> = [];
  if (outcome.error) {
    content.push({ type: 'text', text: `error: ${outcome.error}` });
  } else {
    content.push({
      type: 'text',
      text: serialized(truncateResult(outcome.result, { maxTokens: RESULT_MAX_TOKENS })),
    });
  }
  if (outcome.logs && outcome.logs.length > 0) {
    const logs = truncateResult(outcome.logs.join('\n'), { maxTokens: RESULT_MAX_TOKENS / 4 });
    content.push({ type: 'text', text: `console:\n${serialized(logs)}` });
  }
  return { kind: 'result', result: outcome.error ? { content, isError: true } : { content } };
}

/** `tools/call` in Code Mode: only `search` and `execute` exist. */
export async function callCodeModeTool(
  context: CodeModeContext,
  params: Record<string, unknown>,
): Promise<ToolCallOutcome> {
  if (typeof params.name !== 'string') return { kind: 'invalid', message: 'The tool name is required.' };
  if (params.arguments !== undefined && !isJsonObject(params.arguments)) {
    return { kind: 'invalid', message: 'Tool arguments must be an object.' };
  }
  const args = (params.arguments ?? {}) as Record<string, unknown>;
  if (params.name === SEARCH_TOOL) return { kind: 'result', result: await searchApi(args) };
  if (params.name === EXECUTE_TOOL) return executeCode(context, args);
  return {
    kind: 'invalid',
    message: `Unknown tool: ${params.name}. In Code Mode call it inside execute as ${NAMESPACE}.${params.name}(input).`,
  };
}
