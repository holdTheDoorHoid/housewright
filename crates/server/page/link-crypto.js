// Housewright report and job links: the browser's half of the design in
// crates/crypto/src/link.rs (keep the two in step; docs/SECURITY.md,
// "Report and job links"). Only Web Crypto is used: SHA-256, HMAC, HKDF,
// ECDH and ECDSA on P-256 and AES-256-GCM. Nothing here is home-made cryptography;
// it only puts those calls together the same way the Rust side does.
//
// Licensed AGPL-3.0-only.

const subtle = globalThis.crypto.subtle;
const te = new TextEncoder();
const td = new TextDecoder();

export function b64u(bytes) {
  let s = '';
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function unb64u(str) {
  if (!/^[A-Za-z0-9_-]*$/.test(str)) throw new Error('bad base64');
  const s = str.replace(/-/g, '+').replace(/_/g, '/');
  const bin = atob(s + '='.repeat((4 - (s.length % 4)) % 4));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function b64std(bytes) {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) {
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(s);
}

export function hex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export function unhex(s) {
  if (!/^([0-9a-f]{2})*$/.test(s)) throw new Error('bad hex');
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(i * 2, i * 2 + 2), 16);
  return out;
}

function concat(...parts) {
  const n = parts.reduce((a, p) => a + p.length, 0);
  const out = new Uint8Array(n);
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

function u32be(n) {
  return new Uint8Array([(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);
}

/** u32be(len(label)) ‖ label ‖ u32be(len(p1)) ‖ p1 ‖ … */
export function transcript(label, parts) {
  const l = te.encode(label);
  const chunks = [u32be(l.length), l];
  for (const p of parts) chunks.push(u32be(p.length), p);
  return concat(...chunks);
}

export async function sha256(data) {
  return new Uint8Array(await subtle.digest('SHA-256', data));
}

async function hkdf(ikm, salt, info) {
  const k = await subtle.importKey('raw', ikm, 'HKDF', false, ['deriveBits']);
  return new Uint8Array(await subtle.deriveBits({ name: 'HKDF', hash: 'SHA-256', salt, info }, k, 256));
}

async function hmac(key, data) {
  const k = await subtle.importKey('raw', key, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return new Uint8Array(await subtle.sign('HMAC', k, data));
}

async function gcm(key, usage) {
  return subtle.importKey('raw', key, { name: 'AES-GCM' }, false, [usage]);
}

async function gcmSeal(key, nonce, data, aad) {
  const k = await gcm(key, 'encrypt');
  return new Uint8Array(await subtle.encrypt({ name: 'AES-GCM', iv: nonce, additionalData: aad }, k, data));
}

async function gcmOpen(key, nonce, ct, aad) {
  const k = await gcm(key, 'decrypt');
  return new Uint8Array(await subtle.decrypt({ name: 'AES-GCM', iv: nonce, additionalData: aad }, k, ct));
}

function random(n) {
  return globalThis.crypto.getRandomValues(new Uint8Array(n));
}

function magic(bytes, m) {
  const want = te.encode(m);
  if (bytes.length < 4 || want.some((b, i) => bytes[i] !== b)) throw new Error('not a ' + m + ' message');
  return bytes.subarray(4);
}

/** Everything derived from the URL fragment: the link secret (32 bytes)
 * and the fingerprint of the household's manifest signing key (16 bytes). */
export async function openLink(fragment) {
  const b = unb64u(fragment.trim());
  if (b.length !== 48) throw new Error('bad link');
  const s = b.slice(0, 32);
  const id = (await sha256(transcript('housewright/v1/link/id', [s]))).slice(0, 16);
  const k = (label) => hkdf(s, id, te.encode(label));
  return {
    id,
    idHex: hex(id),
    serverToken: b64u(await k('housewright/v1/link/server-token')),
    contentKey: await k('housewright/v1/link/content'),
    authKey: await k('housewright/v1/link/auth'),
    fingerprint: b.slice(32),
  };
}

// Half the P-256 group order, rounded down. A signature whose s is above
// it is the "high-s" twin of a valid one; the household never makes those
// and both sides refuse them, so every manifest has one signature.
const HALF_ORDER = unhex('7fffffff800000007fffffffffffffffde737d56d38bcf4279dce5617e3192a8');

function lowS(sig) {
  for (let i = 0; i < 32; i++) {
    if (sig[32 + i] !== HALF_ORDER[i]) return sig[32 + i] < HALF_ORDER[i];
  }
  return true;
}

function equal(a, b) {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a[i] ^ b[i];
  return d === 0;
}

/**
 * Open a link's manifest. In this order: decrypt it with the link secret
 * (which every holder of the link has, so this proves nothing about who
 * made it); check that the signing key inside is the one whose fingerprint
 * is in the link; check the household's signature over the link id, the
 * version and the content. Nothing in it is used before all three pass.
 * Returns { version, manifest }; whether the version is new enough is the
 * caller's to check (isRollback).
 */
export async function openManifest(link, wire) {
  const rest = magic(wire, 'HWM2');
  if (rest.length < 12 + 16) throw new Error('bad manifest');
  const aad = transcript('housewright/v2/link/manifest', [link.id]);
  const inner = await gcmOpen(link.contentKey, rest.subarray(0, 12), rest.subarray(12), aad);
  if (inner.length < 65 + 8 + 64) throw new Error('bad manifest');
  const vk = inner.subarray(0, 65);
  const ver = inner.subarray(65, 73);
  const sig = inner.subarray(73, 137);
  const json = inner.subarray(137);
  if (vk[0] !== 4) throw new Error('bad manifest key');
  const fp = (await sha256(transcript('housewright/v1/link/manifest-key', [vk]))).slice(0, 16);
  if (!equal(fp, link.fingerprint)) throw new Error('not the household\'s manifest');
  if (!lowS(sig)) throw new Error('bad signature');
  const key = await subtle.importKey('raw', vk, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
  const msg = transcript('housewright/v1/link/manifest-sig', [link.id, ver, json]);
  if (!(await subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, sig, msg))) throw new Error('bad signature');
  const version = new DataView(ver.buffer, ver.byteOffset, 8).getBigUint64(0);
  if (version > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error('bad version');
  return { version: Number(version), manifest: JSON.parse(td.decode(json)) };
}

/** Whether a manifest's version is older than the newest this browser has
 * seen for the link (`seen` is null when it has seen none). */
export function isRollback(seen, version) {
  return typeof seen === 'number' && version < seen;
}

/** For tests only: encrypt any inner bytes under the link secret, which is
 * all a hostile link holder can do. */
export async function sealManifestLayerForTest(link, inner) {
  const nonce = random(12);
  const aad = transcript('housewright/v2/link/manifest', [link.id]);
  return concat(te.encode('HWM2'), nonce, await gcmSeal(link.contentKey, nonce, inner, aad));
}

function pad(data, block) {
  const total = Math.ceil((data.length + 4) / block) * block;
  const out = new Uint8Array(total);
  out.set(u32be(data.length), 0);
  out.set(data, 4);
  return out;
}

async function submitKey(z, linkId, reportId, ePub, pk) {
  return hkdf(z, linkId, transcript('housewright/v1/link/submit', [reportId, ePub, pk]));
}

/** Encrypt a submission to the link's public key (base64url, from the manifest). */
export async function sealSubmission(link, pkB64u, reportId, obj) {
  const pk = unb64u(pkB64u);
  if (pk.length !== 65) throw new Error('bad link key');
  const pkKey = await subtle.importKey('raw', pk, { name: 'ECDH', namedCurve: 'P-256' }, false, []);
  const e = await subtle.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, true, ['deriveBits']);
  const ePub = new Uint8Array(await subtle.exportKey('raw', e.publicKey));
  const z = new Uint8Array(await subtle.deriveBits({ name: 'ECDH', public: pkKey }, e.privateKey, 256));
  const k = await submitKey(z, link.id, reportId, ePub, pk);
  const nonce = random(12);
  const aad = transcript('housewright/v1/link/submission', [link.id, reportId, ePub]);
  const ct = await gcmSeal(k, nonce, pad(te.encode(JSON.stringify(obj)), 4096), aad);
  const tag = await hmac(link.authKey, transcript('housewright/v1/link/submission-tag', [link.id, reportId, ePub, nonce, ct]));
  return concat(te.encode('HWS1'), ePub, nonce, tag, ct);
}

/** For tests only: what a household device does, with the private key as a JWK. */
export async function openSubmissionForTest(link, jwk, reportId, wire) {
  const rest = magic(wire, 'HWS1');
  const ePub = rest.subarray(0, 65);
  const nonce = rest.subarray(65, 77);
  const tag = rest.subarray(77, 109);
  const ct = rest.subarray(109);
  const want = await hmac(link.authKey, transcript('housewright/v1/link/submission-tag', [link.id, reportId, ePub, nonce, ct]));
  if (want.some((b, i) => b !== tag[i])) throw new Error('bad tag');
  const priv = await subtle.importKey('jwk', jwk, { name: 'ECDH', namedCurve: 'P-256' }, false, ['deriveBits']);
  const eKey = await subtle.importKey('raw', ePub, { name: 'ECDH', namedCurve: 'P-256' }, false, []);
  const z = new Uint8Array(await subtle.deriveBits({ name: 'ECDH', public: eKey }, priv, 256));
  const pk = concat(new Uint8Array([4]), unb64u(jwk.x), unb64u(jwk.y));
  const k = await submitKey(z, link.id, reportId, ePub, pk);
  const aad = transcript('housewright/v1/link/submission', [link.id, reportId, ePub]);
  const padded = await gcmOpen(k, nonce, ct, aad);
  const len = (padded[0] << 24) | (padded[1] << 16) | (padded[2] << 8) | padded[3];
  return JSON.parse(td.decode(padded.subarray(4, 4 + len)));
}

async function replyKeys(link, reportId, r) {
  const salt = concat(link.id, reportId);
  const k = (label) => hkdf(r, salt, te.encode(label));
  const token = await k('housewright/v1/link/report-token');
  return {
    token: b64u(token),
    tokenHash: b64u(await sha256(token)),
    replyKey: await k('housewright/v1/link/reply'),
  };
}

/** A fresh report: its id, reply secret and tokens. */
export async function newReport(link) {
  const reportId = random(16);
  const r = random(32);
  const keys = await replyKeys(link, reportId, r);
  return { reportId, reportIdHex: hex(reportId), r: b64u(r), ...keys };
}

/** A report saved earlier on this phone. */
export async function savedReport(link, reportIdHex, rB64u) {
  const reportId = unhex(reportIdHex);
  const r = unb64u(rB64u);
  const keys = await replyKeys(link, reportId, r);
  return { reportId, reportIdHex, r: rB64u, ...keys };
}

export async function openReply(link, report, replyIdHex, wire) {
  const rest = magic(wire, 'HWR1');
  const aad = transcript('housewright/v1/link/reply', [link.id, report.reportId, unhex(replyIdHex)]);
  const pt = await gcmOpen(report.replyKey, rest.subarray(0, 12), rest.subarray(12), aad);
  return JSON.parse(td.decode(pt));
}
