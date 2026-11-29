// Screens that show a secret (the recovery key, a pairing code, a revealed
// sensitive value) are kept out of screenshots and the app switcher on
// Android and iOS (security review SH-8). Each such screen holds the
// protection while the secret is on screen; it is switched off when the
// last holder lets go, so ordinary screens can still be screenshotted.
import { currentBackend } from './api';
import { phonePlatform } from './reminders';

let holders = 0;

function onPhone(): boolean {
  return currentBackend()?.kind === 'tauri' && phonePlatform(navigator.userAgent, navigator.maxTouchPoints ?? 0) !== null;
}

let chain: Promise<void> = Promise.resolve();

/** Calls go out one after another, so a quick off-then-on keeps its order. */
function set(on: boolean): void {
  chain = chain.then(() => send(on));
}

async function send(on: boolean): Promise<void> {
  if (!onPhone()) return;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('plugin:reminders|secure_screen', { on });
  } catch {
    // An older native side without the command: nothing to do.
  }
}

/**
 * Protect the screen until the returned function is called. Use it in a
 * Svelte `$effect` that returns it, so leaving the screen always lets go.
 */
export function holdSecureScreen(): () => void {
  holders += 1;
  if (holders === 1) set(true);
  let released = false;
  return () => {
    if (released) return;
    released = true;
    holders -= 1;
    if (holders === 0) set(false);
  };
}

/** For tests. */
export function secureHolders(): number {
  return holders;
}
