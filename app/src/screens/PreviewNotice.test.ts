import { describe, it, expect, afterEach, vi } from 'vitest';

const backend = vi.hoisted(() => ({ kind: 'test' as string }));
vi.mock('../lib/api', async (orig) => ({
  ...(await orig<typeof import('../lib/api')>()),
  currentBackend: () => ({ kind: backend.kind }),
}));
import { render, screen, cleanup } from '@testing-library/svelte';
import PreviewNotice from './PreviewNotice.svelte';
import { REPORT_PROBLEM_URL } from '../lib/preview';

describe('the preview notice (D-366)', () => {
  afterEach(() => cleanup());

  it('says it is a test version, asks for a backup and warns about safety checks, in plain words', () => {
    render(PreviewNotice);
    const box = screen.getByTestId('preview-notice');
    const text = box.textContent ?? '';
    expect(text).toMatch(/early test version/);
    expect(text).toMatch(/may change/);
    expect(text).toMatch(/backup file/);
    expect(text).toMatch(/smoke alarms/);
    expect(text).toMatch(/not yet\s+reviewed/);
  });

  it('links to the issue tracker, in a new tab without a referrer', () => {
    render(PreviewNotice);
    const a = screen.getByRole('link', { name: 'Report a problem' }) as HTMLAnchorElement;
    expect(a.getAttribute('href')).toBe(REPORT_PROBLEM_URL);
    expect(REPORT_PROBLEM_URL).toBe('https://github.com/holdTheDoorHoid/housewright/issues');
    expect(a.rel).toContain('noopener');
    expect(a.rel).toContain('noreferrer');
  });

  it('in the web version only, says reminders need the page open and Safari may delete its data', () => {
    backend.kind = 'wasm';
    render(PreviewNotice);
    const web = screen.getByTestId('preview-notice').textContent ?? '';
    expect(web).toMatch(/only while the page is open/);
    expect(web).toMatch(/Safari may delete its data/);
    cleanup();
    backend.kind = 'tauri';
    render(PreviewNotice);
    const app = screen.getByTestId('preview-notice').textContent ?? '';
    expect(app).not.toMatch(/page is open/);
    expect(app).not.toMatch(/Safari/);
    backend.kind = 'test';
  });
});
