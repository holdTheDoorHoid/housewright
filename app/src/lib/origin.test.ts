import { describe, it, expect, afterEach } from 'vitest';
import { isSameOrigin, ownSiteProblem, OWN_SITE_TEXT } from './origin';
import { useBackend, type Backend } from './api';

describe('same-origin check for sync servers', () => {
  const page = 'https://app.example.org';
  it('treats default ports, trailing slashes, paths and case as the same site', () => {
    expect(isSameOrigin('https://app.example.org', page)).toBe(true);
    expect(isSameOrigin('https://app.example.org/', page)).toBe(true);
    expect(isSameOrigin('https://app.example.org:443', page)).toBe(true);
    expect(isSameOrigin('HTTPS://APP.Example.ORG/sync/v1', page)).toBe(true);
    expect(isSameOrigin('  https://app.example.org/x  ', page)).toBe(true);
  });
  it('tells different sites apart', () => {
    expect(isSameOrigin('https://sync.example.org', page)).toBe(false);
    expect(isSameOrigin('http://app.example.org', page)).toBe(false);
    expect(isSameOrigin('https://app.example.org:8443', page)).toBe(false);
    expect(isSameOrigin('https://app.example.org.evil.test', page)).toBe(false);
  });
  it('does not match nonsense', () => {
    expect(isSameOrigin('', page)).toBe(false);
    expect(isSameOrigin('not a url', page)).toBe(false);
    expect(isSameOrigin('data:text/html,x', 'null')).toBe(false);
    expect(isSameOrigin('http://localhost:80', 'http://localhost')).toBe(true);
  });
  describe('refusal applies to the web build only', () => {
    afterEach(() => useBackend({ kind: 'test' } as unknown as Backend));
    it('web', () => {
      useBackend({ kind: 'wasm' } as unknown as Backend);
      expect(ownSiteProblem('https://app.example.org/', page)).toBe(OWN_SITE_TEXT);
      expect(ownSiteProblem('https://other.example.org', page)).toBeNull();
    });
    it('Tauri app', () => {
      useBackend({ kind: 'tauri' } as unknown as Backend);
      expect(ownSiteProblem('https://app.example.org', page)).toBeNull();
    });
  });
});
