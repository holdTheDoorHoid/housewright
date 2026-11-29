import { describe, it, expect } from 'vitest';
import { app, toast, routeChanged, TOAST_FOLLOWS_MS } from './state.svelte';

describe('messages and page changes', () => {
  it('keeps a message raised just before the screen moves on', () => {
    toast({ text: 'Switched on 2 tasks.' });
    routeChanged(Date.now() + 100);
    expect(app.toast?.text).toBe('Switched on 2 tasks.');
  });
  it('does not carry an old message onto an unrelated page', () => {
    toast({ text: 'Saved with the record.' });
    routeChanged(Date.now() + TOAST_FOLLOWS_MS + 500);
    expect(app.toast).toBeNull();
  });
});
