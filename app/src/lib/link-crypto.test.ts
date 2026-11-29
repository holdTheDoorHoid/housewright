// @vitest-environment node
// The tenant page's cryptography (crates/server/page/link-crypto.js) against
// vectors made by the Rust side (crates/crypto/tests/link_vectors.rs).
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import * as lc from '../../../crates/server/page/link-crypto.js';

const v = JSON.parse(readFileSync(new URL('../../../crates/crypto/tests/fixtures/link-vectors.json', import.meta.url), 'utf8'));

describe('link cryptography in the browser', () => {
  it('derives the same id and server token from the fragment', async () => {
    const l = await lc.openLink(v.token);
    expect(l.idHex).toBe(v.id_hex);
    expect(l.serverToken).toBe(v.server_token);
  });

  it('opens a manifest the household sealed', async () => {
    const l = await lc.openLink(v.token);
    expect(await lc.openManifest(l, lc.unb64u(v.manifest))).toEqual(JSON.parse(v.manifest_plain));
    const bad = lc.unb64u(v.manifest);
    bad[bad.length - 1] ^= 1;
    await expect(lc.openManifest(l, bad)).rejects.toThrow();
  });

  it('opens a submission sealed in Rust, and its own round trip', async () => {
    const l = await lc.openLink(v.token);
    const rid = lc.unhex(v.report_id);
    expect(await lc.openSubmissionForTest(l, v.jwk, rid, lc.unb64u(v.submission))).toEqual(JSON.parse(v.submission_plain));
    const mine = await lc.sealSubmission(l, v.pk, rid, { v: 1, kind: 'report', text: 'from js', reply: 'x' });
    expect(await lc.openSubmissionForTest(l, v.jwk, rid, mine)).toMatchObject({ text: 'from js' });
    // Padded to 4096-byte blocks before encryption.
    expect((mine.length - (4 + 65 + 12 + 32 + 16)) % 4096).toBe(0);
    // A tag made without the link secret is refused.
    const other = await lc.openLink(lc.b64u(new Uint8Array(32).fill(9)));
    const forged = await lc.sealSubmission(other, v.pk, rid, { v: 1 });
    await expect(lc.openSubmissionForTest(l, v.jwk, rid, forged)).rejects.toThrow();
  });

  it('reads replies with the report token from the reply secret', async () => {
    const l = await lc.openLink(v.token);
    const rep = await lc.savedReport(l, v.report_id, v.reply_secret);
    expect(rep.token).toBe(v.report_token);
    expect(rep.tokenHash).toBe(v.report_token_hash);
    expect(await lc.openReply(l, rep, v.reply_id, lc.unb64u(v.reply))).toEqual(JSON.parse(v.reply_plain));
  });
});
