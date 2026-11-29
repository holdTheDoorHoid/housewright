import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const calls: unknown[] = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args: unknown) => {
    calls.push([cmd, args]);
    return cmd === 'save_for_viewer' ? 'house-binder.pdf' : undefined;
  },
}));

import { useBackend, type Backend } from './api';
import { holdSecureScreen, secureHolders } from './secure-screen';
import { openFile } from './files';

const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  calls.length = 0;
  useBackend({ kind: 'tauri' } as unknown as Backend);
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 15) Mobile');
});
afterEach(() => vi.restoreAllMocks());

describe('secure screen (SH-8)', () => {
  it('is on while any screen holds it, and off when the last lets go', async () => {
    const a = holdSecureScreen();
    const b = holdSecureScreen();
    a();
    a(); // letting go twice counts once
    await flush();
    expect(calls).toEqual([['plugin:reminders|secure_screen', { on: true }]]);
    b();
    await flush();
    expect(calls).toEqual([
      ['plugin:reminders|secure_screen', { on: true }],
      ['plugin:reminders|secure_screen', { on: false }],
    ]);
    expect(secureHolders()).toBe(0);
  });

  it('does nothing outside the phone apps', async () => {
    useBackend({ kind: 'wasm' } as unknown as Backend);
    holdSecureScreen()();
    await flush();
    expect(calls).toEqual([]);
  });
});

describe('files on the phone (SH-2)', () => {
  it('hands the native side a file name and the type, never a path', async () => {
    await openFile('binder_pdf', { edition: 'full' } as never, 'house binder.pdf', 'application/pdf');
    expect(calls[0]).toEqual(['save_for_viewer', { cmd: 'binder_pdf', args: { edition: 'full' }, filename: 'house binder.pdf', mime: 'application/pdf' }]);
    expect(calls[1]).toEqual([
      'plugin:reminders|view_file',
      { name: 'house-binder.pdf', mime: 'application/pdf', title: 'house binder.pdf' },
    ]);
  });
});
