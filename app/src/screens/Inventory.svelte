<script lang="ts">
  // The master inventory (D-157): everything in the house that matters for
  // insurance, belongings as well as systems. Filter by room, kind and
  // value; switch each thing in or out of the insurance inventory; add
  // belongings quickly (no maintenance plan needed: a name and a kind,
  // with value, photo, receipt and serial if you have them).
  import { call, upload, type Inventory, type InventoryRow } from '../lib/api';
  import { app, go, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { money } from '../lib/money';
  import { readFile } from '../lib/files';
  import { BELONGINGS } from '../lib/labels';

  let { add = false }: { add?: boolean } = $props();

  let inv = $state<Inventory | null>(null);
  let error = $state<string | null>(null);
  // svelte-ignore state_referenced_locally
  let adding = $state(add);
  let room = $state('');
  let kind = $state('');
  let valueFilter = $state<'any' | 'with' | 'without' | 'over'>('any');
  let listed = $state<'all' | 'in' | 'out'>('all');

  // The quick form.
  let fName = $state('');
  let fKind = $state('electronics');
  let fRoom = $state('');
  let fValue = $state('');
  let fPrice = $state('');
  let fSerial = $state('');
  let fMake = $state('');
  let fModel = $state('');
  let more = $state(false);
  let photo = $state<File | null>(null);
  let receipt = $state<File | null>(null);
  let busy = $state(false);

  $effect(() => {
    void app.tick;
    call('inventory')
      .then((x) => (inv = x))
      .catch((e) => (error = errorText(e)));
  });

  const currency = $derived(inv?.currency ?? 'USD');
  const shown = $derived(
    (inv?.rows ?? []).filter((r) => {
      if (room && (room === '-' ? r.room_id !== null : r.room_id !== room)) return false;
      if (kind === 'belongings' && !r.belonging) return false;
      if (kind === 'systems' && r.belonging) return false;
      if (kind && !['belongings', 'systems'].includes(kind) && r.category !== kind) return false;
      const v = r.value ?? r.price;
      if (valueFilter === 'with' && v === null) return false;
      if (valueFilter === 'without' && v !== null) return false;
      if (valueFilter === 'over' && (v === null || v < 100_000)) return false;
      if (listed === 'in' && !r.insured) return false;
      if (listed === 'out' && r.insured) return false;
      return true;
    }),
  );
  const totals = $derived({
    value: shown.filter((r) => r.insured).reduce((s, r) => s + (r.value ?? 0), 0),
    price: shown.filter((r) => r.insured).reduce((s, r) => s + (r.price ?? 0), 0),
    insured: shown.filter((r) => r.insured).length,
  });

  async function setInsured(r: InventoryRow, on: boolean) {
    try {
      // Matching the default clears the choice, so later changes (a value
      // added) are followed again.
      const insure = on === r.insured_by_default ? 'default' : on ? 'yes' : 'no';
      await call('update_item', { id: r.id, insure });
      inv = await call('inventory');
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function save(e: SubmitEvent, another: boolean) {
    e.preventDefault();
    busy = true;
    try {
      const { item_id } = await call('add_belonging', {
        name: fName,
        category: fKind,
        room_id: fRoom || undefined,
        value: fValue,
        price: fPrice,
        serial: fSerial,
        make: fMake,
        model: fModel,
      });
      for (const [f, k] of [
        [photo, 'photo'],
        [receipt, 'receipt'],
      ] as const) {
        if (f) {
          await upload('attach', { about_kind: 'item', about_id: item_id, name: f.name, kind: k }, await readFile(f));
        }
      }
      const name = fName.trim();
      fName = fValue = fPrice = fSerial = fMake = fModel = '';
      photo = receipt = null;
      refresh();
      inv = await call('inventory');
      if (another) {
        toast({ text: `Added ${name}.` }, 3000);
      } else {
        adding = false;
        toast({ text: `Added ${name}.`, actions: [{ label: 'Open it', run: () => go(`#/thing/${item_id}`) }] }, 5000);
      }
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      busy = false;
    }
  }

  const pick = (e: Event) => (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
</script>

<section aria-labelledby="inv-h">
  <p><a href="#/home">← Home facts</a></p>
  <h1 id="inv-h">Master inventory</h1>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !inv}
    <p class="muted">Loading…</p>
  {:else}
    <p class="small muted">
      Everything recorded in the house. Things with a price or value, and belongings, are in the insurance inventory
      unless you switch them off; parts of the house without a value are not, unless you switch them on.
    </p>
    {#if adding}
      <form class="card stack" onsubmit={(e) => save(e, false)} data-testid="belonging-form">
        <h2>Add a belonging</h2>
        <div>
          <label for="b-name">What is it?</label>
          <input id="b-name" bind:value={fName} required placeholder="Sofa, laptop, engagement ring" autocomplete="off" />
        </div>
        <div class="row two">
          <div>
            <label for="b-kind">Kind</label>
            <select id="b-kind" bind:value={fKind}>
              {#each BELONGINGS as [id, label] (id)}<option value={id}>{label}</option>{/each}
            </select>
          </div>
          <div>
            <label for="b-room">Room</label>
            <select id="b-room" bind:value={fRoom}>
              <option value="">No room</option>
              {#each inv.rooms as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
            </select>
          </div>
        </div>
        <div class="row two">
          <div>
            <label for="b-value">Worth now (your guess, optional)</label>
            <input id="b-value" inputmode="decimal" bind:value={fValue} placeholder="0.00" />
          </div>
          <div>
            <label for="b-photo">Photo (optional)</label>
            <input id="b-photo" type="file" accept="image/*" capture="environment" onchange={(e) => (photo = pick(e))} />
          </div>
        </div>
        {#if more}
          <div class="row two">
            <div>
              <label for="b-price">Price paid</label>
              <input id="b-price" inputmode="decimal" bind:value={fPrice} placeholder="0.00" />
            </div>
            <div>
              <label for="b-receipt">Receipt</label>
              <input id="b-receipt" type="file" accept="image/*,application/pdf" onchange={(e) => (receipt = pick(e))} />
            </div>
          </div>
          <div class="row two">
            <div>
              <label for="b-make">Make</label>
              <input id="b-make" bind:value={fMake} autocomplete="off" />
            </div>
            <div>
              <label for="b-model">Model</label>
              <input id="b-model" bind:value={fModel} autocomplete="off" />
            </div>
          </div>
          <div>
            <label for="b-serial">Serial number</label>
            <input id="b-serial" bind:value={fSerial} autocomplete="off" />
          </div>
        {:else}
          <p><button type="button" class="quiet small" onclick={() => (more = true)}>Add price, receipt, make, model or serial</button></p>
        {/if}
        <div class="row">
          <button class="primary" type="submit" disabled={busy || !fName.trim()}>Save</button>
          <button type="button" disabled={busy || !fName.trim()} onclick={(e) => save(e as unknown as SubmitEvent, true)}>Save and add another</button>
          <button type="button" class="quiet" onclick={() => (adding = false)}>Cancel</button>
        </div>
      </form>
    {:else}
      <p><button class="primary" onclick={() => (adding = true)} data-testid="add-belonging">Add a belonging</button></p>
    {/if}

    <div class="row filters">
      <label class="visually-hidden" for="f-room">Room</label>
      <select id="f-room" bind:value={room} aria-label="Room">
        <option value="">All rooms</option>
        {#each inv.rooms as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
        <option value="-">Not in a room</option>
      </select>
      <select bind:value={kind} aria-label="Kind">
        <option value="">All kinds</option>
        <option value="belongings">Belongings</option>
        <option value="systems">The house and its systems</option>
        {#each inv.categories as c (c.id)}<option value={c.id}>{c.label}</option>{/each}
      </select>
      <select bind:value={valueFilter} aria-label="Value">
        <option value="any">Any value</option>
        <option value="with">With a value</option>
        <option value="without">No value yet</option>
        <option value="over">Worth {money(100_000, currency)} or more</option>
      </select>
      <select bind:value={listed} aria-label="In the insurance inventory">
        <option value="all">Listed or not</option>
        <option value="in">In the insurance inventory</option>
        <option value="out">Left out</option>
      </select>
    </div>

    <p data-testid="inventory-totals">
      {shown.length} {shown.length === 1 ? 'thing' : 'things'} shown; {totals.insured} in the insurance inventory{#if totals.value}, worth
        <strong>{money(totals.value, currency)}</strong>{/if}{#if totals.price}, paid {money(totals.price, currency)}{/if}.
      {#if inv.hidden}<span class="small muted">{inv.hidden} private {inv.hidden === 1 ? 'thing is' : 'things are'} not shown to you.</span>{/if}
    </p>

    <ul class="stack list">
      {#each shown as r (r.id)}
        <li class="card row item" data-testid="inventory-row">
          <div class="grow">
            <a href={`#/thing/${r.id}`}><strong>{r.name}</strong></a>{#if r.private} <span class="pill">Private</span>{/if}
            <div class="small muted">
              {[r.room_name, r.category_label, [r.make, r.model].filter(Boolean).join(' ')].filter(Boolean).join(' · ')}
            </div>
            <div class="small">
              {#if r.value !== null}Worth {money(r.value, currency)}{:else if r.price !== null}Paid {money(r.price, currency)}{:else}<span class="muted">No value yet</span>{/if}
              {#if r.has_photo}<span class="pill">Photo</span>{/if}
              {#if r.has_receipt}<span class="pill">Receipt</span>{/if}
              {#if r.has_serial}<span class="pill">Serial</span>{/if}
            </div>
          </div>
          <label class="check small insure">
            <input
              type="checkbox"
              checked={r.insured}
              onchange={(e) => setInsured(r, (e.currentTarget as HTMLInputElement).checked)}
              aria-label={`Include ${r.name} in the insurance inventory`}
            />
            Insure
          </label>
        </li>
      {/each}
    </ul>
    <p class="row">
      <a class="button" href="#/insurance">Make the insurance inventory (PDF and spreadsheet)</a>
    </p>
  {/if}
</section>

<style>
  .list {
    list-style: none;
    padding: 0;
  }
  .filters {
    flex-wrap: wrap;
    gap: 0.5rem;
    margin: 1rem 0 0.5rem;
  }
  .filters select {
    width: auto;
    flex: 1 1 10rem;
  }
  .two > div {
    flex: 1;
  }
  .item {
    align-items: center;
    gap: 0.75rem;
  }
  .grow {
    flex: 1;
  }
  .insure {
    white-space: nowrap;
  }
  .pill {
    margin-left: 0.3rem;
  }
</style>
