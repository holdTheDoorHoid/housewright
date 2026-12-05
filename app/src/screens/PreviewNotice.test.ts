import { describe, it, expect, afterEach } from 'vitest';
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
});
