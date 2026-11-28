// Drives the Android app's WebView for the tools-and-supplies emulator
// check (not part of the Playwright suite), like emu-9b.mjs: the WebView's
// devtools socket is forwarded to 127.0.0.1:PORT with
// `~/Android/emu-adb forward`.
//
//   node tests/emu-supplies.mjs <port> setup <HH:MM>   (reminder time, New York)
//   node tests/emu-supplies.mjs <port> goto '#/shopping'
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
  const st = await api('status');
  if (!st.initialized) {
    await api('init', { property_name: 'Home', your_name: 'Alex', time_zone: 'America/New_York' });
  }
  const added = await api('add_from_template', {
    template: 'hvac-air-filter',
    name: 'Hall furnace filter',
    values: { filter_size: '16x25x1' },
  });
  const task = added.tasks.find((t) => t.title === 'Check and replace the furnace filter');
  await api('set_active', { id: task.id, active: true });
  // Recorded, then run out: the reminder says "you're out".
  await api('save_supply', { name: 'Filters 16x25x1', types: ['furnace-filter'], attr: '16x25x1', count: 0, location: 'hall closet' });
  await api('save_supply', { name: 'WD-40 Specialist Silicone', types: ['silicone-lubricant'], location: 'garage shelf' });
  // The maintenance window starts in a couple of minutes: today's due
  // reminder is placed then.
  const [h, m] = arg.split(':').map(Number);
  const end = `${String((h + 1) % 24).padStart(2, '0')}:${String(m).padStart(2, '0')}`;
  await api('set_reminder_prefs', { prefs: { quiet_hours: null, maintenance_window: { days: [], start: arg, end } } });
  const plan = await api('reminder_plan', {});
  const mine = plan.find((r) => r.task_id === task.id);
  console.log(JSON.stringify({ task: task.id, reminder: mine && { at: new Date(mine.at_ms).toString(), title: mine.title, body: mine.body } }));
  await js(`window.__TAURI_INTERNALS__.invoke('plugin:reminders|sync').then((r) => JSON.stringify(r))`).then((r) => console.log('scheduled', r));
}

if (step === 'goto') {
  await js(`location.hash = ${JSON.stringify(arg)}; true`);
  console.log('at', arg);
}

ws.close();
