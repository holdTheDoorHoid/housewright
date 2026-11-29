// The page a sign-in e-mail opens (D-197). The token is in the address's
// fragment, so it never reaches a server log; the page asks before
// confirming, so a mail scanner that opens links signs nobody in.
const main = document.getElementById('main');
const status = document.getElementById('status');
const token = new URLSearchParams(location.hash.slice(1)).get('t') || '';
history.replaceState(null, '', location.pathname);

function say(text) {
  status.textContent = text;
}

async function post(path, body) {
  const r = await fetch(new URL(path, location.href), {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j?.error?.message || 'Something went wrong. Ask the app for a new link.');
  return j;
}

async function start() {
  if (!token) {
    say('This link is incomplete. Ask the app for a new one, or type the code from the e-mail into the app.');
    return;
  }
  try {
    const { match_number } = await post('../v1/account/signin/look', { token });
    say('Your device should be showing this number:');
    const n = document.createElement('p');
    n.className = 'number';
    n.textContent = match_number;
    const q = document.createElement('p');
    q.textContent = 'Only sign in if it matches the number on your device. If you did not ask to sign in, close this page; nothing happens.';
    const yes = document.createElement('button');
    yes.textContent = 'Yes, sign me in';
    const no = document.createElement('button');
    no.textContent = 'No, this was not me';
    no.className = 'secondary';
    yes.addEventListener('click', async () => {
      yes.disabled = no.disabled = true;
      try {
        await post('../v1/account/signin/confirm', { token });
        n.remove();
        q.remove();
        yes.remove();
        no.remove();
        say('Signed in. Go back to the Housewright app; it carries on by itself. You can close this page.');
      } catch (e) {
        say(e.message);
      }
    });
    no.addEventListener('click', () => {
      n.remove();
      q.remove();
      yes.remove();
      no.remove();
      say('Nothing was done. The link stops working in 15 minutes.');
    });
    main.append(n, q, yes, no);
  } catch (e) {
    say(e.message);
  }
}
start();
