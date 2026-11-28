import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BELONGINGS, categoryLabel } from './labels';

describe('belongings categories', () => {
  it('match the Rust list (D-157)', () => {
    const rust = readFileSync(resolve(process.cwd(), '../crates/core/src/inventory.rs'), 'utf8');
    const start = rust.indexOf('pub const BELONGINGS');
    const block = rust.slice(start, rust.indexOf('];', start));
    const pairs = [...block.matchAll(/\("([a-z_]+)", "([^"]+)"\)/g)].map((m) => [m[1], m[2]]);
    expect(pairs).toEqual(BELONGINGS);
  });

  it('have labels', () => {
    expect(categoryLabel('jewellery')).toBe('Jewellery and watches');
    expect(categoryLabel('plumbing')).toBe('Plumbing and water');
  });
});
