<script lang="ts">
  // Tools and supplies (D-171): what the household has on hand and where it
  // is kept, so tasks can say "you have it — garage shelf". Quick to add:
  // type a product's name, pick the kind it is from the suggestions, and
  // say where it lives (optional). Counts only for things used up one at a
  // time (D-166).
  import {
    call,
    type OwnedSupply,
    type SuppliesOut,
    type SupplyStatus,
    type SupplySuggestion,
    type SupplyTypeInfo,
  } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { resync } from '../lib/reminders';

  let data = $state<SuppliesOut | null>(null);
  let types = $state<SupplyTypeInfo[]>([]);
  let error = $state<string | null>(null);
  let tick = $state(0);

  // The add / edit form.
  let editing = $state<string | null>(null);
  let name = $state('');
  let kinds = $state<string[]>([]);
  let attr = $state('');
  let location = $state('');
  let roomId = $state('');
  let count = $state<number | null>(null);
  let suggestions = $state<SupplySuggestion[]>([]);
  let picker = $state('');
  let days = $state(21);

  $effect(() => {
    void app.tick;
    void tick;
    call('tools_supplies')
      .then((d) => {
        data = d;
        days = d.shopping_days;
      })
      .catch((e) => (error = errorText(e)));
  });
  $effect(() => {
    call('supply_types').then((t) => (types = t.types));
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  function typed() {
    if (timer) clearTimeout(timer);
    const q = name;
    timer = setTimeout(async () => {
      suggestions = q.trim().length >= 2 ? await call('supply_suggest', { query: q }) : [];
    }, 150);
  }

  const chosen = $derived(kinds.map((k) => types.find((t) => t.id === k)).filter((t): t is SupplyTypeInfo => !!t));
  const counted = $derived(chosen.some((t) => t.kind === 'counted'));
  const attrLabel = $derived(chosen.find((t) => t.attr_label)?.attr_label ?? null);

  function pick(s: SupplySuggestion) {
    if (!kinds.includes(s.supply)) kinds = [...kinds, s.supply];
    if (s.attr && !attr) attr = s.attr;
  }

  function addKind() {
    if (picker && !kinds.includes(picker)) kinds = [...kinds, picker];
    picker = '';
  }

  function reset() {
    editing = null;
    name = '';
    kinds = [];
    attr = '';
    location = '';
    roomId = '';
    count = null;
    suggestions = [];
  }

  function edit(s: OwnedSupply) {
    editing = s.id;
    name = s.name;
    kinds = [...s.types];
    attr = s.attr ?? '';
    location = s.location ?? '';
    roomId = s.room_id ?? '';
    count = s.count;
    suggestions = [];
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim()) return;
    try {
      await call('save_supply', {
        id: editing ?? undefined,
        name,
        types: kinds,
        attr: attr || null,
        location: location || null,
        room_id: roomId || null,
        count: counted ? count : null,
      });
      toast({ text: editing ? `Saved ${name.trim()}.` : `Added ${name.trim()}.` }, 3000);
      reset();
      tick++;
      refresh();
      resync();
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function setStatus(s: OwnedSupply, status: SupplyStatus) {
    await call('update_supply', { id: s.id, status });
    tick++;
    refresh();
    resync();
  }

  async function adjust(s: OwnedSupply, delta: number) {
    await call('update_supply', { id: s.id, delta });
    tick++;
    refresh();
    resync();
  }

  async function remove(s: OwnedSupply) {
    await call('delete_supply', { id: s.id });
    toast({ text: `Removed ${s.name}.` }, 3000);
    tick++;
    refresh();
  }

  async function saveDays(e: SubmitEvent) {
    e.preventDefault();
    try {
      await call('set_shopping_days', { days: Number(days) });
      toast({ text: `The shopping list looks ${days} days ahead.` }, 3000);
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  const statusLabel: Record<SupplyStatus, string> = { have: 'Have it', low: 'Running low', out: 'Out' };
</script>

<p><a href="#/more">← More</a></p>
<h1>Tools and supplies</h1>
<p class="muted">
  What you keep for jobs around the house and where it is, so each task can say what to grab and what to
  buy. Add only what you like; nothing here is required.
</p>
<p><a class="button" href="#/shopping">Shopping list</a></p>

{#if error}<p role="alert">{error}</p>{/if}

<form class="card stack" onsubmit={save} data-testid="supply-form">
  <h2>{editing ? 'Edit' : 'Add something'}</h2>
  <label for="sname">What is it?</label>
  <input
    id="sname"
    bind:value={name}
    oninput={typed}
    placeholder="WD-40 Specialist Silicone, 16x25x1 filters…"
    autocomplete="off"
  />
  {#if suggestions.length}
    <div class="row" aria-label="It counts as">
      <span class="muted small">It counts as:</span>
      {#each suggestions as s (s.supply)}
        <button
          type="button"
          class:on={kinds.includes(s.supply)}
          aria-pressed={kinds.includes(s.supply)}
          onclick={() => pick(s)}>{s.name}{s.attr ? ` ${s.attr}` : ''}</button
        >
      {/each}
    </div>
  {/if}
  {#if chosen.length}
    <div class="row" data-testid="chosen-kinds">
      {#each chosen as t (t.id)}
        <span class="pill">{t.name}
          <button type="button" class="quiet x" aria-label={`Not ${t.name}`} onclick={() => (kinds = kinds.filter((k) => k !== t.id))}>×</button></span
        >
      {/each}
    </div>
  {/if}
  <div class="row">
    <label for="kind" class="visually-hidden">Choose a kind</label>
    <select id="kind" bind:value={picker} onchange={addKind}>
      <option value="">{chosen.length ? 'Also counts as…' : 'Or choose the kind…'}</option>
      {#each types as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
    </select>
  </div>
  {#if attrLabel}
    <label for="sattr">{attrLabel}</label>
    <input id="sattr" bind:value={attr} placeholder={attrLabel === 'Size' ? '16x25x1' : ''} />
  {/if}
  {#if counted}
    <label for="scount">How many you have</label>
    <input id="scount" type="number" min="0" max="999" bind:value={count} />
  {/if}
  <label for="sloc">Where it is kept <span class="muted small">(optional)</span></label>
  <input id="sloc" bind:value={location} placeholder="garage shelf" />
  {#if data?.rooms.length}
    <label for="sroom" class="visually-hidden">Room</label>
    <select id="sroom" bind:value={roomId}>
      <option value="">No room</option>
      {#each data.rooms as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
    </select>
  {/if}
  <div class="row">
    <button class="primary" type="submit" disabled={!name.trim()}>{editing ? 'Save' : 'Add'}</button>
    {#if editing}<button type="button" class="quiet" onclick={reset}>Cancel</button>{/if}
  </div>
</form>

{#if data}
  {#if data.supplies.length === 0}
    <p class="muted">Nothing recorded yet.</p>
  {:else}
    <ul class="list">
      {#each data.supplies as s (s.id)}
        <li class="card" data-testid="supply">
          <div class="head">
            <strong>{s.name}</strong>
            {#if s.counted && s.count !== null}<span class="pill" data-testid="count">{s.count} left</span>{/if}
          </div>
          <div class="muted small">
            {s.type_names.join(', ') || 'No kind chosen'}{s.attr ? ` · ${s.attr}` : ''}{s.place ? ` · ${s.place}` : ''}
          </div>
          <div class="row status" role="group" aria-label={`${s.name}: how much is left`}>
            {#each ['have', 'low', 'out'] as const as st (st)}
              <button class:on={s.status === st} aria-pressed={s.status === st} onclick={() => setStatus(s, st)}
                >{statusLabel[st]}</button
              >
            {/each}
            {#if s.counted}
              <button aria-label={`One fewer ${s.name}`} onclick={() => adjust(s, -1)}>−1</button>
              <button aria-label={`One more ${s.name}`} onclick={() => adjust(s, 1)}>+1</button>
            {/if}
          </div>
          <div class="row">
            <button class="quiet small" onclick={() => edit(s)}>Edit</button>
            <button class="quiet small" onclick={() => remove(s)}>Remove</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  <form class="row card" onsubmit={saveDays}>
    <label for="days" class="grow">The shopping list covers tasks due in the next</label>
    <input id="days" type="number" min="1" max="120" bind:value={days} />
    <span>days</span>
    <button type="submit">Save</button>
  </form>
{/if}

<style>
  .list {
    list-style: none;
    padding: 0;
  }
  .list li + li {
    margin-top: 0.6rem;
  }
  .head {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .status button {
    min-height: 40px;
    padding: 0 0.7rem;
  }
  button.on {
    background: var(--accent-soft);
    border-color: var(--accent);
  }
  .x {
    min-height: 0;
    min-width: 0;
    padding: 0 0.2rem;
  }
  .grow {
    flex-basis: 100%;
  }
  #days {
    width: 5rem;
  }
  form.card {
    margin: 1rem 0;
  }
</style>
