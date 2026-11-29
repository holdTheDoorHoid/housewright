import { describe, it, expect, vi, afterEach } from 'vitest';
import { guardedRunner, isTrap, STOPPED_TEXT } from './worker-guard';
import type { FromWorker, ToWorker } from './protocol';
import { WasmBackend } from './wasm';
import { onStopped } from './stopped';

const trap = () => new WebAssembly.RuntimeError('unreachable');
const msg = (id: number): ToWorker => ({ id, cmd: 'x', args: '{}' });

describe('worker guard', () => {
  it('answers a call whose work throws, instead of leaving it waiting', () => {
    const out: FromWorker[] = [];
    const { run } = guardedRunner(() => {
      throw new Error('boom');
    }, (m) => out.push(m));
    run(msg(7));
    expect(out).toHaveLength(1);
    expect(out[0]).toMatchObject({ type: 'result', id: 7 });
    expect(JSON.parse((out[0] as { text: string }).text).error.code).toBe('internal');
  });

  it('on a trap: answers that call, says "stopped" once, then answers everything after', () => {
    const out: FromWorker[] = [];
    const dispatch = vi.fn(() => {
      throw trap();
    });
    const { run } = guardedRunner(dispatch, (m) => out.push(m));
    run(msg(1));
    run(msg(2));
    run(msg(3));
    expect(out.filter((m) => m.type === 'stopped')).toHaveLength(1);
    const results = out.filter((m) => m.type === 'result') as { id: number; text: string }[];
    expect(results.map((r) => r.id)).toEqual([1, 2, 3]);
    expect(results.every((r) => JSON.parse(r.text).error.code === 'stopped')).toBe(true);
    expect(dispatch).toHaveBeenCalledTimes(1); // a half-borrowed core is never called again
  });

  it('a later failure of an async branch also stops', () => {
    const out: FromWorker[] = [];
    const { fail } = guardedRunner(() => {}, (m) => out.push(m));
    fail(5, trap());
    expect(out.map((m) => m.type)).toEqual(['stopped', 'result']);
    expect(isTrap(new Error('x'))).toBe(false);
  });
});

describe('page side', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('rejects waiting calls and tells the app once when the worker says stopped', async () => {
    const listeners: ((e: MessageEvent<FromWorker>) => void)[] = [];
    const emit = (m: FromWorker) => [...listeners].forEach((f) => f({ data: m } as MessageEvent<FromWorker>));
    const posted: unknown[] = [];
    class FakeWorker {
      addEventListener(t: string, f: (e: MessageEvent<FromWorker>) => void) {
        if (t === 'message') listeners.push(f);
      }
      removeEventListener(_: string, f: (e: MessageEvent<FromWorker>) => void) {
        listeners.splice(listeners.indexOf(f), 1);
      }
      postMessage(m: unknown) {
        posted.push(m);
      }
      terminate() {}
    }
    vi.stubGlobal('Worker', FakeWorker);
    const started = WasmBackend.start();
    emit({ type: 'ready', storage: 'memory' });
    const backend = await started;
    const stopped = vi.fn();
    onStopped(stopped);
    const waiting = backend.call('status', {});
    const rejected = expect(waiting).rejects.toMatchObject({ code: 'stopped', message: STOPPED_TEXT });
    emit({ type: 'stopped' });
    await rejected;
    emit({ type: 'stopped' });
    expect(stopped).toHaveBeenCalledTimes(1);
    expect(posted).toHaveLength(1);
  });
});
