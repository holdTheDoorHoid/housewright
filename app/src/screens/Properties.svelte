<script lang="ts">
  // Properties and units (Phase 12). "Add another property" reuses the home
  // questions for the new one. Units are apartments in one building: a unit
  // lists its own rooms; the others are shared (hallway, boiler room).
  import { call, type PropertyFull } from '../lib/api';
  import { app, go, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';

  let list = $state<PropertyFull[] | null>(null);
  let error = $state<string | null>(null);
  let adding = $state(false);
  let name = $state('');
  let address = $state('');
  let editing = $state<{ id: string; name: string; address: string; units: { id?: string; name: string; room_ids: string[] }[] } | null>(null);
  let tick = $state(0);
  const owner = $derived(app.status?.me?.role === 'owner');

  $effect(() => {
    void app.tick;
    void tick;
    call('properties')
      .then((p) => (list = p))
      .catch((e) => (error = errorText(e)));
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    try {
      await call('add_property', { name, address: address || undefined });
      app.status = await call('status');
      name = '';
      address = '';
      adding = false;
      refresh();
      toast({ text: 'Added. A few questions about it set up its plan.' });
      go('#/questions');
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  function edit(p: PropertyFull) {
    editing = {
      id: p.id,
      name: p.name,
      address: p.address ?? '',
      units: p.units.map((u) => ({ id: u.id, name: u.name, room_ids: [...u.room_ids] })),
    };
  }

  function toggle(u: { room_ids: string[] }, room: string) {
    u.room_ids = u.room_ids.includes(room) ? u.room_ids.filter((r) => r !== room) : [...u.room_ids, room];
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!editing) return;
    try {
      await call('save_property', {
        id: editing.id,
        name: editing.name,
        address: editing.address,
        units: editing.units.filter((u) => u.name.trim()),
      });
      app.status = await call('status');
      editing = null;
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }
</script>

<section aria-labelledby="props-h">
  <p><a href="#/home">← Home</a></p>
  <h1 id="props-h">Properties and units</h1>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !list}
    <p class="muted">Loading…</p>
  {:else}
    <ul class="stack plain">
      {#each list as p (p.id)}
        <li class="card" data-testid="property-row">
          {#if editing?.id === p.id}
            <form onsubmit={save}>
              <label for="pn-{p.id}">Name</label>
              <input id="pn-{p.id}" bind:value={editing.name} required />
              <label for="pa-{p.id}">Address (kept private)</label>
              <input id="pa-{p.id}" bind:value={editing.address} autocomplete="street-address" />
              <h3>Units</h3>
              <p class="small muted">For a building with apartments. Tick each unit's own rooms; rooms no unit has are shared.</p>
              {#each editing.units as u, i (i)}
                <div class="unit">
                  <label for="un-{i}">Unit name</label>
                  <input id="un-{i}" bind:value={u.name} placeholder="Apartment 1" />
                  {#if p.rooms.length}
                    <div class="row small">
                      {#each p.rooms as r (r.id)}
                        <label class="check inline"><input type="checkbox" checked={u.room_ids.includes(r.id)} onchange={() => toggle(u, r.id)} /> {r.name}</label>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/each}
              <p><button type="button" class="quiet" onclick={() => editing?.units.push({ name: '', room_ids: [] })}>Add a unit</button></p>
              <p class="row">
                <button class="primary" type="submit">Save</button>
                <button type="button" class="quiet" onclick={() => (editing = null)}>Cancel</button>
              </p>
            </form>
          {:else}
            <strong>{p.name}</strong>
            <p class="small muted">
              {p.things} {p.things === 1 ? 'thing' : 'things'} recorded{p.units.length ? `, ${p.units.length} units` : ''}{p.has_profile ? '' : ', home questions not answered yet'}
            </p>
            <p class="row small">
              <button class="quiet" onclick={() => edit(p)}>Edit</button>
              {#if !p.has_profile}
                <button
                  class="quiet"
                  onclick={async () => {
                    app.status = await call('set_current_property', { id: p.id });
                    go('#/questions');
                  }}>Answer its home questions</button
                >
              {/if}
            </p>
          {/if}
        </li>
      {/each}
    </ul>

    {#if owner}
      {#if adding}
        <form class="card" onsubmit={add}>
          <h2>Add another property</h2>
          <label for="np-name">Name</label>
          <input id="np-name" bind:value={name} placeholder="40 Elm Avenue" required />
          <label for="np-addr">Address (optional, kept private)</label>
          <input id="np-addr" bind:value={address} />
          <p class="small muted">Next come the same ten home questions, about this property. Every one can be skipped.</p>
          <p class="row">
            <button class="primary" type="submit" disabled={!name.trim()}>Add and continue</button>
            <button type="button" class="quiet" onclick={() => (adding = false)}>Cancel</button>
          </p>
        </form>
      {:else}
        <p><button class="primary" onclick={() => (adding = true)} data-testid="add-property">Add another property</button></p>
      {/if}
      <p class="small muted">Adding properties is free, however many you have.</p>
    {/if}
  {/if}
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .unit {
    border-top: 1px solid var(--line);
    padding-top: 0.5rem;
    margin-top: 0.5rem;
  }
  .inline {
    display: inline-flex;
    gap: 0.35rem;
    margin: 0.2rem 0.6rem 0.2rem 0;
    font-weight: 450;
  }
</style>
