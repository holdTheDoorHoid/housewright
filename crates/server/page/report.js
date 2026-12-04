// The report and job link page (Phase 12, D-180). Served by the household's
// own Housewright server at /l/; the link secret is the URL fragment, which
// the browser never sends anywhere. Everything the household or anyone
// else wrote is shown with textContent only: no HTML is ever built from
// text, so nothing in a message can run or change the page.
//
// Licensed AGPL-3.0-only.

import * as lc from './link-crypto.js';

const main = document.getElementById('main');
const API = new URL('../v1/', location.href).href;
const MAX_PHOTOS = 4;
const MAX_EDGE = 1600;
// The same limits as the server and the household (D-190): the page
// refuses before sending anything the household would not accept.
const MAX_PHOTO = 1_500_000;
const MAX_TOTAL = 2_400_000;
const MAX_WIRE = 3_300_000;

function el(tag, attrs = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'text') e.textContent = v;
    else if (v !== false && v !== null && v !== undefined) e.setAttribute(k, v === true ? '' : String(v));
  }
  for (const c of children) if (c) e.append(c);
  return e;
}

function clear() {
  main.replaceChildren();
}

function fail(title, text) {
  clear();
  main.append(el('h1', { text: title }), el('p', { text }));
}

function storeKey(link) {
  return 'hw-link-' + link.idHex;
}

function saved(link) {
  try {
    const v = JSON.parse(localStorage.getItem(storeKey(link)) || '[]');
    return Array.isArray(v) ? v.filter((x) => x && typeof x.id === 'string' && typeof x.r === 'string') : [];
  } catch {
    return [];
  }
}

// The newest manifest version this browser has seen for the link, so the
// server cannot quietly serve an older one (review CR-3).
function seenVersion(link) {
  try {
    const v = Number(localStorage.getItem(storeKey(link) + '-version'));
    return Number.isSafeInteger(v) && v > 0 ? v : null;
  } catch {
    return null;
  }
}

function noteVersion(link, version) {
  try {
    const seen = seenVersion(link);
    if (seen === null || version > seen) localStorage.setItem(storeKey(link) + '-version', String(version));
  } catch {
    /* private browsing: nothing kept */
  }
}

function save(link, list) {
  try {
    localStorage.setItem(storeKey(link), JSON.stringify(list.slice(-20)));
    return true;
  } catch {
    return false;
  }
}

/** A phone number as a tel: link, only digits and a leading +. */
function telHref(n) {
  const d = String(n).replace(/[^0-9+]/g, '').replace(/(?!^)\+/g, '');
  return d.length >= 3 && d.length <= 20 ? 'tel:' + d : null;
}

async function api(path, opts = {}) {
  const r = await fetch(API + path, { ...opts, cache: 'no-store', credentials: 'omit', referrerPolicy: 'no-referrer' });
  let body = null;
  try {
    body = await r.json();
  } catch {
    body = null;
  }
  return { status: r.status, body };
}

async function shrink(file) {
  const bmp = await createImageBitmap(file);
  const scale = Math.min(1, MAX_EDGE / Math.max(bmp.width, bmp.height));
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(bmp.width * scale));
  c.height = Math.max(1, Math.round(bmp.height * scale));
  c.getContext('2d').drawImage(bmp, 0, 0, c.width, c.height);
  bmp.close?.();
  // Drawing on a canvas and saving again keeps only the pixels: the
  // camera's details (including where it was taken) are left behind.
  for (const q of [0.8, 0.65, 0.5]) {
    const blob = await new Promise((done) => c.toBlob(done, 'image/jpeg', q));
    if (blob && (blob.size < 900_000 || q === 0.5)) return new Uint8Array(await blob.arrayBuffer());
  }
  throw new Error('photo');
}

function emergencyBox(m) {
  const box = el('section', { class: 'box emergency', 'aria-labelledby': 'em-h' });
  box.append(el('h2', { id: 'em-h', text: 'Is it an emergency?' }));
  const ul = el('ul');
  ul.append(
    el('li', { text: 'Smell gas: leave now. Do not switch lights or anything else on or off. From outside, call 911 and the gas company.' }),
    el('li', { text: 'Fire, smoke, or a carbon monoxide alarm: get everyone out and call 911.' }),
    el('li', { text: 'Flooding, no heat in freezing weather, no water, sparks or a burning smell: call now, then send the details below.' }),
  );
  box.append(ul);
  box.append(el('a', { class: 'call', href: 'tel:911', text: 'Call 911' }));
  for (const pair of Array.isArray(m.emergency) ? m.emergency : []) {
    if (!Array.isArray(pair) || pair.length !== 2) continue;
    const href = telHref(pair[1]);
    if (!href) continue;
    box.append(el('a', { class: 'call', href, text: `${String(pair[0])}: ${String(pair[1])}` }));
  }
  return box;
}

function radios(name, legend, options, checked) {
  const fs = el('fieldset');
  fs.append(el('legend', { text: legend }));
  for (const [value, label] of options) {
    const id = `${name}-${value}`;
    const input = el('input', { type: 'radio', name, value, id, checked: value === checked });
    const l = el('label', { class: 'choice', for: id });
    l.append(input, document.createTextNode(label));
    fs.append(l);
  }
  return fs;
}

function photoPicker() {
  const wrap = el('div');
  const id = 'photos';
  wrap.append(el('label', { for: id, text: `Photos (up to ${MAX_PHOTOS}, optional)` }));
  const input = el('input', { type: 'file', id, accept: 'image/*', multiple: true });
  const preview = el('div', { class: 'photos' });
  const note = el('p', { class: 'muted' });
  const state = { photos: [] };
  input.addEventListener('change', async () => {
    note.textContent = '';
    for (const f of Array.from(input.files || [])) {
      if (state.photos.length >= MAX_PHOTOS) {
        note.textContent = `Up to ${MAX_PHOTOS} photos.`;
        break;
      }
      try {
        const bytes = await shrink(f);
        if (bytes.length > MAX_PHOTO) throw new Error('photo');
        state.photos.push(bytes);
        const url = URL.createObjectURL(new Blob([bytes], { type: 'image/jpeg' }));
        preview.append(el('img', { src: url, alt: `Photo ${state.photos.length}` }));
      } catch {
        note.textContent = 'That photo could not be read. Try another one.';
      }
    }
    input.value = '';
  });
  wrap.append(input, preview, note);
  return { wrap, state };
}

async function send(link, m, fields) {
  const total = fields.photos.reduce((a, p) => a + p.length, 0);
  if (total > MAX_TOTAL) throw Object.assign(new Error('too big'), { user: 'The photos are too large together. Please send fewer.' });
  const rep = await lc.newReport(link);
  const submission = {
    v: 1,
    kind: m.kind,
    area: fields.area || null,
    urgency: fields.urgency || null,
    text: fields.text,
    name: fields.name || null,
    contact: fields.contact || null,
    contact_pref: fields.contact_pref || null,
    photos: fields.photos.map((p) => lc.b64std(p)),
    done: !!fields.done,
    reply: rep.r,
  };
  // Only when the page was opened from a sticker and the sender kept its
  // thing chosen (D-352): the opaque hint, which only the household can
  // turn back into the thing.
  if (fields.thing) submission.thing = fields.thing;
  const wire = await lc.sealSubmission(link, m.pk, rep.reportId, submission);
  if (wire.length > MAX_WIRE) {
    throw Object.assign(new Error('too big'), { user: 'The photos are too large together. Please send fewer.' });
  }
  const r = await api(`l/${link.idHex}/reports`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'hw-link-token': link.serverToken },
    body: JSON.stringify({ report_id: rep.reportIdHex, report_token_hash: rep.tokenHash, body: lc.b64u(wire) }),
  });
  if (r.status !== 201) {
    const msg = r.body?.error?.message;
    throw Object.assign(new Error('send'), {
      user:
        r.status === 410
          ? 'This link has been stopped or has expired. Please contact them another way.'
          : r.status === 429 && msg
            ? msg[0].toUpperCase() + msg.slice(1) + '.'
            : r.status === 413
              ? 'The photos are too large together. Please send fewer.'
              : r.status === 507
                ? 'They cannot take more reports through this link right now. Please contact them another way.'
                : 'It could not be sent. Check your connection and try again.',
    });
  }
  const list = saved(link);
  list.push({ id: rep.reportIdHex, r: rep.r, sent_ms: Date.now(), summary: (fields.text || 'Photos').slice(0, 80) });
  const kept = save(link, list);
  return kept;
}

async function showReplies(link, container) {
  const list = saved(link);
  container.replaceChildren();
  if (!list.length) return;
  container.append(el('h2', { text: link.kind === 'job' ? 'What you sent' : 'Your reports' }));
  for (const item of list.slice().reverse()) {
    const box = el('section', { class: 'box' });
    box.append(el('p', { class: 'muted', text: new Date(item.sent_ms).toLocaleString() }));
    box.append(el('p', { class: 'message', text: String(item.summary) }));
    const status = el('p', { class: 'status', text: 'Sent' });
    box.append(status);
    container.append(box);
    try {
      const rep = await lc.savedReport(link, item.id, item.r);
      const r = await api(`l/${link.idHex}/reports/${item.id}`, {
        headers: { 'hw-link-token': link.serverToken, 'hw-report-token': rep.token },
      });
      if (r.status !== 200 || !Array.isArray(r.body?.replies)) continue;
      const msgs = [];
      for (const x of r.body.replies) {
        try {
          msgs.push(await lc.openReply(link, rep, x.reply_id, lc.unb64u(x.body)));
        } catch {
          /* not for us, or changed on the way: left out */
        }
      }
      msgs.sort((a, b) => (a.at_ms || 0) - (b.at_ms || 0));
      const last = msgs.filter((x) => typeof x.status_label === 'string').pop();
      if (last) status.textContent = last.status_label;
      for (const x of msgs) {
        if (typeof x.text !== 'string' || !x.text.trim()) continue;
        const p = el('p', { class: 'message' });
        p.append(el('span', { class: 'muted', text: new Date(Number(x.at_ms) || 0).toLocaleDateString() + ': ' }));
        p.append(document.createTextNode(x.text.slice(0, 1000)));
        box.append(p);
      }
    } catch {
      /* offline: show what we have */
    }
  }
}

/** The thing a sticker's hint names in the manifest (D-352), or null. */
function stickerThing(m, hint) {
  if (!hint || !Array.isArray(m.things)) return null;
  const t = m.things.find((x) => x && typeof x.h === 'string' && x.h === hint && typeof x.name === 'string');
  return t ? { h: t.h, name: t.name.slice(0, 120), area: typeof t.area === 'string' ? t.area : null } : null;
}

function reportForm(link, m, replies, hint) {
  const form = el('form', { novalidate: true });
  form.append(el('h2', { text: 'Tell us what is wrong' }));
  const thing = stickerThing(m, hint);
  if (thing) {
    form.append(
      radios('about', 'What is it about?', [
        ['thing', thing.name],
        ['other', 'Something else'],
      ], 'thing'),
    );
  } else if (hint) {
    form.append(el('p', { class: 'muted', id: 'sticker-gone', text: 'This sticker is no longer linked to one thing. Tell us below what the problem is and where.' }));
  }
  const areas = (Array.isArray(m.areas) ? m.areas : []).map(String);
  if (areas.length) {
    form.append(el('label', { for: 'area', text: 'Where is it?' }));
    const sel = el('select', { id: 'area', name: 'area' });
    sel.append(el('option', { value: '', text: 'Choose a room or area' }));
    for (const a of [...areas, 'Other']) sel.append(el('option', { value: a, text: a }));
    if (thing && thing.area && areas.includes(thing.area)) sel.value = thing.area;
    form.append(sel);
  }
  form.append(el('label', { for: 'text', text: 'What is the problem?' }));
  form.append(el('textarea', { id: 'text', name: 'text', maxlength: 4000, required: true, 'aria-describedby': 'text-hint' }));
  form.append(el('p', { id: 'text-hint', class: 'muted', text: 'What you see, when it started, and anything you have tried.' }));
  form.append(
    radios('urgency', 'How soon does it need fixing?', [
      ['emergency', 'It is an emergency (I have called)'],
      ['soon', 'Soon, in the next few days'],
      ['whenever', 'Whenever is convenient'],
    ], 'soon'),
  );
  const pics = photoPicker();
  form.append(pics.wrap);
  form.append(el('label', { for: 'name', text: 'Your name (optional)' }), el('input', { type: 'text', id: 'name', maxlength: 120, autocomplete: 'name' }));
  form.append(el('label', { for: 'contact', text: 'Phone or email (optional)' }), el('input', { type: 'text', id: 'contact', maxlength: 200, autocomplete: 'tel' }));
  form.append(
    radios('pref', 'How should they reach you?', [
      ['text', 'Text message'],
      ['call', 'Phone call'],
      ['email', 'Email'],
      ['link_only', 'Just update this page'],
    ], 'link_only'),
  );
  const err = el('p', { role: 'alert' });
  const btn = el('button', { type: 'submit', text: 'Send' });
  form.append(err, btn);
  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    err.textContent = '';
    const text = form.querySelector('#text').value.trim();
    if (!text && !pics.state.photos.length) {
      err.textContent = 'Please describe the problem or add a photo.';
      return;
    }
    btn.disabled = true;
    btn.textContent = 'Sending…';
    try {
      const kept = await send(link, m, {
        area: form.querySelector('#area')?.value,
        urgency: form.querySelector('input[name=urgency]:checked')?.value,
        text,
        name: form.querySelector('#name').value.trim(),
        contact: form.querySelector('#contact').value.trim(),
        contact_pref: form.querySelector('input[name=pref]:checked')?.value,
        photos: pics.state.photos,
        thing: thing && form.querySelector('input[name=about]:checked')?.value === 'thing' ? thing.h : null,
      });
      form.replaceChildren(
        el('h2', { text: 'Sent. Thank you.' }),
        el('p', { text: `${m.title} has your report. Come back to this page to see updates.` }),
        kept ? null : el('p', { class: 'muted', text: 'This browser cannot keep a note of it, so updates will not show here.' }),
      );
      const again = el('button', { type: 'button', class: 'quiet', text: 'Report something else' });
      // Something else: the same form, without the sticker's thing.
      again.addEventListener('click', () => start(false));
      form.append(again);
      void showReplies(link, replies);
    } catch (e) {
      err.textContent = e.user || 'It could not be sent. Check your connection and try again.';
      btn.disabled = false;
      btn.textContent = 'Send';
    }
  });
  return form;
}

function jobView(m) {
  const j = m.job || {};
  const box = el('section', { class: 'box' });
  box.append(el('h2', { text: String(j.title || 'The job') }));
  if (j.place) box.append(el('p', { text: 'Where: ' + String(j.place) }));
  if (Array.isArray(j.steps) && j.steps.length) {
    const ol = el('ol');
    for (const s of j.steps) ol.append(el('li', { text: String(s) }));
    box.append(el('h3', { text: 'Steps' }), ol);
  }
  if (j.notes) box.append(el('h3', { text: 'Notes' }), el('p', { class: 'message', text: String(j.notes) }));
  if (Array.isArray(j.needs) && j.needs.length) {
    const ul = el('ul');
    for (const s of j.needs) ul.append(el('li', { text: String(s) }));
    box.append(el('h3', { text: 'You may need' }), ul);
  }
  if (Array.isArray(j.photos) && j.photos.length) {
    const ph = el('div', { class: 'photos' });
    j.photos.forEach((p, i) => {
      if (typeof p === 'string' && /^[A-Za-z0-9+/=]+$/.test(p)) ph.append(el('img', { src: 'data:image/jpeg;base64,' + p, alt: `Photo ${i + 1}` }));
    });
    box.append(ph);
  }
  return box;
}

function jobForm(link, m, replies) {
  const form = el('form', { novalidate: true });
  form.append(el('h2', { text: 'Send an update' }));
  form.append(el('label', { for: 'text', text: 'Notes for the household' }), el('textarea', { id: 'text', maxlength: 4000 }));
  const pics = photoPicker();
  form.append(pics.wrap);
  const doneId = 'done';
  const done = el('label', { class: 'choice', for: doneId });
  done.append(el('input', { type: 'checkbox', id: doneId }), document.createTextNode('The job is done'));
  form.append(done);
  form.append(el('label', { for: 'name', text: 'Your name' }), el('input', { type: 'text', id: 'name', maxlength: 120, autocomplete: 'name' }));
  const err = el('p', { role: 'alert' });
  const btn = el('button', { type: 'submit', text: 'Send update' });
  form.append(err, btn);
  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    err.textContent = '';
    const text = form.querySelector('#text').value.trim();
    const isDone = form.querySelector('#done').checked;
    if (!text && !pics.state.photos.length && !isDone) {
      err.textContent = 'Add a note or a photo, or tick "The job is done".';
      return;
    }
    btn.disabled = true;
    btn.textContent = 'Sending…';
    try {
      await send(link, m, { text, photos: pics.state.photos, done: isDone, name: form.querySelector('#name').value.trim() });
      form.replaceChildren(
        el('h2', { text: 'Sent. Thank you.' }),
        el('p', { text: isDone ? 'The household will confirm the job and see your notes.' : 'The household has your update.' }),
      );
      void showReplies(link, replies);
    } catch (e) {
      err.textContent = e.user || 'It could not be sent. Check your connection and try again.';
      btn.disabled = false;
      btn.textContent = 'Send update';
    }
  });
  return form;
}

async function start(useHint = true) {
  let token = location.hash.replace(/^#/, '');
  try {
    token = decodeURIComponent(token);
  } catch {
    /* a stray % in the link: use it as it is */
  }
  // A "Report a problem" sticker (D-352) adds a dot and an opaque hint
  // after the link. The hint names nothing by itself: the page only looks
  // it up in the household's signed manifest.
  let hint = null;
  const dot = token.indexOf('.');
  if (dot >= 0) {
    const h = token.slice(dot + 1).trim();
    token = token.slice(0, dot);
    if (/^[A-Za-z0-9_-]{1,32}$/.test(h)) hint = h;
  }
  const fromSticker = hint !== null;
  if (!useHint) hint = null;
  if (!token) {
    fail('This link is not complete', 'The part after the # is missing. Open the whole link you were given, or scan the code again.');
    return;
  }
  let link;
  try {
    link = await lc.openLink(token);
  } catch {
    // A link from a test version of the app, made before manifests were
    // signed, is exactly as long as the secret alone.
    if (/^[A-Za-z0-9_-]{43}$/.test(token.trim())) {
      fail('This link does not work', 'It was made by an earlier version of the app. Ask for a new one.');
    } else {
      fail('This link is not complete', 'Part of the link seems to be missing. Open the whole link you were given, or scan the code again.');
    }
    return;
  }
  let r;
  try {
    r = await api(`l/${link.idHex}`, { headers: { 'hw-link-token': link.serverToken } });
  } catch {
    fail('Could not connect', 'Check your internet connection and try again.');
    return;
  }
  if (r.status === 410) {
    fail(
      fromSticker ? 'This sticker no longer works' : 'This link is no longer active',
      fromSticker
        ? 'Its link has been stopped or has expired. Please contact them another way, and let them know the sticker needs replacing.'
        : 'It has been stopped or has expired. Please contact them another way.',
    );
    return;
  }
  if (r.status !== 200 || !r.body?.manifest) {
    fail('This link does not work', 'Check you have the whole link, or ask for a new one.');
    return;
  }
  // Nothing from the manifest is used unless it is signed by the key the
  // link names (lc.openManifest checks that before it returns anything).
  let m;
  let version;
  try {
    ({ manifest: m, version } = await lc.openManifest(link, lc.unb64u(r.body.manifest)));
  } catch {
    fail('This link does not work', 'Check you have the whole link, or ask for a new one.');
    return;
  }
  if (!m || typeof m !== 'object' || (m.kind !== 'report' && m.kind !== 'job') || typeof m.pk !== 'string') {
    fail('This link does not work', 'Check you have the whole link, or ask for a new one.');
    return;
  }
  if (lc.isRollback(seenVersion(link), version)) {
    fail(
      'This page is out of date',
      'The server sent an older copy of this page than this browser has already seen, so it is not shown. Try again later, or contact them another way.',
    );
    return;
  }
  noteVersion(link, version);
  link.kind = m.kind;
  clear();
  const title = String(m.title || '');
  document.title = (m.kind === 'job' ? 'Job: ' : 'Report a problem: ') + title;
  main.append(el('h1', { text: m.kind === 'job' ? title : `Report a problem at ${title}` }));
  if (m.note) main.append(el('p', { class: 'message', text: String(m.note) }));
  const replies = el('div', { id: 'replies' });
  if (m.kind === 'job') {
    main.append(jobView(m), jobForm(link, m, replies));
  } else {
    main.append(emergencyBox(m), reportForm(link, m, replies, hint));
  }
  main.append(replies);
  void showReplies(link, replies);
}

window.addEventListener('hashchange', () => start());
start();
