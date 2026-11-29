// Types for link-crypto.js, for the app's tests (the page itself is plain
// JavaScript and does not use this file).
export interface Link {
  id: Uint8Array;
  idHex: string;
  serverToken: string;
  contentKey: Uint8Array;
  authKey: Uint8Array;
  fingerprint: Uint8Array;
}
export interface Report {
  reportId: Uint8Array;
  reportIdHex: string;
  r: string;
  token: string;
  tokenHash: string;
  replyKey: Uint8Array;
}
export function b64u(bytes: Uint8Array): string;
export function unb64u(s: string): Uint8Array;
export function b64std(bytes: Uint8Array): string;
export function hex(bytes: Uint8Array): string;
export function unhex(s: string): Uint8Array;
export function transcript(label: string, parts: Uint8Array[]): Uint8Array;
export function openLink(fragment: string): Promise<Link>;
export function openManifest(link: Link, wire: Uint8Array): Promise<{ version: number; manifest: unknown }>;
export function isRollback(seen: number | null, version: number): boolean;
export function sealManifestLayerForTest(link: Link, inner: Uint8Array): Promise<Uint8Array>;
export function sealSubmission(link: Link, pk: string, reportId: Uint8Array, obj: unknown): Promise<Uint8Array>;
export function openSubmissionForTest(link: Link, jwk: JsonWebKey, reportId: Uint8Array, wire: Uint8Array): Promise<unknown>;
export function newReport(link: Link): Promise<Report>;
export function savedReport(link: Link, reportIdHex: string, r: string): Promise<Report>;
export function openReply(link: Link, report: Report, replyIdHex: string, wire: Uint8Array): Promise<unknown>;
