// The hosting address (D-220) is one build setting (review pass 2, P4):
// VITE_HOSTING_URL or HW_HOSTING_URL, the name the Rust core reads in
// crates/api/build.rs. If both are set they must agree, or the build stops
// (the same rule as build.rs).
export const PLACEHOLDER_HOSTING = 'https://hosting.housewright.example';

export function hostingUrl(env: Record<string, string | undefined>): string {
  const norm = (v: string | undefined) => (v ?? '').trim().replace(/\/+$/, '');
  const vite = norm(env.VITE_HOSTING_URL);
  const hw = norm(env.HW_HOSTING_URL);
  if (vite && hw && vite !== hw) {
    throw new Error(`VITE_HOSTING_URL (${vite}) and HW_HOSTING_URL (${hw}) differ: set one, or the same address in both (docs/GO-LIVE.md)`);
  }
  return vite || hw || PLACEHOLDER_HOSTING;
}
