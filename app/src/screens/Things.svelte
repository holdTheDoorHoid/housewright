<script lang="ts">
  import { call, type ItemRow } from '../lib/api';
  import { app } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { shortDate } from '../lib/format';
  import { categoryLabel } from '../lib/labels';
  import { sectionOf, CATEGORY_ORDER, type Category } from '../lib/sections';
  import Icon from './Icon.svelte';

  let items = $state<ItemRow[] | null>(null);
  let error = $state<string | null>(null);
  let by = $state<'room' | 'category'>('room');

  $effect(() => {
    void app.tick;
    call('items')
      .then((i) => (items = i))
      .catch((e) => (error = errorText(e)));
  });

  // Grouped by room (A to Z), or by kind in the binder's order, safety
  // first (D-370). A kind's heading carries its section's colour dot.
  const groups = $derived.by(() => {
    const m = new Map<string, { rows: ItemRow[]; cls: string | null; order: number }>();
    for (const i of items ?? []) {
      const k = by === 'room' ? (i.room_name ?? 'No room yet') : i.category ? categoryLabel(i.category) : 'Other';
      const sec = sectionOf(i.category);
      const order = by === 'room' ? 0 : i.category ? CATEGORY_ORDER.indexOf(i.category as Category) : -1;
      const g = m.get(k) ?? { rows: [], cls: by === 'room' ? null : sec.cls, order: order < 0 ? CATEGORY_ORDER.length : order };
      g.rows.push(i);
      m.set(k, g);
    }
    return [...m.entries()].sort(([a, x], [b, y]) => x.order - y.order || a.localeCompare(b));
  });

  // The second line: the other grouping's word, then what is next.
  function detail(i: ItemRow): string {
    const where = by === 'room' ? sectionOf(i.category).name : (i.room_name ?? 'No room yet');
    return `${where} · ${i.next_due ? `Next: ${shortDate(i.next_due)}` : 'No tasks switched on'}`;
  }

  const label = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
</script>

<section aria-labelledby="things-h">
  <!-- House: the things in the home, by room (owner-approved navigation,
       2026-11-29). The floor plan is another view of the same rooms. -->
  <div class="row head">
    <h1 id="things-h">House</h1>
    <span class="row">
      <a class="button" href="#/search" data-testid="search-link"><Icon name="search" size={1.1} />Search</a>
      <a class="button primary" href="#/add"><Icon name="plus" size={1.1} />Add a thing</a>
    </span>
  </div>
  <div class="row view" role="group" aria-label="View">
    <a class="button choice" aria-current="page" href="#/things">List</a>
    <a class="button" href="#/plans">Floor plan</a>
  </div>
  <a class="card facts sec-slate" href="#/home" data-testid="home-facts">
    <span class="chip"><Icon name="info" /></span>
    <span class="grow">
      <span class="name">Home facts</span>
      <span class="muted small">Shutoffs, filter sizes, paint, breakers</span>
    </span>
    <span class="chev"><Icon name="chevron-right" size={1.1} /></span>
  </a>
  <div class="row" role="radiogroup" aria-label="Group by">
    <button role="radio" aria-checked={by === 'room'} class="choice" onclick={() => (by = 'room')}
      >By room</button
    >
    <button
      role="radio"
      aria-checked={by === 'category'}
      class="choice"
      onclick={() => (by = 'category')}>By kind</button
    >
  </div>
  {#if error}
    <p role="alert">{error}</p>
  {:else if items && items.length === 0}
    <p class="muted">Nothing recorded yet. Start with something important, like a smoke alarm.</p>
  {:else}
    {#each groups as [name, g] (name)}
      <h2 class={`group-head ${g.cls ?? ''}`}>{#if g.cls}<span class="dot" aria-hidden="true"></span>{/if}{label(name)}</h2>
      <ul class="card list">
        {#each g.rows as i (i.id)}
          {@const sec = sectionOf(i.category)}
          <li class={sec.cls}>
            <a class="item" href={`#/thing/${i.id}`}>
              <span class="chip"><Icon name={sec.icon} /></span>
              <span class="grow">
                <span class="name">{i.name}</span>
                <span class="muted small detail">{detail(i)}</span>
              </span>
              <span class="chev"><Icon name="chevron-right" size={1.1} /></span>
            </a>
          </li>
        {/each}
      </ul>
    {/each}
  {/if}
  <p class="row more">
    <a class="button" href="#/scan">Scan a sticker</a>
    <a class="button" href="#/labels">Print stickers</a>
    <a class="button" href="#/warranties">Warranties</a>
    <a class="button" href="#/recalls">Recalls</a>
    <a class="button" href="#/inventory">Full inventory</a>
  </p>
</section>

<style>
  .head {
    justify-content: space-between;
  }
  .view {
    margin-top: 0.6rem;
  }
  /* One card per group, a row per thing, a 3:1 line between rows. */
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: hidden;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    padding: 0.6rem 0.75rem;
    color: inherit;
    text-decoration: none;
    min-height: var(--tap);
  }
  .grow {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 700;
    overflow-wrap: anywhere;
  }
  /* At most two lines, so a long room name never pushes the list about. */
  .detail {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
  /* The chevron: --muted is 6.9:1 on a card, well over 3:1. */
  .chev {
    color: var(--muted);
    display: inline-flex;
  }
  .facts {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    margin: 0.8rem 0 0.6rem;
    color: inherit;
    text-decoration: none;
  }
  .more {
    margin-top: 1.5rem;
  }
</style>
