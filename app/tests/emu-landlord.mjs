// Drives the Android app's WebView for the Phase 12 emulator check (not
// part of the Playwright suite), like emu-supplies.mjs: the WebView's
// devtools socket is forwarded to 127.0.0.1:PORT with
// `~/Android/emu-adb forward`.
//
//   node tests/emu-landlord.mjs <port> setup <server> <token>  (two properties, sync, a report link)
//   node tests/emu-landlord.mjs <port> check                    (fetch reports)
//   node tests/emu-landlord.mjs <port> goto '#/reports'
const [port, step, arg] = process.argv.slice(2);
const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const ws = new WebSocket(pages.find((p) => p.type === 'page').webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r, { once: true }));
let id = 0;
const waiting = new Map();
ws.addEventListener('message', async (e) => {
  const m = JSON.parse(e.data);
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  }
});
function send(method, params = {}) {
  const n = ++id;
  ws.send(JSON.stringify({ id: n, method, params }));
  return new Promise((r) => waiting.set(n, r));
}
async function js(expr) {
  const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails).slice(0, 500));
  return r.result?.result?.value;
}
const api = (cmd, args = {}) =>
  js(`window.__TAURI_INTERNALS__.invoke('api', { cmd: ${JSON.stringify(cmd)}, args: ${JSON.stringify(args)} })`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(expr, ms = 120_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await js(expr)) return;
    await sleep(500);
  }
  throw new Error(`timed out waiting for ${expr}`);
}


if (step === 'setup') {
  const [server, token] = [arg, process.argv[5]];
  const st = await api('status');
  if (!st.initialized) await api('init', { property_name: '12 Oak Street', your_name: 'Ana', time_zone: 'America/New_York' });
  await api('add_from_template', { template: 'smoke-alarm', new_room: 'Kitchen' });
  const props = await api('properties');
  if (props.length < 2) await api('add_property', { name: '40 Elm Avenue' });
  await api('add_from_template', { template: 'water-heater', new_room: 'Basement' });
  const s = await api('sync_status');
  if (!s.enabled) {
    await api('sync_setup', { server, device_name: 'Emulator', registration_token: token });
    await api('sync_confirm_recovery');
  }
  const p = (await api('properties'))[0];
  const link = await api('create_report_link', { property_id: p.id, areas: ['Kitchen'], emergency: [['Ana, any time', '215-555-0123']] });
  await api('set_current_property', { id: null });
  console.log(link.url);
}
if (step === 'check') {
  console.log(JSON.stringify(await api('links_check')));
  console.log(JSON.stringify((await api('reports', {})).map((r) => [r.id, r.text, r.photos, r.status])));
}
if (step === 'goto') {
  await js(`location.hash = ${JSON.stringify(arg)}`);
  await sleep(1500);
}
ws.close();
