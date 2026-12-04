<script lang="ts">
  // Problem reports from tenants and updates from contractors (Phase 12).
  // Calm: urgent ones first, no red counts.
  import { call, type ReportRow } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { when } from '../lib/format';

  let rows = $state<ReportRow[] | null>(null);
  let error = $state<string | null>(null);
  let openOnly = $state(true);
  let checking = $state(false);
  let notice = $state<string | null>(null);
  // Filter by unit (D-326), offered when reports name more than one place.
  let unitFilter = $state('');
  const units = $derived.by(() => {
    const seen = new Map<string, string>();
    for (const r of rows ?? []) if (r.unit_id && r.unit_name) seen.set(r.unit_id, r.unit_name);
    return [...seen].map(([id, name]) => ({ id, name })).sort((a, b) => a.name.localeCompare(b.name));
  });
  const shown = $derived(
    (rows ?? []).filter((r) => (!unitFilter ? true : unitFilter === 'shared' ? !r.unit_id : r.unit_id === unitFilter)),
  );

  $effect(() => {
    void app.tick;
    call('reports', { open_only: openOnly })
      .then((r) => (rows = r))
      .catch((e) => (error = errorText(e)));
    call('links_status')
      .then((s) => (notice = s.last_error))
      .catch(() => (notice = null));
  });

  async function check() {
    checking = true;
    try {
      const r = await call('links_check');
      if (r.error) toast({ text: `Could not check: ${r.error}` });
      else toast({ text: r.new_reports ? `${r.new_reports} new.` : 'Nothing new.' });
      refresh();
    } finally {
      checking = false;
    }
  }

  const urgencyText = { emergency: 'Said it is an emergency', soon: 'Soon', whenever: 'Whenever convenient' };
</script>

<section aria-labelledby="rep-h">
  <p><a href="#/more">← More</a></p>
  <h1 id="rep-h">Problem reports</h1>
  <p class="row">
    <button class="quiet" onclick={check} disabled={checking} data-testid="check-reports">Check for new reports</button>
    <label class="check inline"><input type="checkbox" bind:checked={openOnly} /> Only open ones</label>
    {#if units.length}
      <label class="visually-hidden" for="rep-unit">Unit</label>
      <select id="rep-unit" bind:value={unitFilter} data-testid="reports-unit">
        <option value="">Every unit</option>
        {#each units as u (u.id)}<option value={u.id}>{u.name}</option>{/each}
        <option value="shared">Shared or whole building</option>
      </select>
    {/if}
    <a href="#/links">Report and job links</a>
  </p>
  {#if notice}
    <p class="card notice small" data-testid="reports-notice">{notice}</p>
  {/if}
  {#if error}
    <p role="alert">{error}</p>
  {:else if !rows}
    <p class="muted">Loading…</p>
  {:else}
    <ul class="stack plain" data-testid="reports">
      {#each shown as r (r.id)}
        <li>
          <a class="card row-link" href={`#/report/${r.id}`} class:urgent={r.urgency === 'emergency' && r.status !== 'done'}>
            <span class="small muted">
              {#if r.unit_name}<strong data-testid="report-unit">{r.unit_name}</strong> ·{/if}
              {r.kind === 'job' ? `Job update from ${r.link_label}` : r.link_label} · {when(r.received_at)}
            </span>
            <span class="text">{r.item_name ? `${r.item_name}: ` : r.area ? `${r.area}: ` : ''}{r.text || (r.photos ? 'Photos' : '')}</span>
            <span class="small">
              <span class="pill">{r.status_label}</span>
              {#if r.kind === 'report'}<span class="muted">{urgencyText[r.urgency]}</span>{/if}
              {#if r.done}<span class="muted">Says the job is done</span>{/if}
              {#if r.photos}<span class="muted">{r.photos} {r.photos === 1 ? 'photo' : 'photos'}</span>{/if}
              {#if (app.status?.properties.length ?? 0) > 1}<span class="muted">{r.property_name}</span>{/if}
            </span>
          </a>
        </li>
      {:else}
        <li class="muted">{openOnly ? 'No open reports.' : 'No reports yet.'}</li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .row-link {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    color: inherit;
    text-decoration: none;
  }
  .notice {
    border-left: 4px solid var(--attention);
  }
  .row-link.urgent {
    border-left: 4px solid var(--attention);
  }
  .text {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .small > * + * {
    margin-left: 0.5rem;
  }
  .inline {
    display: inline-flex;
    gap: 0.35rem;
    margin: 0;
    font-weight: 450;
  }
</style>
