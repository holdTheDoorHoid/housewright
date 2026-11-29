// @vitest-environment node
// The tenant page's cryptography (crates/server/page/link-crypto.js) against
// vectors made by the Rust side (crates/crypto/tests/link_vectors.rs).
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import * as lc from '../../../crates/server/page/link-crypto.js';

const v = JSON.parse(readFileSync(new URL('../../../crates/crypto/tests/fixtures/link-vectors.json', import.meta.url), 'utf8'));

describe('link cryptography in the browser', () => {
  it('derives the same id and server token from the fragment', async () => {
    const l = await lc.openLink(v.fragment);
    expect(l.idHex).toBe(v.id_hex);
    expect(l.serverToken).toBe(v.server_token);
    // The bare secret, without the signing key's fingerprint, is not a link.
    await expect(lc.openLink(v.token)).rejects.toThrow();
  });

  it('opens a manifest the household signed and sealed', async () => {
    const l = await lc.openLink(v.fragment);
    const got = await lc.openManifest(l, lc.unb64u(v.manifest));
    expect(got.version).toBe(v.manifest_version);
    expect(got.manifest).toEqual(JSON.parse(v.manifest_plain));
    expect((await lc.openManifest(l, lc.unb64u(v.manifest_newer))).version).toBe(v.manifest_version + 1);
    const bad = lc.unb64u(v.manifest);
    bad[bad.length - 1] ^= 1;
    await expect(lc.openManifest(l, bad)).rejects.toThrow();
  });

  // Review CR-2: the server plus anyone holding the link can encrypt a
  // manifest; only the household can sign one.
  it('refuses manifests signed by another key, altered after signing, or with a high-s signature', async () => {
    const l = await lc.openLink(v.fragment);
    await expect(lc.openManifest(l, lc.unb64u(v.forged_other_key))).rejects.toThrow();
    await expect(lc.openManifest(l, lc.unb64u(v.forged_altered_pk))).rejects.toThrow();
    await expect(lc.openManifest(l, lc.unb64u(v.forged_high_s))).rejects.toThrow();
  });

  it('refuses a manifest made in the browser with the link secret and a fresh key', async () => {
    const l = await lc.openLink(v.fragment);
    const kp = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const vk = new Uint8Array(await crypto.subtle.exportKey('raw', kp.publicKey));
    const json = new TextEncoder().encode(v.manifest_plain);
    const ver = new Uint8Array(8);
    new DataView(ver.buffer).setBigUint64(0, BigInt(v.manifest_version + 1));
    const msg = lc.transcript('housewright/v1/link/manifest-sig', [l.id, ver, json]);
    const sig = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, kp.privateKey, new Uint8Array(msg)));
    const inner = new Uint8Array([...vk, ...ver, ...sig, ...json]);
    const forged = await lc.sealManifestLayerForTest(l, inner);
    await expect(lc.openManifest(l, forged)).rejects.toThrow();
    // The same bytes with the household's key bytes in front: the signature fails.
    const lied = new Uint8Array([...lc.unb64u(v.signing_public), ...ver, ...sig, ...json]);
    await expect(lc.openManifest(l, await lc.sealManifestLayerForTest(l, lied))).rejects.toThrow();
  });

  // Review CR-3: a genuine older manifest opens, and the page refuses it by
  // its version.
  it('reports the version so the page can refuse an older manifest', async () => {
    const l = await lc.openLink(v.fragment);
    const older = await lc.openManifest(l, lc.unb64u(v.forged_lower_version));
    expect(older.version).toBe(v.manifest_version - 1);
    expect(lc.isRollback(v.manifest_version, older.version)).toBe(true);
    expect(lc.isRollback(v.manifest_version, v.manifest_version)).toBe(false);
    expect(lc.isRollback(null, older.version)).toBe(false);
  });

  it('opens a submission sealed in Rust, and its own round trip', async () => {
    const l = await lc.openLink(v.fragment);
    const rid = lc.unhex(v.report_id);
    expect(await lc.openSubmissionForTest(l, v.jwk, rid, lc.unb64u(v.submission))).toEqual(JSON.parse(v.submission_plain));
    const mine = await lc.sealSubmission(l, v.pk, rid, { v: 1, kind: 'report', text: 'from js', reply: 'x' });
    expect(await lc.openSubmissionForTest(l, v.jwk, rid, mine)).toMatchObject({ text: 'from js' });
    // Padded to 4096-byte blocks before encryption.
    expect((mine.length - (4 + 65 + 12 + 32 + 16)) % 4096).toBe(0);
    // A tag made without the link secret is refused.
    const other = await lc.openLink(lc.b64u(new Uint8Array(48).fill(9)));
    const forged = await lc.sealSubmission(other, v.pk, rid, { v: 1 });
    await expect(lc.openSubmissionForTest(l, v.jwk, rid, forged)).rejects.toThrow();
  });

  it('reads replies with the report token from the reply secret', async () => {
    const l = await lc.openLink(v.fragment);
    const rep = await lc.savedReport(l, v.report_id, v.reply_secret);
    expect(rep.token).toBe(v.report_token);
    expect(rep.tokenHash).toBe(v.report_token_hash);
    expect(await lc.openReply(l, rep, v.reply_id, lc.unb64u(v.reply))).toEqual(JSON.parse(v.reply_plain));
  });
});
