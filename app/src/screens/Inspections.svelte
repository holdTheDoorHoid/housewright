<script lang="ts">
  // Move-in and move-out inspections (Phase 12): a checklist by room, with
  // a condition, notes and photos, signed off by name and date, printed as
  // a PDF. A move-out can be compared with the move-in, side by side.
  import { call, type InspectionRow, type InspectionKind, type PropertyFull } from '../lib/api';
  import { app, go, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { shortDate } from '../lib/format';

  let rows = $state<InspectionRow[] | null>(null);
  let props = $state<PropertyFull[]>([]);
  let error = $state<string | null>(null);
  let making = $state(false);
  let propertyId = $state('');
  let unitId = $state('');
  let kind = $state<InspectionKind>('move_in');
  let tenant = $state('');
  let compareTo = $state('');

  $effect(() => {
    void app.tick;
    call('inspections')
      .then((r) => (rows = r))
      .catch((e) => (error = errorText(e)));
    call('properties').then((p) => {
      props = p;
      propertyId = app.status?.property?.id ?? p[0]?.id ?? '';
    });
  });

  const units = $derived(props.find((p) => p.id === propertyId)?.units ?? []);
  const earlier = $derived((rows ?? []).filter((r) => r.kind === 'move_in'));

  async function create(e: SubmitEvent) {
    e.preventDefault();
    try {
      const i = await call('new_inspection', {
        property_id: propertyId,
        unit_id: unitId || undefined,
        kind,
        tenant: tenant || undefined,
        compare_to: kind === 'move_out' && compareTo ? compareTo : undefined,
      });
      go(`#/inspection/${i.id}`);
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }
</script>

<section aria-labelledby="ins-h">
  <p><a href="#/home">← Home</a></p>
  <h1 id="ins-h">Inspections</h1>
  <p class="muted small">Walk through room by room when a tenant moves in and again when they move out. Both of you sign; the PDF is the record.</p>
  {#if !making}
    <p><button class="primary" onclick={() => (making = true)} data-testid="new-inspection">New inspection</button></p>
  {:else}
    <form class="card" onsubmit={create}>
      <label for="in-kind">Kind</label>
      <select id="in-kind" bind:value={kind}>
        <option value="move_in">Move-in</option>
        <option value="move_out">Move-out</option>
        <option value="routine">Routine check</option>
      </select>
      <label for="in-prop">Property</label>
      <select id="in-prop" bind:value={propertyId}>
        {#each props as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
      {#if units.length}
        <label for="in-unit">Unit</label>
        <select id="in-unit" bind:value={unitId}>
          <option value="">The whole property</option>
          {#each units as u (u.id)}<option value={u.id}>{u.name}</option>{/each}
        </select>
      {/if}
      <label for="in-ten">Tenant (optional)</label>
      <input id="in-ten" bind:value={tenant} />
      {#if kind === 'move_out' && earlier.length}
        <label for="in-cmp">Compare with</label>
        <select id="in-cmp" bind:value={compareTo}>
          <option value="">Nothing</option>
          {#each earlier as r (r.id)}<option value={r.id}>Move-in of {shortDate(r.date)}{r.tenant ? `, ${r.tenant}` : ''}</option>{/each}
        </select>
      {/if}
      <p class="row"><button class="primary" type="submit">Start</button> <button type="button" class="quiet" onclick={() => (making = false)}>Cancel</button></p>
    </form>
  {/if}
  {#if error}
    <p role="alert">{error}</p>
  {:else if rows}
    <ul class="stack plain" data-testid="inspections">
      {#each rows as r (r.id)}
        <li>
          <a class="card link" href={`#/inspection/${r.id}`}>
            <strong>{r.kind_label}</strong>
            <span class="small muted">{shortDate(r.date)} · {r.property_name}{r.unit_name ? `, ${r.unit_name}` : ''}{r.tenant ? ` · ${r.tenant}` : ''}</span>
            <span class="small">{r.checked} of {r.lines} lines checked · {r.signed ? `signed by ${r.signed}` : 'not signed yet'}</span>
          </a>
        </li>
      {:else}
        <li class="muted">No inspections yet.</li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .link {
    display: flex;
    flex-direction: column;
    color: inherit;
    text-decoration: none;
  }
</style>
