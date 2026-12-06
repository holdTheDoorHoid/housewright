import { describe, it, expect, afterEach } from 'vitest';
import { render, cleanup } from '@testing-library/svelte';
import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import Icon from './Icon.svelte';
import { ICONS, iconMarkup } from '../lib/icons';

describe('Icon (D-371)', () => {
  afterEach(cleanup);

  it('draws a binder icon, hidden from screen readers, in the text colour', () => {
    const { container } = render(Icon, { name: 'droplet' });
    const span = container.querySelector('[data-icon="droplet"]')!;
    expect(span.getAttribute('aria-hidden')).toBe('true');
    const svg = span.querySelector('svg')!;
    expect(svg).toBeTruthy();
    expect(svg.getAttribute('aria-hidden')).toBe('true');
    expect(svg.getAttribute('focusable')).toBe('false');
    expect(svg.getAttribute('stroke')).toBe('currentColor');
    // No fixed colour anywhere in the drawing.
    expect(span.innerHTML).not.toMatch(/#[0-9a-f]{3,6}/i);
  });

  it('sizes in em, so it grows with the text size (D-324)', () => {
    const { container } = render(Icon, { name: 'check', size: 1.5 });
    const span = container.querySelector<HTMLElement>('[data-icon="check"]')!;
    expect(span.style.getPropertyValue('--icon-size')).toBe('1.5em');
  });

  it('draws nothing for a name it does not know', () => {
    expect(iconMarkup('no-such-icon')).toBe('');
    const { container } = render(Icon, { name: 'no-such-icon' });
    expect(container.querySelector('svg')).toBeNull();
  });

  it('reads every icon from the binder folder, the one source', () => {
    const dir = resolve(process.cwd(), '../crates/binder/icons');
    const files = readdirSync(dir)
      .filter((f) => f.endsWith('.svg'))
      .map((f) => f.slice(0, -4))
      .sort();
    expect(Object.keys(ICONS).sort()).toEqual(files);
    for (const n of ['calendar', 'house', 'list-checks', 'layout-grid', 'check', 'clock', 'plus', 'search', 'chevron-right']) {
      expect(ICONS[n], n).toMatch(/^<svg [^>]*stroke="currentColor"/);
    }
  });
});
