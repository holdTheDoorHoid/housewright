<script lang="ts">
  // The paid extras (Phase 11, D-16, D-198, D-214): each is off until an
  // owner reads its screen of exactly what it shares and switches it on.
  // Turning one off deletes what was shared. Allowances are shown plainly;
  // going over never costs anything (D-200).
  import { call, currentBackend, type Disclosure, type ExtraName, type ExtrasStatus } from '../lib/api';
  import { errorText } from '../lib/actions';
  import { pushSupported, subscribePush, unsubscribePush } from '../lib/push';
  import { dayText } from '../lib/hosting';
  import { toast } from '../lib/state.svelte';

  let ex = $state<ExtrasStatus | null>(null);
  let error = $state<string | null>(null);
  let reading = $state<Disclosure | null>(null);
  let busy = $state(false);
  // Adding an address.
  let adding = $state<'email' | 'sms' | null>(null);
  let address = $state('');
  let titles = $state(false);
  let pending = $state<{ id: string; channel: string } | null>(null);
  let code = $state('');
  let pushTitles = $state(false);
  const android = currentBackend()?.kind === 'tauri';

  async function load() {
    try {
      ex = await call('extras_status');
    } catch (e) {
      error = errorText(e);
    }
  }
  load();

  const isOn = (e: ExtraName) => ex?.on.includes(e) ?? false;
  const channelOf: Record<string, 'email' | 'sms' | 'push'> = {
    email_reminders: 'email',
    text_reminders: 'sms',
    push_reminders: 'push',
  };

  async function switchOn(d: Disclosure) {
    busy = true;
    try {
      ex = await call('extras_set', { extra: d.extra, on: true, disclosure: ex?.disclosure_version });
      reading = null;
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function switchOff(d: Disclosure) {
    if (!confirm(`Turn off ${d.title.toLowerCase()}? ${d.off}`)) return;
    try {
      ex = await call('extras_set', { extra: d.extra, on: false });
      if (d.extra === 'push_reminders') await unsubscribePush().catch(() => {});
      toast({ text: `${d.title} is off. What was shared for it is deleted.` }, 5000);
    } catch (e) {
      error = errorText(e);
    }
  }

  async function addAddress(e: SubmitEvent) {
    e.preventDefault();
    if (!adding) return;
    busy = true;
    error = null;
    try {
      const r = await call('extras_add_destination', { channel: adding, address, include_title: titles });
      pending = r.needs_code ? { id: r.id, channel: adding } : null;
      adding = null;
      address = '';
      await load();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function verify(e: SubmitEvent) {
    e.preventDefault();
    if (!pending) return;
    try {
      ex = await call('extras_verify', { id: pending.id, code });
      pending = null;
      code = '';
      toast({ text: 'Confirmed. Your reminders will go there too.' }, 4000);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function addPush() {
    if (!ex?.push_key) return;
    busy = true;
    error = null;
    try {
      const sub = await subscribePush(ex.push_key);
      await call('extras_add_destination', { channel: 'push', push: sub, include_title: pushTitles });
      await load();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string, channel: string) {
    try {
      ex = await call('extras_remove', { id });
      if (channel === 'push') await unsubscribePush().catch(() => {});
    } catch (err) {
      error = errorText(err);
    }
  }
</script>

<section aria-labelledby="ex-h">
  <p><a href="#/sync">‹ Sync and devices</a></p>
  <h1 id="ex-h">Extras</h1>
  {#if error}<p role="alert">{error}</p>{/if}

  {#if !ex}
    <p class="muted">Loading…</p>
  {:else if !ex.hosted}
    <p>Extras come with Housewright hosting: reminders by e-mail, push or text, and AI label reading. Everything else in the app is free and works without them.</p>
    <p><a class="button" href="#/sync">Set up hosting</a></p>
  {:else if reading}
    <!-- The disclosure screen (D-214): exactly what is shared. -->
    <div class="card" data-testid="disclosure">
      <h2>{reading.title}</h2>
      <p>{reading.summary}</p>
      <h3>What is sent to Housewright's server</h3>
      <ul>{#each reading.shared as s (s)}<li>{s}</li>{/each}</ul>
      <h3>What is never sent</h3>
      <ul>{#each reading.not_shared as s (s)}<li>{s}</li>{/each}</ul>
      <h3>Who else handles it</h3>
      <ul>{#each reading.processors as s (s)}<li>{s}</li>{/each}</ul>
      {#if reading.allowance}<p class="small">{reading.allowance}</p>{/if}
      <p class="small muted">{reading.off}</p>
      <p class="row">
        <button class="primary" onclick={() => reading && switchOn(reading)} disabled={busy}>Switch on</button>
        <button class="quiet" onclick={() => (reading = null)}>Not now</button>
      </p>
    </div>
  {:else}
    {#if ex.state && !['trial', 'active', 'past_due'].includes(ex.state)}
      <p class="pill attention">Hosting is paused, so extras are paused too. Your phone's own reminders keep working.</p>
    {/if}
    <p class="small muted">Each extra is off until switched on, and shares only what its screen lists. Your devices keep reminding you either way.</p>
    {#each ex.disclosures as d (d.extra)}
      <div class="card" data-testid="extra-{d.extra}">
        <h2>{d.title} <span class="pill">{isOn(d.extra) ? 'On' : 'Off'}</span></h2>
        <p class="small">{d.summary}</p>
        {#if d.extra === 'text_reminders' && ex.usage}
          <p class="small muted" data-testid="texts-usage">
            Texts this month: {ex.usage.texts_used} of {ex.usage.texts_cap}{#if ex.usage.texts_topup_left > 0}, plus {ex.usage.texts_topup_left} extra{/if}. Resets on {dayText(ex.usage.resets_ms)}.
            {#if ex.usage.texts_fell_back} This month's texts ran out, so some reminders went by e-mail or push instead.{/if}
          </p>
        {/if}
        {#if d.extra === 'ai_labels' && ex.usage}
          <p class="small muted" data-testid="labels-usage">Label readings this month: {ex.usage.labels_used} of {ex.usage.labels_cap}{#if ex.usage.labels_topup_left > 0}, plus {ex.usage.labels_topup_left} extra{/if}.</p>
        {/if}
        {#if isOn(d.extra)}
          {#if channelOf[d.extra]}
            {@const ch = channelOf[d.extra]}
            {@const mine = ex.destinations.filter((x) => x.channel === ch)}
            {#if mine.length}
              <ul class="dests">
                {#each mine as x (x.id)}
                  <li>
                    <span>{x.shown}{x.include_title ? ', with titles' : ', without titles'}{#if !x.verified} <span class="pill attention">needs its code</span>{/if}</span>
                    <button class="quiet" onclick={() => remove(x.id, x.channel)}>Remove</button>
                  </li>
                {/each}
              </ul>
            {/if}
            {#if ch === 'push'}
              {#if android}
                <p class="small muted">This phone already reminds you itself. Push is for the web app in a browser.</p>
              {:else if !pushSupported()}
                <p class="small muted">This browser cannot receive push messages.</p>
              {:else if !mine.length}
                <fieldset>
                  <legend class="small">What the notification says</legend>
                  <label class="check"><input type="radio" name="pt" value={false} bind:group={pushTitles} /> “You have something due” (nothing else is sent)</label>
                  <label class="check"><input type="radio" name="pt" value={true} bind:group={pushTitles} /> The task's title</label>
                </fieldset>
                <button onclick={addPush} disabled={busy}>Use push in this browser</button>
              {/if}
            {:else if pending?.channel === ch}
              <form onsubmit={verify}>
                <label for="vc-{ch}">The code we just sent there</label>
                <input id="vc-{ch}" bind:value={code} inputmode="numeric" autocomplete="one-time-code" />
                <button type="submit">Confirm</button>
              </form>
            {:else if adding === ch}
              <form onsubmit={addAddress}>
                <label for="addr-{ch}">{ch === 'email' ? 'E-mail address' : 'US mobile number'}</label>
                <input id="addr-{ch}" bind:value={address} type={ch === 'email' ? 'email' : 'tel'} required />
                <label class="check"><input type="checkbox" bind:checked={titles} /> Include task titles (otherwise it just says something is due)</label>
                <p class="row">
                  <button class="primary" type="submit" disabled={busy}>Send a code</button>
                  <button class="quiet" type="button" onclick={() => (adding = null)}>Cancel</button>
                </p>
              </form>
            {:else}
              <button onclick={() => { adding = ch === 'sms' ? 'sms' : 'email'; titles = false; }}>Add {ch === 'email' ? 'an address' : 'a number'}</button>
            {/if}
          {/if}
          {#if ex.owner}
            <p><button class="quiet" onclick={() => switchOff(d)}>Turn off for the household</button></p>
          {/if}
        {:else if (d.extra === 'text_reminders' || d.extra === 'ai_labels') && !ex.paid}
          <p class="small muted" data-testid="paid-only">Comes with a paid plan. The free trial has e-mail and push reminders.</p>
        {:else if ex.owner}
          <button onclick={() => (reading = d)}>What it shares, and switch on…</button>
        {:else}
          <p class="small muted">An owner of the household can switch this on.</p>
        {/if}
      </div>
    {/each}
  {/if}
</section>

<style>
  .card {
    margin-top: 1rem;
  }
  .dests {
    list-style: none;
    padding: 0;
  }
  .dests li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
  }
  .check {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    min-height: var(--tap);
  }
  .check input {
    width: 1.4rem;
    min-height: 1.4rem;
  }
  fieldset {
    border: 0;
    padding: 0;
  }
</style>
