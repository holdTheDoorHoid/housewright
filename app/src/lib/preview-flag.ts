// The preview build (D-366, Owner): one build setting, VITE_PREVIEW or
// HW_PREVIEW, read by vite.config.ts at build time (the same pattern as
// hosting-url.ts). Only the interface uses it: the Rust core is the same in
// every build. If both are set they must agree, or the build stops.
export function previewBuild(env: Record<string, string | undefined>): boolean {
  const read = (name: string): boolean | null => {
    const v = (env[name] ?? '').trim().toLowerCase();
    if (v === '') return null;
    if (v === '1' || v === 'true' || v === 'yes') return true;
    if (v === '0' || v === 'false' || v === 'no') return false;
    throw new Error(`${name}=${env[name]} is not understood: use 1 or 0`);
  };
  const vite = read('VITE_PREVIEW');
  const hw = read('HW_PREVIEW');
  if (vite !== null && hw !== null && vite !== hw) {
    throw new Error('VITE_PREVIEW and HW_PREVIEW differ: set one, or the same value in both (docs/PREVIEW-RELEASE.md)');
  }
  return vite ?? hw ?? false;
}
