import { describe, it, expect } from 'vitest';
import { hostingUrl, PLACEHOLDER_HOSTING } from './hosting-url';

// Review pass 2, P4: one hosting address for the web interface and the core.
describe('hostingUrl', () => {
  it('takes either name, or the placeholder', () => {
    expect(hostingUrl({})).toBe(PLACEHOLDER_HOSTING);
    expect(hostingUrl({ HW_HOSTING_URL: 'https://sync.example.org/' })).toBe('https://sync.example.org');
    expect(hostingUrl({ VITE_HOSTING_URL: 'https://sync.example.org' })).toBe('https://sync.example.org');
    expect(hostingUrl({ VITE_HOSTING_URL: 'https://a.example', HW_HOSTING_URL: 'https://a.example/' })).toBe('https://a.example');
  });
  it('stops the build when the two differ', () => {
    expect(() => hostingUrl({ VITE_HOSTING_URL: 'https://a.example', HW_HOSTING_URL: 'https://b.example' })).toThrow(/differ/);
  });
});
