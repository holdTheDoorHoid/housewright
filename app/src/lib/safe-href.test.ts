import { describe, it, expect } from 'vitest';
import { safeHref } from './links';

// Security review H1: addresses from a server must never run script.
describe('safeHref', () => {
  it('allows https, mail and phone links', () => {
    expect(safeHref('https://customer-portal.paddle.com/x')).toBe('https://customer-portal.paddle.com/x');
    expect(safeHref('mailto:ana@example.org')).toBe('mailto:ana@example.org');
    expect(safeHref('tel:+12155550101')).toBe('tel:+12155550101');
    expect(safeHref('http://127.0.0.1:8787/a/')).toBe('http://127.0.0.1:8787/a/');
  });
  it('refuses everything else', () => {
    for (const bad of [
      'javascript:alert(1)',
      ' javascript:alert(1)',
      'JaVaScRiPt:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'vbscript:x',
      'blob:https://example.org/x',
      'file:///etc/passwd',
      'http://example.org/',
      'https://user:pw@example.org/',
      'not a url',
    ]) {
      expect(safeHref(bad), bad).toBeNull();
    }
  });
});
