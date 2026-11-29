<script lang="ts">
  // The Home tab's shortcuts, also shown while choosing a property.
  import { app } from '../lib/state.svelte';
  const several = $derived((app.status?.properties.length ?? 0) > 1);
</script>

<p class="row links">
  {#if several}<a class="button" href="#/portfolio">Your properties</a>{/if}
  <a class="button" href="#/reports">Problem reports</a>
  <a class="button" href="#/links">Report and job links</a>
  <a class="button" href="#/inspections">Inspections</a>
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

<style>
  .links {
    margin-bottom: 1rem;
  }
</style>
