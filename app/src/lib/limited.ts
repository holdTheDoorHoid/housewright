// Read a download with a size limit applied while reading (security review
// WE-5), so a hostile or broken server cannot make the page hold a huge
// answer in memory before the core's own size checks run. The numbers match
// the limits the core enforces (crates/recalls/src/feed.rs MAX_PAGE_BYTES,
// crates/core/src/appliances/bundle.rs MAX_COMPRESSED and MAX_MANIFEST).

/** A recall page (the core refuses more than 2 MiB). */
export const MAX_RECALL_PAGE = 2 * 1024 * 1024;
/** The appliance library file, compressed (the core refuses more than 2 MiB). */
export const MAX_LIBRARY_BUNDLE = 2 * 1024 * 1024;
/** The library's small manifest (the core refuses more than 4 KiB). */
export const MAX_LIBRARY_MANIFEST = 4096;
/** One sync answer (the native client stops at 64 MiB). */
export const MAX_SYNC_ANSWER = 64 * 1024 * 1024;

export class TooBig extends Error {
  constructor() {
    super('The answer was larger than expected, so it was not used.');
  }
}

export async function readLimited(res: Response, max: number): Promise<Uint8Array> {
  const declared = Number(res.headers.get('content-length'));
  if (Number.isFinite(declared) && declared > max) {
    await res.body?.cancel().catch(() => {});
    throw new TooBig();
  }
  if (!res.body) {
    const all = new Uint8Array(await res.arrayBuffer());
    if (all.length > max) throw new TooBig();
    return all;
  }
  const reader = res.body.getReader();
  const parts: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.length;
    if (total > max) {
      await reader.cancel().catch(() => {});
      throw new TooBig();
    }
    parts.push(value);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

export async function readLimitedText(res: Response, max: number): Promise<string> {
  return new TextDecoder().decode(await readLimited(res, max));
}
