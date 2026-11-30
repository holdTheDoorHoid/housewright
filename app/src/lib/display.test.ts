import { describe, it, expect, beforeEach } from 'vitest';
import { loadDisplay, saveDisplay, applyDisplay } from './display';

describe('text size and contrast (D-324)', () => {
  beforeEach(() => {
    localStorage.clear();
    applyDisplay({ text: 'standard', contrast: false });
  });
  it('starts standard and remembers a choice on this device', () => {
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false });
    saveDisplay({ text: 'largest', contrast: true });
    expect(document.documentElement.dataset.text).toBe('largest');
    expect(document.documentElement.dataset.contrast).toBe('high');
    expect(loadDisplay()).toEqual({ text: 'largest', contrast: true });
  });
  it('ignores anything it does not know', () => {
    localStorage.setItem('hw-display', '{"text":"huge","contrast":"yes"}');
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false });
    localStorage.setItem('hw-display', 'not json');
    expect(loadDisplay()).toEqual({ text: 'standard', contrast: false });
  });
});
