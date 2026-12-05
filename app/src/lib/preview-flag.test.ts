import { describe, it, expect } from 'vitest';
import { previewBuild } from './preview-flag';

describe('preview build setting (D-366)', () => {
  it('is off unless asked for', () => {
    expect(previewBuild({})).toBe(false);
    expect(previewBuild({ HW_PREVIEW: '' })).toBe(false);
    expect(previewBuild({ HW_PREVIEW: '0' })).toBe(false);
  });
  it('reads either name', () => {
    expect(previewBuild({ HW_PREVIEW: '1' })).toBe(true);
    expect(previewBuild({ VITE_PREVIEW: 'true' })).toBe(true);
    expect(previewBuild({ VITE_PREVIEW: '1', HW_PREVIEW: 'yes' })).toBe(true);
  });
  it('stops the build on a contradiction or a typo', () => {
    expect(() => previewBuild({ VITE_PREVIEW: '1', HW_PREVIEW: '0' })).toThrow(/differ/);
    expect(() => previewBuild({ HW_PREVIEW: 'preview' })).toThrow(/not understood/);
  });
});
