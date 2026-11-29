import { mock } from 'bun:test';

// Stand-ins for the workerd module so Code Mode can load under `bun test`. Real isolation
// is checked in workerd by `tool/code_mode_pilot.mjs`.
mock.module('cloudflare:workers', () => ({
  DurableObject: class {},
  RpcTarget: class {},
  WorkerEntrypoint: class {},
}));
