<script lang="ts">
  // The Home tab's shortcuts, also shown while choosing a property.
  import { app } from '../lib/state.svelte';
  import { call } from '../lib/api';
  const several = $derived((app.status?.properties.length ?? 0) > 1);

  // Start small with features too (P3): rental tools (tenant reports, links,
  // inspections) appear once there is something to rent out, once any of
  // them has been used, or when the person asks. Never hidden for good.
  let asked = $state(false);
  try {
    asked = localStorage.getItem('hw-show-rentals') === '1';
  } catch {
    /* private mode */
  }
  let inUse = $state(false);
  Promise.all([
    call('properties').then((ps) => ps.some((p) => p.units.length > 0)),
    call('share_links').then((l) => l.length > 0),
    call('inspections').then((i) => i.length > 0),
  ])
    .then((r) => (inUse = r.some(Boolean)))
    .catch(() => (inUse = false));
  const rentals = $derived(several || inUse || asked);
  function showRentals() {
    asked = true;
    try {
      localStorage.setItem('hw-show-rentals', '1');
    } catch {
      /* private mode */
    }
  }
</script>

<p class="row links">
  {#if several}<a class="button" href="#/portfolio">Your properties</a>{/if}
  {#if rentals}
    <a class="button" href="#/reports">Problem reports</a>
    <a class="button" href="#/links">Report and job links</a>
    <a class="button" href="#/inspections">Inspections</a>
  {/if}
  <a class="button" href="#/plans">Floor plans</a>
  <a class="button" href="#/binder">House binder</a>
  <a class="button" href="#/costs">Costs</a>
  <a class="button" href="#/contractors">Contractors</a>
  <a class="button" href="#/warranties">Warranties</a>
  <a class="button" href="#/recalls">Recalls</a>
  <a class="button" href="#/supplies">Tools and supplies</a>
  <a class="button" href="#/shopping">Shopping list</a>
  <a class="button" href="#/inventory">Master inventory</a>
  <a class="button" href="#/insurance">Insurance inventory</a>
  <a class="button" href="#/labels">Print stickers</a>
  <a class="button" href="#/scan">Scan a sticker</a>
  <a class="button" href="#/properties">Properties and units</a>
</p>
{#if !rentals}
  <p class="muted small">
    Rent out a home, or part of this one?
    <button class="quiet" onclick={showRentals} data-testid="show-rentals">Show tools for tenants</button>
  </p>
{/if}

<style>
  .links {
    margin-bottom: 1rem;
  }
</style>
