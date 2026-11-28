<script lang="ts">
  // The property switcher (Phase 12): only shown when the household has
  // two or more properties. "All properties" shows everything, each row
  // named; one property narrows every screen to it.
  import { call } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';

  const value = $derived(app.status?.all_properties ? 'all' : (app.status?.property?.id ?? 'all'));

  async function change(e: Event) {
    const v = (e.currentTarget as HTMLSelectElement).value;
    try {
      app.status = await call('set_current_property', { id: v === 'all' ? null : v });
      refresh();
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }
</script>

{#if (app.status?.properties.length ?? 0) > 1}
  <div class="switcher">
    <label for="property-switch" class="visually-hidden">Property</label>
    <select id="property-switch" data-testid="property-switcher" {value} onchange={change}>
      <option value="all">All properties</option>
      {#each app.status?.properties ?? [] as p (p.id)}
        <option value={p.id}>{p.name}</option>
      {/each}
    </select>
    {#if app.status?.all_properties}<a class="small" href="#/portfolio">Overview</a>{/if}
  </div>
{/if}

<style>
  .switcher {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    margin-bottom: 0.5rem;
  }
  select {
    flex: 1;
    max-width: 22rem;
    font-weight: 600;
  }
</style>
