<script lang="ts">
  // The portfolio (Phase 12): one calm card per property, with what needs
  // doing, open problem reports, this year's spend, warranties ending and
  // recalls. Sorting and a "needs attention" filter; no red badges.
  import { call, type Portfolio } from '../lib/api';
  import { app, go, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { money } from '../lib/money';
  import { shortDate } from '../lib/format';

  let { compact = false }: { compact?: boolean } = $props();
  let data = $state<Portfolio | null>(null);
  let error = $state<string | null>(null);
  let sort = $state<'name' | 'todo' | 'reports' | 'spend'>('todo');
  let onlyAttention = $state(false);

  $effect(() => {
    void app.tick;
    call('portfolio')
      .then((p) => (data = p))
      .catch((e) => (error = errorText(e)));
  });

  const rows = $derived.by(() => {
    if (!data) return [];
    let r = [...data.properties];
    if (onlyAttention) r = r.filter((p) => p.due + p.overdue + p.open_reports + p.recalls > 0);
    const by = {
      name: (a: (typeof r)[0], b: (typeof r)[0]) => a.name.localeCompare(b.name),
      todo: (a: (typeof r)[0], b: (typeof r)[0]) =>
        b.urgent_reports - a.urgent_reports || b.due + b.overdue - (a.due + a.overdue) || a.name.localeCompare(b.name),
      reports: (a: (typeof r)[0], b: (typeof r)[0]) => b.open_reports - a.open_reports || a.name.localeCompare(b.name),
      spend: (a: (typeof r)[0], b: (typeof r)[0]) => b.spend_this_year - a.spend_this_year || a.name.localeCompare(b.name),
    }[sort];
    return r.sort(by);
  });

  async function open(id: string, hash: string) {
    try {
      app.status = await call('set_current_property', { id });
      refresh();
      go(hash);
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }
</script>

<section aria-labelledby="pf-h">
  {#if compact}
    <h2 id="pf-h">Your properties</h2>
  {:else}
    <h1 id="pf-h">Your properties</h1>
  {/if}
  {#if error}
    <p role="alert">{error}</p>
  {:else if !data}
    <p class="muted">Loading…</p>
  {:else}
    {#if !compact}
      <div class="controls">
        <label for="pf-sort">Sort by</label>
        <select id="pf-sort" bind:value={sort}>
          <option value="todo">What needs doing</option>
          <option value="reports">Open reports</option>
          <option value="spend">Spend this year</option>
          <option value="name">Name</option>
        </select>
        <label class="check"><input type="checkbox" bind:checked={onlyAttention} /> Only those that need something</label>
      </div>
    {/if}
    <ul class="stack plain" data-testid="portfolio">
      {#each rows as p (p.id)}
        <li class="card">
          <div class="head">
            <strong>{p.name}</strong>
            {#if p.units > 0}<span class="muted small">{p.units} {p.units === 1 ? 'unit' : 'units'}</span>{/if}
          </div>
          <p class="summary">{p.summary}</p>
          {#if !compact}
            <dl class="facts small">
              <div><dt>To do now</dt><dd>{p.due + p.overdue}</dd></div>
              <div><dt>Coming up soon</dt><dd>{p.due_soon}</dd></div>
              <div><dt>Next due</dt><dd>{p.next_due ? shortDate(p.next_due) : 'Nothing planned'}</dd></div>
              <div><dt>Open reports</dt><dd>{p.open_reports}</dd></div>
              <div><dt>Spent in {data.year}</dt><dd>{money(p.spend_this_year, data.currency)}</dd></div>
              <div><dt>Warranties ending soon</dt><dd>{p.warranties_ending}</dd></div>
              <div><dt>Recalls</dt><dd>{p.recalls}</dd></div>
            </dl>
          {/if}
          <p class="row small">
            <button class="quiet" onclick={() => open(p.id, '#/')}>Today</button>
            {#if p.open_reports > 0}<button class="quiet" onclick={() => open(p.id, '#/reports')}>Reports</button>{/if}
            <button class="quiet" onclick={() => open(p.id, '#/home')}>Home facts</button>
          </p>
        </li>
      {:else}
        <li class="muted">Nothing needs you at any property.</li>
      {/each}
    </ul>
    {#if !compact}
      <p><a class="button" href="#/properties">Add or edit properties</a></p>
    {/if}
  {/if}
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .head {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    align-items: baseline;
  }
  .summary {
    margin: 0.3rem 0;
  }
  .facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
    gap: 0.3rem 1rem;
    margin: 0.5rem 0;
  }
  .facts dt {
    color: var(--muted);
  }
  .facts dd {
    margin: 0;
    font-weight: 600;
  }
  .controls {
    margin-bottom: 0.75rem;
  }
</style>
