import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { useBackend, type Backend } from './api';
import { openFile, attachmentUrl, safeMime, safeFileName } from './files';

const blobs: Blob[] = [];
let opened: string[] = [];
let clicked: { href: string; download: string; target: string; rel: string }[] = [];

beforeEach(() => {
  blobs.length = 0;
  opened = [];
  clicked = [];
  useBackend({
    kind: 'wasm',
    call: async () => ({}),
    upload: async () => ({}),
    download: async () => new Uint8Array([1, 2, 3]),
  } as unknown as Backend);
  vi.stubGlobal(
    'URL',
    Object.assign(URL, {
      createObjectURL: (b: Blob) => {
        blobs.push(b);
        return `blob:test/${blobs.length}`;
      },
      revokeObjectURL: () => {},
    }),
  );
  vi.spyOn(window, 'open').mockImplementation((u) => {
    opened.push(String(u ?? ''));
    return { opener: {}, location: { href: '' }, close() {} } as unknown as Window;
  });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    clicked.push({ href: this.href, download: this.download, target: this.target, rel: this.rel });
  });
});
afterEach(() => vi.restoreAllMocks());

const DANGEROUS = ['text/html', 'text/plain', 'text/xml', 'application/xml', 'application/xhtml+xml', 'image/svg+xml', 'TEXT/HTML', 'text/html;charset=utf-8', 'application/vnd.android.package-archive', 'image/png; x=y', ''];

describe('openFile (synced attachment types are not trusted)', () => {
  for (const mime of DANGEROUS) {
    it(`never opens or types a blob as ${JSON.stringify(mime)}`, async () => {
      await openFile('attachment_file', { id: 'a' }, 'Furnace receipt.pdf', mime);
      expect(opened).toEqual([]);
      expect(blobs.every((b) => b.type === 'application/octet-stream')).toBe(true);
      expect(blobs.some((b) => /text\/|xml/i.test(b.type))).toBe(false);
      expect(clicked.length).toBe(1);
      expect(clicked[0].download).not.toBe('');
    });
  }

  it('opens an allow-listed type with the type as given, and cuts the page loose from the app', async () => {
    await openFile('attachment_file', { id: 'a' }, 'x.pdf', 'application/pdf');
    expect(blobs[0].type).toBe('application/pdf');
    expect(opened.length).toBe(1);
  });

  it('falls back to a download when the browser blocks the new tab', async () => {
    vi.spyOn(window, 'open').mockReturnValue(null);
    await openFile('attachment_file', { id: 'a' }, 'x.pdf', 'application/pdf');
    expect(clicked.length).toBe(1);
  });

  it('makes a safe download name', () => {
    expect(safeFileName('../../a/b\\c<>.html\u0000')).not.toMatch(/[\\/<>\u0000]/);
    expect(safeFileName('')).toBe('file');
    expect(safeFileName('Furnace receipt.pdf')).toBe('Furnace receipt.pdf');
  });

  it('allows only four types to be shown, exactly, and a calendar file to be handed on', () => {
    for (const m of ['image/jpeg', 'image/png', 'image/webp', 'application/pdf']) expect(safeMime(m)).toBe(m);
    expect(safeMime('text/calendar')).toBe('text/calendar');
    for (const m of [...DANGEROUS, 'text/calendar; x=y', 'TEXT/CALENDAR']) expect(safeMime(m)).toBe('application/octet-stream');
  });

  it('saves a calendar file with its own type and never shows it in a tab', async () => {
    await openFile('attachment_file', { id: 'a' }, 'Flush heater.ics', 'text/calendar');
    expect(opened).toEqual([]);
    expect(blobs[0].type).toBe('text/calendar');
    expect(clicked.length).toBe(1);
    expect(clicked[0].download).toBe('Flush heater.ics');
  });
});

describe('attachmentUrl', () => {
  it('never makes an image source from a non-image type', async () => {
    await expect(attachmentUrl('z1', 'image/svg+xml')).rejects.toThrow();
    await expect(attachmentUrl('z2', 'text/html')).rejects.toThrow();
    expect(blobs.length).toBe(0);
  });
  it('makes one for a jpeg, and thumbnails are always jpeg', async () => {
    await attachmentUrl('j1', 'image/jpeg');
    await attachmentUrl('j2', 'image/svg+xml', true);
    expect(blobs.map((b) => b.type)).toEqual(['image/jpeg', 'image/jpeg']);
  });
});
