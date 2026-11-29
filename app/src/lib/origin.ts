// A sync server must not be the web app's own site (security review WE-2).
// Everything a sync server serves, a link page for instance, would then run
// in the same browser storage as the household's database and keys.
import { currentBackend } from './api';

function originOf(address: string, base?: string): string | null {
  try {
    // `new URL(...).origin` lowercases the host and drops default ports and paths.
    const o = new URL(address.trim(), base).origin;
    return o === 'null' ? null : o;
  } catch {
    return null;
  }
}

/** True when `server` is on the same origin as `pageOrigin`. */
export function isSameOrigin(server: string, pageOrigin: string): boolean {
  const a = originOf(server);
  const b = originOf(pageOrigin);
  return a !== null && a === b;
}

export const OWN_SITE_TEXT =
  "That address is this app's own website. Use a different address for the sync server, so the two stay apart.";

/** On the web build only: why this server address is refused, or null. */
export function ownSiteProblem(server: string, pageOrigin: string = globalThis.location?.origin ?? ''): string | null {
  if (currentBackend()?.kind !== 'wasm') return null;
  return isSameOrigin(server, pageOrigin) ? OWN_SITE_TEXT : null;
}
