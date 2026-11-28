// Sends a tenant report to a link from Node, with the page's own
// cryptography (crates/server/page/link-crypto.js), for the emulator check.
//   node tests/emu-tenant.mjs '<link url with host reachable from here>' 'text'
import { readFileSync } from 'node:fs';
import * as lc from '../../crates/server/page/link-crypto.js';
const [url, text] = process.argv.slice(2);
const [base, token] = url.split('/l/#');
const link = await lc.openLink(token);
const v = await (await fetch(`${base}/v1/l/${link.idHex}`, { headers: { 'hw-link-token': link.serverToken } })).json();
const m = await lc.openManifest(link, lc.unb64u(v.manifest));
const rep = await lc.newReport(link);
const photo = readFileSync(new URL('./fixtures/rating-plate-synthetic.jpg', import.meta.url));
const wire = await lc.sealSubmission(link, m.pk, rep.reportId, {
  v: 1, kind: 'report', area: 'Kitchen', urgency: 'soon', text, name: 'Sam Tenant', photos: [lc.b64std(photo)], done: false, reply: rep.r,
});
const r = await fetch(`${base}/v1/l/${link.idHex}/reports`, {
  method: 'POST',
  headers: { 'hw-link-token': link.serverToken, 'content-type': 'application/json' },
  body: JSON.stringify({ report_id: rep.reportIdHex, report_token_hash: rep.tokenHash, body: lc.b64u(wire) }),
});
console.log(m.title, r.status);
