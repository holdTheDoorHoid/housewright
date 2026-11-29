// The page is told once when the database worker has stopped for good
// (a WebAssembly trap, see worker-guard.ts).
const listeners = new Set<() => void>();
let isStopped = false;

export function onStopped(f: () => void): () => void {
  listeners.add(f);
  if (isStopped) f();
  return () => listeners.delete(f);
}

export function signalStopped(): void {
  if (isStopped) return;
  isStopped = true;
  for (const f of listeners) f();
}
