// Drives the Android app's WebView for the Phase 9b emulator check (not
// part of the Playwright suite). The WebView's devtools socket is forwarded
// to 127.0.0.1:PORT with `~/Android/emu-adb forward`; this speaks the
// DevTools protocol directly (Playwright cannot attach to an Android
// WebView over a forwarded socket). The CPSC is answered from the recorded
// response, so the check is repeatable and nothing reaches the real site.
//
//   node tests/emu-9b.mjs <port> setup <quiet-end HH:MM>
//   node tests/emu-9b.mjs <port> recalls
//   node tests/emu-9b.mjs <port> goto '#/recalls'
import { readFileSync } from 'node:fs';

const [port, step, arg] = process.argv.slice(2);
const RECALLS = readFileSync(new URL('../../crates/core/tests/fixtures/cpsc/recalls-2026-10.json', import.meta.url));
const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const ws = new WebSocket(pages.find((p) => p.type === 'page').webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r, { once: true }));
let id = 0;
const waiting = new Map();
let cpscAnswered = 0;
ws.addEventListener('message', async (e) => {
  const m = JSON.parse(e.data);
  if (m.id && waiting.has(m.id)) {
    waiting.get(m.id)(m);
    waiting.delete(m.id);
  } else if (m.method === 'Fetch.requestPaused') {
    cpscAnswered++;
    await send('Fetch.fulfillRequest', {
      requestId: m.params.requestId,
      responseCode: 200,
      responseHeaders: [
        { name: 'content-type', value: 'application/json' },
        { name: 'access-control-allow-origin', value: '*' },
      ],
      body: RECALLS.toString('base64'),
    });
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
  const st = await api('status');
  if (!st.initialized) {
    await api('init', { property_name: 'Home', your_name: 'Alex', time_zone: 'America/New_York' });
  }
  await api('add_belonging', { name: 'Space heater', category: 'small_appliances', make: 'Dreo', model: 'DR-HSH015' });
  await api('add_belonging', { name: 'Bedroom space heater', category: 'small_appliances', make: 'Dreo' });
  // Quiet hours that end in a few minutes: the one notification is placed
  // at their end today (the default time, 9:00, falls inside them).
  await api('set_reminder_prefs', { prefs: { quiet_hours: { start: '09:00', end: arg }, maintenance_window: null } });
  await js(`location.hash = '#/'; location.reload(); true`);
  console.log('setup done');
}

if (step === 'recalls') {
  await send('Fetch.enable', { patterns: [{ urlPattern: 'https://www.saferproducts.gov/*' }] });
  await js(`location.hash = '#/recalls'; true`);
  await waitFor(`!!document.querySelector('[data-testid=recalls-on], [data-testid=recalls-check]')`);
  // Switch on in the screen (the same path a person takes), or Check now.
  await js(`(document.querySelector('[data-testid=recalls-on]') ?? document.querySelector('[data-testid=recalls-check]')).click(); true`);
  await waitFor(`document.querySelectorAll('[data-testid=recall-match]').length > 0 && document.querySelectorAll('[data-testid=recall-quiet]').length > 0`, 240_000);
  const counts = await js(`[document.querySelectorAll('[data-testid=recall-match]').length, document.querySelectorAll('[data-testid=recall-quiet]').length]`);
  // Re-plan, as the app does after a check (it also did by itself).
  const plan = await api('reminder_plan', {});
  const recalls = plan.filter((r) => r.task_id.startsWith('recall:'));
  console.log(JSON.stringify({ cpscAnswered, matches: counts[0], quiet: counts[1], planned: recalls.map((r) => ({ title: r.title, at: new Date(r.at_ms).toString() })) }));
  await js(`window.__TAURI_INTERNALS__.invoke('plugin:reminders|sync').then(() => true)`);
}

if (step === 'goto') {
  await js(`location.hash = ${JSON.stringify(arg)}; true`);
  console.log('at', arg);
}

ws.close();
