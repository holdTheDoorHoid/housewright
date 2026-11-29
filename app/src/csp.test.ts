import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

// The web build's policy has no 'unsafe-inline' for styles (WE-6), so no
// screen may write a style attribute as markup. Svelte's `style:` directive
// sets styles through the style object and is fine.
function files(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? files(p) : p.endsWith('.svelte') ? [p] : [];
  });
}

describe('content security policy', () => {
  it('no screen uses a style="" or style={} attribute', () => {
    const bad = files(join(import.meta.dirname)).filter((f) => /<[a-zA-Z][^>]*\sstyle=/.test(readFileSync(f, 'utf8')));
    expect(bad).toEqual([]);
  });
  it('the web policy is tight', () => {
    const cfg = readFileSync(join(import.meta.dirname, '../vite.config.ts'), 'utf8');
    expect(cfg).toContain(`"worker-src 'self'"`);
    expect(cfg).toContain(`"frame-src 'none'"`);
    expect(cfg).toContain(`"style-src 'self'"`);
    expect(cfg).not.toContain('unsafe-inline');
  });
});
