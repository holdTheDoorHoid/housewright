<script lang="ts">
  // The shopping list (D-173): everything missing for tasks due in the next
  // few weeks, by kind of store, one line per thing (two tasks needing the
  // same lubricant are one line), to tick off at the store. Ticking a line
  // records it as "have it"; where it will be kept is asked once, and is
  // optional.
  import { call, type BoughtOut, type ShoppingLine, type ShoppingOut } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { resync } from '../lib/reminders';
  import { shortDate } from '../lib/format';

  let list = $state<ShoppingOut | null>(null);
  let error = $state<string | null>(null);
  let tick = $state(0);
  // A newly made record: where will it live?
  let ask = $state<{ id: string; name: string; types: string[]; count: number | null; attr: string | null } | null>(null);
  let place = $state('');
  // With several properties the list can be grouped by property (Phase 12).
  let byProperty = $state(false);
  const several = $derived(Object.keys(list?.task_property ?? {}).length > 0);
  const propsOf = (l: ShoppingLine) => [...new Set(l.tasks.map((t) => list?.task_property[t.task_id]).filter(Boolean) as string[])];
  const propertyGroups = $derived.by(() => {
    const m = new Map<string, ShoppingLine[]>();
    for (const g of list?.groups ?? []) for (const l of g.lines) for (const p of propsOf(l)) m.set(p, [...(m.get(p) ?? []), l]);
    return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  });

  $effect(() => {
    void app.tick;
    void tick;
    call('shopping_list', {})
      .then((l) => {
        list = l;
        error = null;
      })
      .catch((e) => (error = errorText(e)));
  });

  function text(l: ShoppingLine): string {
    return l.qty > 1 ? `${l.name} ×${l.qty}` : l.name;
  }

  async function bought(l: ShoppingLine) {
    try {
      const r: BoughtOut = await call('shopping_bought', { key: l.key, qty: l.qty });
      const released = r.released.length ? ` ${r.released.join(', ')} is back on your list.` : '';
      toast(
        {
          text: `Bought: ${text(l)}.${released}`,
          actions: [
            {
              label: 'Undo',
              run: async () => {
                await call('shopping_undo', { supply_id: r.supply.id, before: r.before });
                ask = null;
                tick++;
                refresh();
                resync();
              },
            },
          ],
        },
        6000,
      );
      if (r.created) {
        ask = { id: r.supply.id, name: r.supply.name, types: r.supply.types, count: r.supply.count, attr: r.supply.attr };
        place = '';
      }
      tick++;
      refresh();
      resync();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function savePlace(e: SubmitEvent) {
    e.preventDefault();
    if (!ask) return;
    if (place.trim()) {
      await call('save_supply', {
        id: ask.id,
        name: ask.name,
        types: ask.types,
        count: ask.count,
        attr: ask.attr,
        location: place,
      });
      toast({ text: `${ask.name}: ${place.trim()}.` }, 3000);
    }
    ask = null;
    tick++;
  }
</script>

<p><a href="#/more">← More</a></p>
<h1>Shopping list</h1>
{#if error}
  <p role="alert">{error}</p>
{:else if list}
  <p class="muted">
    For tasks due in the next {list.days} days{list.waiting.length ? ', and tasks waiting for this trip' : ''}.
    <a href="#/supplies">Tools and supplies</a>
  </p>

  {#if ask}
    <form class="card row" onsubmit={savePlace} data-testid="ask-place">
      <label for="place" class="grow">Where will you keep the {ask.name}? <span class="muted small">(optional)</span></label>
      <input id="place" bind:value={place} placeholder="garage shelf" />
      <button type="submit">{place.trim() ? 'Save' : 'Skip'}</button>
    </form>
  {/if}

  {#if list.groups.length === 0}
    <p class="card">Nothing to buy for the tasks coming up.</p>
  {/if}
  {#snippet lineView(l: ShoppingLine)}
          <li class="card line" data-testid="shopping-line">
            <button class="tick" aria-label={`Bought ${text(l)}`} onclick={() => bought(l)}>
              <span aria-hidden="true" class="box"></span>
            </button>
            <div class="what">
              <div>
                <strong>{text(l)}</strong>
                {#if l.status === 'low'}<span class="pill">running low</span>{:else if l.out}<span class="pill attention">you’re out</span>{/if}
              </div>
              {#if l.part_name}<div class="muted small">{l.part_name}</div>{/if}
              {#if l.options.length}<div class="muted small">One of: {l.options.join('; ')}</div>{/if}
              {#if several && !byProperty}<div class="muted small">At {propsOf(l).join(', ')}</div>{/if}
              <div class="muted small">
                For {l.tasks.map((t) => t.title + (t.due ? ` (${shortDate(t.due)})` : '')).join('; ')}
              </div>
            </div>
          </li>
  {/snippet}
  {#if several}
    <label class="check small"><input type="checkbox" bind:checked={byProperty} data-testid="group-by-property" /> Group by property</label>
  {/if}
  {#if byProperty}
    {#each propertyGroups as [name, lines] (name)}
      <section aria-labelledby={`prop-${name}`} data-testid="shopping-property">
        <h2 id={`prop-${name}`}>{name}</h2>
        <ul class="lines">
          {#each lines as l (l.key)}{@render lineView(l)}{/each}
        </ul>
      </section>
    {/each}
  {:else}
  {#each list.groups as g (g.store)}
    <section aria-labelledby={`store-${g.store}`} data-testid="store">
      <h2 id={`store-${g.store}`}>{g.label}</h2>
      <ul class="lines">
        {#each g.lines as l (l.key)}{@render lineView(l)}{/each}
      </ul>
    </section>
  {/each}
  {/if}

  {#if list.waiting.length}
    <h2>Waiting for this trip</h2>
    <ul>
      {#each list.waiting as w (w.task_id)}<li><a href={`#/task/${w.task_id}`}>{w.title}</a></li>{/each}
    </ul>
    <p class="muted small">Each comes back on Today once what it needs is ticked off here.</p>
  {/if}
{:else}
  <p class="muted">Loading…</p>
{/if}

<style>
  .lines {
    list-style: none;
    padding: 0;
  }
  .lines li + li {
    margin-top: 0.5rem;
  }
  .line {
    display: flex;
    gap: 0.75rem;
    align-items: flex-start;
  }
  .tick {
    padding: 0;
    flex: none;
  }
  .box {
    width: 22px;
    height: 22px;
    border: 2px solid var(--accent);
    border-radius: 6px;
    display: inline-block;
  }
  .what {
    flex: 1;
  }
  .grow {
    flex-basis: 100%;
  }
  .row input {
    flex: 1;
  }
</style>
