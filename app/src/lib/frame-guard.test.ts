import { describe, it, expect } from 'vitest';
import { isFramed, showFramedNotice } from './frame-guard';

describe('frame guard', () => {
  it('knows a top-level page from a framed one', () => {
    const top = {};
    expect(isFramed({ top, self: top } as never)).toBe(false);
    expect(isFramed({ top: {}, self: {} } as never)).toBe(true);
  });
  it('treats an unreadable top as framed', () => {
    const w = {
      get top(): never {
        throw new Error('blocked');
      },
      self: {},
    };
    expect(isFramed(w as never)).toBe(true);
  });
  it('shows a plain note and starts nothing', () => {
    const root = document.createElement('div');
    root.innerHTML = '<p>old</p>';
    showFramedNotice(root, 'https://app.example/');
    expect(root.textContent).toContain('Open Housewright in its own tab');
    expect(root.querySelector('a')?.getAttribute('rel')).toBe('noopener');
    expect(root.textContent).not.toContain('old');
  });
});
