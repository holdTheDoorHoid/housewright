import { describe, it, expect, afterEach } from 'vitest';
import { render, screen, cleanup } from '@testing-library/svelte';
import Tabs from './Tabs.svelte';

const tabs = [
  { hash: '#/', name: 'today', label: 'Today', icon: 'calendar' },
  { hash: '#/things', name: 'things', label: 'House', icon: 'house' },
  { hash: '#/tasks', name: 'tasks', label: 'Plan', icon: 'list-checks' },
  { hash: '#/more', name: 'more', label: 'More', icon: 'layout-grid' },
];

describe('Tabs (D-371)', () => {
  afterEach(cleanup);

  it('an icon above each word, and the words are the names', () => {
    render(Tabs, { tabs, current: 'today' });
    const nav = screen.getByRole('navigation', { name: 'Main' });
    for (const t of tabs) {
      const a = screen.getByRole('link', { name: t.label });
      expect(nav.contains(a)).toBe(true);
      expect(a.querySelector(`.pill-bg [data-icon="${t.icon}"]`)).toBeTruthy();
    }
  });

  it('marks only the current tab, for screen readers and with the pill', () => {
    render(Tabs, { tabs, current: 'things' });
    expect(screen.getByRole('link', { name: 'House' }).getAttribute('aria-current')).toBe('page');
    for (const n of ['Today', 'Plan', 'More']) {
      expect(screen.getByRole('link', { name: n }).hasAttribute('aria-current')).toBe(false);
    }
    expect(document.querySelectorAll('[aria-current="page"]')).toHaveLength(1);
  });
});
