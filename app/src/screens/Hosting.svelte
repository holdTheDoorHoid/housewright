<script lang="ts">
  // Housewright hosting (Phase 11, D-195 to D-220): sign up or sign in by
  // e-mail (no password), the trial and plan, storage, billing, the full
  // download and deleting the account. Cancelling is one tap and one
  // confirmation, the same effort as signing up (D-218). No countdowns,
  // no nagging: the plan is shown here, and a banner appears only when
  // something needs doing (D-199).
  import { ownSiteProblem } from '../lib/origin';
  import { onDestroy } from 'svelte';
  import { call, type HostingInfo, type HostingStatus, type RecoveryKeyOut } from '../lib/api';
  import { errorText } from '../lib/actions';
  import { saveFile } from '../lib/files';
  import { openExternal } from '../lib/links';
  import { DEFAULT_HOSTING, PLAN_WORDS, dayText, storageText } from '../lib/hosting';
  import { toast } from '../lib/state.svelte';

  let {
    isOwner,
    syncOn,
    deviceName,
    onkey,
    onsyncchanged = () => {},
  }: {
    isOwner: boolean;
    /** Sync is already on (with hosting or another server). */
    syncOn: boolean;
    deviceName: string;
    /** The trial started: show the recovery key (once). */
    onkey: (r: RecoveryKeyOut) => void;
    /** Sync was turned off here (the account and its server copy were deleted). */
    onsyncchanged?: () => void;
  } = $props();

  let hs = $state<HostingStatus | null>(null);
  let info = $state<HostingInfo | null>(null);
  let server = $state(DEFAULT_HOSTING);
  let email = $state('');
  let code = $state('');
  let matchNumber = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let confirmingCancel = $state(false);
  let deleting = $state(false);
  let deleteEmail = $state('');
  let blocks = $state(0);
  let poll: ReturnType<typeof setInterval> | null = null;

  async function load() {
    try {
      hs = await call('hosting_status');
      if (hs.server) server = hs.server;
      blocks = hs.plan?.blocks ?? 0;
      info = (await call('hosting_info', { server }).catch(() => null))?.info ?? null;
    } catch (e) {
      error = errorText(e);
    }
  }
  load();
  onDestroy(stopPoll);

  function stopPoll() {
    if (poll) clearInterval(poll);
    poll = null;
  }

  async function start(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = ownSiteProblem(server);
    if (error) {
      busy = false;
      return;
    }
    try {
      const r = await call('hosting_signin_start', { server, email });
      matchNumber = r.match_number;
      info = (await call('hosting_info', { server }).catch(() => null))?.info ?? info;
      stopPoll();
      poll = setInterval(check, 2000);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function check(withCode?: string) {
    try {
      const r = await call('hosting_signin_poll', withCode ? { code: withCode } : {});
      if (r.state === 'done') {
        stopPoll();
        matchNumber = null;
        code = '';
        await load();
      } else if (r.state === 'expired') {
        stopPoll();
        matchNumber = null;
        error = 'That sign-in expired. Ask for a new link.';
      }
    } catch (err) {
      if (withCode) error = errorText(err);
    }
  }

  async function begin() {
    busy = true;
    error = null;
    try {
      const r = await call('hosting_start', { device_name: deviceName });
      onkey(r);
      await load();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function open(cmd: 'hosting_portal' | 'hosting_download') {
    try {
      const r = await call(cmd);
      await openExternal(r.url);
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function checkout(plan: 'month' | 'year' | 'texts' | 'labels') {
    try {
      const r = await call('hosting_checkout', { plan });
      await openExternal(r.url);
      toast({ text: 'The payment page opened. Come back here when it is done; the plan updates by itself.' }, 6000);
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function cancel() {
    busy = true;
    try {
      hs = await call('hosting_cancel');
      confirmingCancel = false;
      toast({ text: 'Cancelled. Nothing more will be charged.' }, 5000);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function resume() {
    try {
      hs = await call('hosting_resume');
    } catch (err) {
      error = errorText(err);
    }
  }

  async function saveBlocks() {
    try {
      hs = await call('hosting_blocks', { blocks });
      toast({ text: 'Saved. The payment service confirms the change in a moment.' }, 5000);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function backup() {
    const day = new Date().toISOString().slice(0, 10);
    try {
      await saveFile('full_backup', undefined, `housewright-backup-${day}.zip`, 'application/zip');
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function deleteAccount(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      hs = await call('hosting_delete_account', { email: deleteEmail });
      deleting = false;
      onsyncchanged();
      toast({ text: 'Your account and the server copy are deleted. Everything is still on this device.' }, 6000);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  // Review pass 2, P6: an older genuine page pauses links on this server
  // only; the person can trust it again, after a confirmation.
  async function trustAgain() {
    const pc = hs?.page_check;
    if (
      !pc ||
      !confirm(
        `This server now serves tenant page release ${pc.served_release}, but this device has already seen release ${pc.seen_release} from it. ` +
          'Trusting it again lets new links use the older page. Housewright support will never ask you to do this. ' +
          'Only continue if you restored this server yourself, or know its releases were renumbered.',
      )
    )
      return;
    busy = true;
    try {
      const page_check = await call('hosting_page_trust_again', {});
      if (hs) hs = { ...hs, page_check };
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function signout() {
    hs = await call('hosting_signout').catch(() => hs);
  }

  const price = (id: string) => info?.prices.find((p) => p.id === id)?.label ?? '';
  const plan = $derived(hs?.plan ?? hs?.account?.plan ?? null);
  const usedPct = $derived(plan && plan.quota_bytes > 0 ? Math.min(100, Math.round((plan.used_bytes / plan.quota_bytes) * 100)) : 0);
</script>

{#if !(hs && syncOn && !hs.hosted && !hs.signed_in)}
<div class="card hosting" data-testid="hosting">
  <h2>Housewright hosting</h2>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !hs}
    <p class="muted small">Loading…</p>
  {:else if !hs.available}
    <p class="small">This version of the app cannot reach Housewright hosting.</p>
  {:else if hs.hosted || (hs.signed_in && hs.account?.household_ready)}
    {#if hs.banner}<p class="pill attention" role="status" data-testid="hosting-banner">{hs.banner}</p>{/if}
    {#if plan}
      <p data-testid="plan-state"><strong>{PLAN_WORDS[plan.state] ?? plan.state}</strong>
        {#if plan.state === 'trial' && plan.trial_ends_ms} until {dayText(plan.trial_ends_ms)}. Nothing is charged.{/if}
        {#if plan.state === 'active' && plan.period}, paid by the {plan.period}.{/if}
        {#if plan.ends_ms} Ends on {dayText(plan.ends_ms)} (cancelled).{/if}
        {#if plan.state === 'read_only' && plan.delete_at_ms} The server copy is kept until {dayText(plan.delete_at_ms)}.{/if}
      </p>
      <p class="small">Storage: {storageText(plan.used_bytes)} of {storageText(plan.quota_bytes)}</p>
      <div class="bar" role="progressbar" aria-valuenow={usedPct} aria-valuemin="0" aria-valuemax="100" aria-label="Storage used"><span style:width="{usedPct}%"></span></div>
    {/if}
    {#if hs.page_check?.rolled_back}
      <div class="card inner" role="status" data-testid="page-rolled-back">
        <p class="small">
          The tenant page on this server is a genuine release, but older than one this device has already seen
          from it. New report and job links are paused; links you already gave out keep working.
        </p>
        <p class="small muted" data-testid="page-releases">
          This server serves release {hs.page_check.served_release}; this device has seen release {hs.page_check.seen_release}.
          If you restored this server yourself, you can trust its page again. Housewright support will never ask you to do this.
        </p>
        <button onclick={trustAgain} disabled={busy}>Trust this server's page again</button>
      </div>
    {:else if hs.page_check}
      <p class="small muted" data-testid="page-check">
        {hs.page_check.matches
          ? "The tenant page this server serves matches the published release, so report and job links are offered."
          : `The tenant page this server serves does not match the published release (${hs.page_check.differing.join(", ")}). New report and job links are paused.`}
      </p>
    {/if}
    {#if hs.signed_in}
      <p class="small muted">Signed in as {hs.email}. <button class="quiet" onclick={signout}>Sign out</button></p>
      {#if plan && ['trial', 'read_only', 'deleted', 'none'].includes(plan.state)}
        <p class="row">
          <button class="primary" onclick={() => checkout('month')}>{price('month') || 'Monthly'}</button>
          <button onclick={() => checkout('year')}>{price('year') || 'Yearly'}</button>
        </p>
        <p class="muted small">Per household: everyone in your home and all your devices. {info?.paid_gb ?? 25} GB of storage.</p>
      {:else if plan}
        <p class="row">
          <button onclick={() => open('hosting_portal')}>Manage billing</button>
          {#if plan.ends_ms}
            <button onclick={resume}>Keep my plan</button>
          {:else if !confirmingCancel}
            <button onclick={() => (confirmingCancel = true)}>Cancel plan</button>
          {/if}
        </p>
        {#if confirmingCancel}
          <div class="card inner">
            <p>Cancel Housewright hosting? It keeps working until the end of the period you paid for. After that your devices keep everything and keep working; the server copy is read-only for {info?.read_only_days ?? 60} days, then deleted.</p>
            <p class="row">
              <button class="primary" onclick={cancel} disabled={busy}>Cancel my plan</button>
              <button class="quiet" onclick={() => (confirmingCancel = false)}>Keep it</button>
            </p>
          </div>
        {/if}
        <details>
          <summary>More storage</summary>
          <p class="small">{price('block')}. You have {plan.blocks} extra.</p>
          <label for="blocks">Extra blocks of {info?.block_gb ?? 50} GB</label>
          <input id="blocks" type="number" min="0" max="20" bind:value={blocks} />
          <button onclick={saveBlocks}>Save</button>
        </details>
      {/if}
    {:else}
      <p class="small muted">Billing is managed from the device that signed up. To manage it here, sign in with the same e-mail address.</p>
    {/if}
    <h3>Download everything</h3>
    <p class="small muted">Your devices already hold everything. You can also keep copies yourself, at any time.</p>
    <p class="row">
      <button onclick={backup}>A readable backup from this device</button>
      <button onclick={() => open('hosting_download')}>The server's encrypted copy</button>
    </p>
    <p class="muted small">The encrypted copy can be loaded into your own server (SELF-HOSTING.md, "Moving from Housewright hosting").</p>
    {#if hs.signed_in}
      <h3>Delete the account</h3>
      {#if !deleting}
        <p><button class="quiet" onclick={() => (deleting = true)}>Delete my hosting account…</button></p>
      {:else}
        <form onsubmit={deleteAccount}>
          <p class="small">This deletes the account, the server's encrypted copy and anything shared with extras, now, and cancels the plan. Your devices keep everything. It cannot be undone.</p>
          <label for="del-email">Type {hs.email} to confirm</label>
          <input id="del-email" bind:value={deleteEmail} autocomplete="off" />
          <p class="row">
            <button class="primary" type="submit" disabled={busy}>Delete it</button>
            <button class="quiet" type="button" onclick={() => (deleting = false)}>Keep it</button>
          </p>
        </form>
      {/if}
    {/if}
  {:else if hs.signed_in}
    <p class="small">Signed in as {hs.email}.</p>
    {#if hs.account?.plan.state === 'deleted'}
      <p class="small">This account's free trial was used. Choose a plan to start again.</p>
      <p class="row">
        <button class="primary" onclick={() => checkout('month')}>{price('month') || 'Monthly'}</button>
        <button onclick={() => checkout('year')}>{price('year') || 'Yearly'}</button>
      </p>
    {/if}
    {#if syncOn}
      <p class="small muted">This device syncs with another server. To move to hosting, stop syncing here first; nothing on the device is lost.</p>
    {:else if !isOwner}
      <p class="muted small">Only the household's owner can set up hosting.</p>
    {:else}
      <p class="small">Start the free trial: {info?.trial_days ?? 30} days, no card, up to {info?.trial_gb ?? 2} GB. Everything is encrypted on this device before it is sent.</p>
      <button class="primary wide" onclick={begin} disabled={busy}>{busy ? 'Setting up…' : 'Start the free trial'}</button>
    {/if}
    <p><button class="quiet" onclick={signout}>Sign out</button></p>
  {:else if matchNumber}
    <p>We sent a sign-in link to <strong>{email}</strong>. Open it on any device, and type this number on the page it opens:</p>
    <p class="match" data-testid="match-number">{matchNumber}</p>
    <p class="small muted">The number is only here, never in the e-mail: typing it proves the sign-in is yours. Or type the code from the e-mail.</p>
    <p class="small muted">If no new e-mail arrives, use the link or code from an earlier one from us (each works for 15 minutes), or try again in an hour.</p>
    <form onsubmit={(e) => { e.preventDefault(); check(code); }}>
      <label for="code">Code from the e-mail</label>
      <input id="code" bind:value={code} autocomplete="one-time-code" />
      <button type="submit">Sign in</button>
    </form>
    <p><button class="quiet" onclick={() => { stopPoll(); matchNumber = null; }}>Use another address</button></p>
  {:else}
    <p class="small">
      Sync without running a server. {price('month') ? `${price('month')} or ${price('year')} per household` : 'Paid per household'},
      with a free {info?.trial_days ?? 30}-day trial (no card). Your home's records are encrypted on your devices: our server
      stores them but cannot read them.
    </p>
    <form onsubmit={start}>
      <label for="hemail">Your e-mail address</label>
      <input id="hemail" type="email" bind:value={email} autocomplete="email" required />
      <p class="muted small">No password: we e-mail you a link. The address is used only to sign you in and for messages about your plan.</p>
      <details>
        <summary>Hosting address</summary>
        <label for="hsrv">Address</label>
        <input id="hsrv" bind:value={server} inputmode="url" />
      </details>
      <button class="primary wide" type="submit" disabled={busy}>{busy ? 'Sending…' : 'Send me a sign-in link'}</button>
    </form>
  {/if}
  {#if info}
    <p class="muted small legal">
      {info.seller}
      {#if info.privacy_url} · <a href={info.privacy_url} onclick={(e) => { e.preventDefault(); void openExternal(info!.privacy_url).catch(() => {}); }}>Privacy</a>{/if}
      {#if info.terms_url} · <a href={info.terms_url} onclick={(e) => { e.preventDefault(); void openExternal(info!.terms_url).catch(() => {}); }}>Terms</a>{/if}
    </p>
  {/if}
</div>
{/if}

<style>
  .match {
    font-size: 2rem;
    font-weight: 700;
    letter-spacing: 0.3rem;
    text-align: center;
  }
  .bar {
    height: 0.5rem;
    background: var(--surface-2);
    border-radius: 4px;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .inner {
    background: var(--surface-2);
  }
  h3 {
    margin-top: 1.2rem;
  }
  summary {
    min-height: var(--tap);
    display: flex;
    align-items: center;
    cursor: pointer;
    color: var(--accent);
  }
</style>
