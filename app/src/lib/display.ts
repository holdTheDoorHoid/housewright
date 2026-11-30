// Text size and contrast (D-324; the feature review's retired homeowner):
// kept on this device only, like the lock-screen setting, because two
// people sharing a household need not share eyes. Applied to the root
// element before the app draws, so every screen scales with it.

export type TextSize = 'standard' | 'large' | 'largest';
export interface Display {
  text: TextSize;
  contrast: boolean;
}

const KEY = 'hw-display';
export const DEFAULT_DISPLAY: Display = { text: 'standard', contrast: false };

export function loadDisplay(): Display {
  try {
    const d = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Partial<Display> | null;
    const text: TextSize = d?.text === 'large' || d?.text === 'largest' ? d.text : 'standard';
    return { text, contrast: d?.contrast === true };
  } catch {
    return { ...DEFAULT_DISPLAY };
  }
}

export function applyDisplay(d: Display, root: HTMLElement = document.documentElement): void {
  if (d.text === 'standard') delete root.dataset.text;
  else root.dataset.text = d.text;
  if (d.contrast) root.dataset.contrast = 'high';
  else delete root.dataset.contrast;
}

export function saveDisplay(d: Display): void {
  applyDisplay(d);
  try {
    localStorage.setItem(KEY, JSON.stringify(d));
  } catch {
    /* private mode: it still applies until the page closes */
  }
}
