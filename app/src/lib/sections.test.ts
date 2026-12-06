import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CATEGORY_LOOK, CATEGORY_NAMES, CATEGORY_ORDER, RECORDS, sectionOf } from './sections';
import { CATEGORY_LABELS } from './labels';
import { ICONS } from './icons';

const rust = (f: string) => readFileSync(resolve(process.cwd(), '../crates/binder/src', f), 'utf8');

// The app's sections mirror the binder's (D-370, D-371). Like the command
// list test, these read the Rust source, so the two can never drift.
describe('sections mirror the binder', () => {
  it('names match text.rs category()', () => {
    const src = rust('text.rs');
    const start = src.indexOf('pub fn category(');
    const body = src.slice(start, src.indexOf('\n}\n', start));
    const rows = [...body.matchAll(/"([a-z_]+)" => \("([^"]+)", "([^"]+)"\)/g)].map((m) => [m[1], m[2], m[3]]);
    const other = /_ => \("([^"]+)", "([^"]+)"\)/.exec(body)!;
    const fromRust = Object.fromEntries([...rows.map(([k, a, b]) => [k, [a, b]]), ['general', [other[1], other[2]]]]);
    expect(CATEGORY_NAMES).toEqual(fromRust);
  });

  it('order matches text.rs CATEGORY_ORDER', () => {
    const src = rust('text.rs');
    const start = src.indexOf('pub const CATEGORY_ORDER');
    const list = [...src.slice(start, src.indexOf('];', start)).matchAll(/"([a-z_]+)"/g)].map((m) => m[1]);
    expect(CATEGORY_ORDER).toEqual(list);
  });

  it('colours and icons match typeset.rs look("things:…")', () => {
    const src = rust('typeset.rs');
    const looks = Object.fromEntries(
      [...src.matchAll(/"things:([a-z_]+)" => \("([a-z]+)", "([a-z-]+)"\)/g)].map((m) => [m[1], [m[2], m[3]]]),
    );
    expect(CATEGORY_LOOK).toEqual(looks);
  });

  it('every template category has a section, and every icon exists', () => {
    for (const k of Object.keys(CATEGORY_LABELS)) expect(Object.hasOwn(CATEGORY_NAMES, k), k).toBe(true);
    for (const [, icon] of Object.values(CATEGORY_LOOK)) expect(ICONS[icon], icon).toBeTruthy();
    expect(ICONS[RECORDS.icon]).toBeTruthy();
  });
});

describe('sectionOf', () => {
  it('maps a category to its name, icon and colour class', () => {
    expect(sectionOf('plumbing')).toMatchObject({ name: 'Water', icon: 'droplet', cls: 'sec-water' });
    expect(sectionOf('heating_cooling')).toMatchObject({ name: 'Heating', icon: 'flame', cls: 'sec-heating' });
    expect(sectionOf('electrical')).toMatchObject({ name: 'Electrical', icon: 'zap', cls: 'sec-electrical' });
    expect(sectionOf('safety')).toMatchObject({ name: 'Safety', icon: 'shield', cls: 'sec-safety' });
    expect(sectionOf('exterior')).toMatchObject({ name: 'Outside', icon: 'tree-deciduous', cls: 'sec-outside' });
    expect(sectionOf('yard')).toMatchObject({ name: 'Yard', icon: 'leaf', cls: 'sec-outside' });
    expect(sectionOf('appliances')).toMatchObject({ name: 'Appliances', cls: 'sec-teal' });
    expect(sectionOf('structure')).toMatchObject({ name: 'Structure', cls: 'sec-slate' });
  });

  it('treats none, unknown and belongings as Other, in slate', () => {
    for (const c of [null, undefined, '', 'furniture', 'toString']) {
      expect(sectionOf(c)).toMatchObject({ key: 'general', name: 'Other', icon: 'wrench', cls: 'sec-slate' });
    }
  });

  it('safety is plum, like the binder, and no section is red (D-371)', () => {
    expect(CATEGORY_LOOK.safety[0]).toBe('plum');
    expect(Object.values(CATEGORY_LOOK).some(([c]) => (c as string) === 'red')).toBe(false);
    expect(CATEGORY_ORDER.filter((c) => sectionOf(c).cls === 'sec-safety')).toEqual(['safety']);
  });
  it('app.css gives safety the plum pairs', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/app.css'), 'utf8');
    expect(css).toContain('--sec-safety: #7a3f8f;');
    expect(css).toContain('--sec-safety-bg: #f2e8f5;');
    expect(css).toContain('--sec-safety: #d9a8ec;');
    expect(css).toContain('--sec-safety-bg: #3a2742;');
  });
});
