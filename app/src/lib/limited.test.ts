import { describe, it, expect } from 'vitest';
import { readLimited, readLimitedText, TooBig } from './limited';

function streamOf(chunks: Uint8Array[], onPull?: () => void) {
  let i = 0;
  return new ReadableStream<Uint8Array>({
    pull(c) {
      onPull?.();
      if (i < chunks.length) c.enqueue(chunks[i++]);
      else c.close();
    },
  });
}

describe('readLimited', () => {
  it('reads an answer within the limit', async () => {
    const res = new Response(streamOf([new Uint8Array([104, 105]), new Uint8Array([33])]));
    expect(await readLimitedText(res, 10)).toBe('hi!');
  });
  it('refuses from Content-Length without reading the body', async () => {
    let pulls = 0;
    const res = new Response(streamOf([new Uint8Array(5)], () => pulls++), { headers: { 'content-length': '999999' } });
    await expect(readLimited(res, 100)).rejects.toBeInstanceOf(TooBig);
    expect(pulls).toBe(0);
  });
  it('stops reading as soon as the limit is passed, even with no Content-Length', async () => {
    let pulls = 0;
    const chunks = Array.from({ length: 1000 }, () => new Uint8Array(1000));
    const res = new Response(streamOf(chunks, () => pulls++));
    await expect(readLimited(res, 2500)).rejects.toBeInstanceOf(TooBig);
    expect(pulls).toBeLessThan(10);
  });
  it('allows exactly the limit', async () => {
    expect((await readLimited(new Response(new Uint8Array(100)), 100)).length).toBe(100);
  });
});
