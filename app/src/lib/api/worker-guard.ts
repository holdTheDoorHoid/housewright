// Keeps the database worker from hanging when the WebAssembly core traps
// (security review WE-4). A trap can leave the core's state half-borrowed,
// so after one the worker answers every call with "stopped" and tells the
// page once; the page then asks the person to reload.
import type { FromWorker, ToWorker } from './protocol';

export const STOPPED_TEXT = 'Housewright stopped. Reload this page to carry on. Anything already saved is kept.';

/** A WebAssembly trap (unreachable, out of memory, a Rust panic). */
export function isTrap(e: unknown): boolean {
  return typeof WebAssembly !== 'undefined' && e instanceof WebAssembly.RuntimeError;
}

const errorResult = (id: number, code: string, message: string): FromWorker => ({
  type: 'result',
  id,
  text: JSON.stringify({ error: { code, message } }),
});

export function guardedRunner(dispatch: (m: ToWorker) => void, post: (m: FromWorker) => void) {
  let stopped = false;

  function stop(id: number) {
    if (!stopped) {
      stopped = true;
      post({ type: 'stopped' });
    }
    post(errorResult(id, 'stopped', STOPPED_TEXT));
  }

  /** Answer one call whose work failed with `e`. */
  function fail(id: number, e: unknown) {
    if (stopped || isTrap(e)) stop(id);
    else post(errorResult(id, 'internal', String((e as Error)?.message ?? e)));
  }

  function run(m: ToWorker) {
    if (stopped) return stop(m.id);
    try {
      dispatch(m);
    } catch (e) {
      fail(m.id, e);
    }
  }

  return { run, fail };
}
