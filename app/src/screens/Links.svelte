<script lang="ts">
  // Report links for tenants and job links for contractors (Phase 12,
  // D-179 to D-182). A link opens a small page on the household's own sync
  // server; what is sent is encrypted in the sender's browser and only
  // household devices can read it.
  import { call, type LinkInfo, type LinkOptions } from '../lib/api';
  import { app, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { shortDate } from '../lib/format';

  let links = $state<LinkInfo[] | null>(null);
  let error = $state<string | null>(null);
  let tick = $state(0);
  let making = $state(false);
  let opts = $state<LinkOptions | null>(null);
  let propertyId = $state('');
  let unitId = $state('');
  let units = $state<{ id: string; name: string }[]>([]);
  let areas = $state<string[]>([]);
  let emergency = $state<[string, string][]>([]);
  let extraLabel = $state('');
  let extraPhone = $state('');
  let note = $state('');
  let days = $state(365);
  // Lasts while the tenant lives there (D-328).
  let untilMoveOut = $state(false);
  let made = $state<LinkInfo | null>(null);
  let checking = $state(false);
  // Why reports are not all coming in, when they are not (review Q1).
  let notice = $state<string | null>(null);

  $effect(() => {
    void app.tick;
    void tick;
    call('share_links')
      .then((l) => (links = l))
      .catch((e) => (error = errorText(e)));
    call('links_status')
      .then((s) => (notice = s.last_error))
      .catch(() => (notice = null));
  });

  async function start() {
    making = true;
    made = null;
    const props = await call('properties');
    propertyId = app.status?.property?.id ?? props[0]?.id ?? '';
    await loadOptions(props);
  }

  async function loadOptions(props?: Awaited<ReturnType<typeof call<'properties'>>>) {
    const all = props ?? (await call('properties'));
    units = all.find((p) => p.id === propertyId)?.units ?? [];
    try {
      opts = await call('link_options', { property_id: propertyId, unit_id: unitId || undefined });
      areas = opts.areas.slice();
      emergency = opts.emergency.filter((e) => e.from === 'Emergency contact').map((e) => [e.label, e.phone]);
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  function toggleEmergency(e: { label: string; phone: string }) {
    const i = emergency.findIndex(([l, p]) => l === e.label && p === e.phone);
    emergency = i >= 0 ? emergency.filter((_, j) => j !== i) : [...emergency, [e.label, e.phone]];
  }

  async function create(e: SubmitEvent) {
    e.preventDefault();
    const list: [string, string][] = [...emergency];
    if (extraLabel.trim() && extraPhone.trim()) list.push([extraLabel.trim(), extraPhone.trim()]);
    try {
      made = await call('create_report_link', {
        property_id: propertyId,
        unit_id: unitId || undefined,
        areas,
        emergency: list,
        note: note || undefined,
        days: untilMoveOut ? undefined : days,
        until_move_out: untilMoveOut || undefined,
      });
      making = false;
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function revoke(l: LinkInfo) {
    if (!confirm(`Stop "${l.label}"? The link and its code will stop working at once. Reports already sent are kept.`)) return;
    try {
      await call('revoke_link', { id: l.id });
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function extend(l: LinkInfo) {
    try {
      await call('extend_link', { id: l.id, days: l.kind === 'job' ? 30 : 365 });
      toast({ text: 'Extended.' });
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function copy(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      toast({ text: 'Link copied.' });
    } catch {
      toast({ text: 'Select the link and copy it.' });
    }
  }

  async function check() {
    checking = true;
    try {
      const r = await call('links_check');
      toast({
        text: r.error
          ? `Could not check: ${r.error}`
          : r.new_reports
            ? `${r.new_reports} new ${r.new_reports === 1 ? 'report' : 'reports'}.`
            : 'Nothing new.',
      });
      tick++;
    } finally {
      checking = false;
    }
  }
</script>

<section aria-labelledby="links-h">
  <p><a href="#/more">← More</a></p>
  <h1 id="links-h">Report and job links</h1>
  <p class="muted small">
    A report link lets a tenant tell you about a problem from any phone, with no app or account. A job link shows a
    contractor one task. What they send is encrypted on their phone; your sync server cannot read it. Stop a link
    at any time.
  </p>
  <p class="row">
    <button class="primary" onclick={start} data-testid="new-report-link">New report link</button>
    <button class="quiet" onclick={check} disabled={checking}>Check for new reports</button>
    <a href="#/reports">Problem reports</a>
  </p>

  {#if notice}
    <p class="card notice small" data-testid="links-notice">{notice}</p>
  {/if}

  {#if made?.url}
    <div class="card made" data-testid="link-made">
      <h2>Your link is ready</h2>
      <p class="small">Give this to your tenant: print the code or send the link. Anyone with it can send you a report, so share it only with them.</p>
      {#if made.qr_svg}<div class="qr" aria-label="QR code for the link">{@html made.qr_svg}</div>{/if}
      <p class="url"><code data-testid="link-url">{made.url}</code></p>
      <p><button onclick={() => made?.url && copy(made.url)}>Copy link</button></p>
    </div>
  {/if}

  {#if making}
    <form class="card" onsubmit={create}>
      <h2>New report link</h2>
      {#if opts && !opts.sync_ready}
        <p role="alert">Links live on your own sync server. Set up sync first in Settings, Sync and devices.</p>
      {/if}
      <label for="l-prop">Property</label>
      <select id="l-prop" bind:value={propertyId} onchange={() => loadOptions()}>
        {#each app.status?.properties ?? [] as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
      {#if units.length}
        <label for="l-unit">Unit</label>
        <select id="l-unit" bind:value={unitId} onchange={() => loadOptions()}>
          <option value="">The whole property</option>
          {#each units as u (u.id)}<option value={u.id}>{u.name}</option>{/each}
        </select>
      {/if}
      {#if opts}
        <fieldset>
          <legend>Rooms and areas they can choose</legend>
          {#each opts.areas as a (a)}
            <label class="check inline"><input type="checkbox" value={a} bind:group={areas} /> {a}</label>
          {/each}
        </fieldset>
        <fieldset>
          <legend>Who to call in an emergency</legend>
          <p class="small muted">Shown first on the page, under "Smell gas? Flooding? No heat?". 911 is always there.</p>
          {#each opts.emergency as e (e.label + e.phone)}
            <label class="check inline">
              <input type="checkbox" checked={emergency.some(([l, p]) => l === e.label && p === e.phone)} onchange={() => toggleEmergency(e)} />
              {e.label}: {e.phone} <span class="muted small">({e.from})</span>
            </label>
          {/each}
          <div class="row">
            <input aria-label="Name for another number" placeholder="Landlord, any time" bind:value={extraLabel} />
            <input aria-label="Phone number" placeholder="215-555-0123" bind:value={extraPhone} inputmode="tel" data-testid="extra-phone" />
          </div>
        </fieldset>
        <label for="l-note">A line for your tenant (optional)</label>
        <input id="l-note" bind:value={note} placeholder="We answer within a day." maxlength="500" />
        <label class="check inline">
          <input type="checkbox" bind:checked={untilMoveOut} data-testid="until-move-out" />
          Works until they move out
        </label>
        {#if untilMoveOut}
          <p class="small muted">
            Your devices renew it each year while you use Housewright. It stops by itself on the day of a move-out
            inspection for {unitId ? 'this unit' : 'this property'}, or whenever you press Stop. Anyone who has the
            link can use it until then, so stop it if it gets out.
          </p>
        {:else}
          <label for="l-days">Works for</label>
          <select id="l-days" bind:value={days}>
            <option value={90}>3 months</option>
            <option value={180}>6 months</option>
            <option value={365}>1 year</option>
          </select>
        {/if}
        <p class="row">
          <button class="primary" type="submit" disabled={!opts.sync_ready}>Make the link</button>
          <button class="quiet" type="button" onclick={() => (making = false)}>Cancel</button>
        </p>
      {/if}
    </form>
  {/if}

  {#if error}
    <p role="alert">{error}</p>
  {:else if links}
    <ul class="stack plain" data-testid="links">
      {#each links as l (l.id)}
        <li class="card">
          <strong>{l.label}</strong>
          <p class="small muted">
            {l.kind === 'job' ? `Job: ${l.task_title ?? ''}` : 'Report link'} · {l.property_name}{l.unit_name ? `, ${l.unit_name}` : ''}
            · {l.active
              ? l.until_move_out
                ? 'works until move-out'
                : `works until ${shortDate(l.expires.slice(0, 10))}`
              : l.revoked_at
                ? 'stopped'
                : 'expired'}
            · {l.reports} {l.reports === 1 ? 'report' : 'reports'}
          </p>
          {#if l.needs_remaking && !l.revoked_at}
            <p class="small notice" data-testid="needs-remaking">
              This link was made by an earlier test version of the app and no longer opens: the page now checks that
              what it shows really came from you, and this link cannot prove it. Stop it and make a new one, then give
              the new link or code to {l.kind === 'job' ? 'the contractor' : 'your tenant'}.
            </p>
          {/if}
          {#if l.stop_on_server === 'pending'}
            <p class="small notice" data-testid="stop-pending">
              Stopped here, not yet on the server. Until the server hears, the link still opens there; this device
              tells it at the next check, and so does any other device in your household.
            </p>
          {:else if l.stop_on_server === 'other_server'}
            <p class="small notice" data-testid="stop-other-server">
              Stopped here, not on the server. This link lives on {l.server}, which this household no longer syncs
              with, so the app cannot stop it there. It keeps working there until it expires; ask whoever runs that
              server to remove it, or tell the tenant it is no longer used.
            </p>
          {/if}
          {#if l.active && l.url}
            <details>
              <summary>Show the link and code</summary>
              {#if l.qr_svg}<div class="qr">{@html l.qr_svg}</div>{/if}
              <p class="url"><code>{l.url}</code></p>
              <button onclick={() => l.url && copy(l.url)}>Copy link</button>
            </details>
            <p class="row small">
              <button class="quiet" onclick={() => extend(l)}>Extend</button>
              <button class="quiet" onclick={() => revoke(l)} data-testid="revoke-link">Stop this link</button>
            </p>
          {/if}
          {#if l.active && l.needs_remaking}
            <p class="row small">
              <button class="quiet" onclick={() => revoke(l)} data-testid="revoke-link">Stop this link</button>
            </p>
          {/if}
        </li>
      {:else}
        <li class="muted">No links yet.</li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .inline {
    display: flex;
    gap: 0.4rem;
    font-weight: 450;
    margin: 0.3rem 0;
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 1rem 0 0;
  }
  legend {
    font-weight: 550;
  }
  .notice {
    border-left: 4px solid var(--attention);
  }
  .qr {
    max-width: 14rem;
    background: #fff;
    padding: 0.5rem;
    border-radius: 8px;
  }
  .url code {
    word-break: break-all;
  }
</style>
