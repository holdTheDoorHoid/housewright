// The web app refuses to run inside another page's frame (WE-3). GitHub
// Pages cannot send frame-ancestors, so in the preview this is the only
// guard (D-366).
import { describe, it, expect, vi, beforeEach } from 'vitest';

const mount = vi.fn(() => ({}));
vi.mock('svelte', async (orig) => ({ ...(await orig<typeof import('svelte')>()), mount }));
vi.mock('./App.svelte', () => ({ default: {} }));
let framed = false;
vi.mock('./lib/frame-guard', async (orig) => ({
  ...(await orig<typeof import('./lib/frame-guard')>()),
  isFramed: () => framed,
}));

describe('starting the app', () => {
  beforeEach(() => {
    vi.resetModules();
    mount.mockClear();
    document.body.innerHTML = '<div id="app"></div>';
  });

  it('starts normally at the top level', async () => {
    framed = false;
    await import('./main');
    expect(mount).toHaveBeenCalledTimes(1);
  });

  it('in a frame: starts nothing, says why, and links to its own address', async () => {
    framed = true;
    location.hash = '#/sync';
    await import('./main');
    expect(mount).not.toHaveBeenCalled();
    const root = document.getElementById('app')!;
    expect(root.textContent).toContain('Open Housewright in its own tab');
    const href = root.querySelector('a')!.getAttribute('href')!;
    expect(href).toBe(location.origin + location.pathname);
    expect(href).not.toContain('#');
  });
});
