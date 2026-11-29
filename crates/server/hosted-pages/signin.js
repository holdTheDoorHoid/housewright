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
    await post('../v1/account/signin/look', { token });
    // The number is on the device that asked, never in the e-mail or on
    // this page: typing it proves this sign-in is yours (D-225).
    say('Type the four-digit number your Housewright app is showing.');
    const form = document.createElement('form');
    const label = document.createElement('label');
    label.htmlFor = 'num';
    label.textContent = 'Number shown in the app';
    const input = document.createElement('input');
    input.id = 'num';
    input.inputMode = 'numeric';
    input.autocomplete = 'off';
    input.maxLength = 4;
    const yes = document.createElement('button');
    yes.type = 'submit';
    yes.textContent = 'Sign me in';
    const no = document.createElement('button');
    no.type = 'button';
    no.className = 'secondary';
    no.textContent = 'This was not me';
    const help = document.createElement('p');
    help.textContent = 'If no app of yours is showing a number, you did not ask to sign in: choose "This was not me" and the link stops working.';
    form.append(label, input, yes, no);
    const done = (text) => {
      form.remove();
      help.remove();
      say(text);
    };
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      yes.disabled = no.disabled = true;
      try {
        await post('../v1/account/signin/confirm', { token, match_number: input.value });
        done('Signed in. Go back to the Housewright app; it carries on by itself. You can close this page.');
      } catch (err) {
        say(err.message);
        yes.disabled = no.disabled = false;
      }
    });
    no.addEventListener('click', async () => {
      yes.disabled = no.disabled = true;
      try {
        await post('../v1/account/signin/cancel', { token });
      } catch {
        /* already gone */
      }
      done('Thank you. This link no longer works, and nobody was signed in.');
    });
    main.append(form, help);
  } catch (e) {
    say(e.message);
  }
}
start();
