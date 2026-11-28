<script lang="ts">
  // Shown instead of a one-property screen (binder, plans, home facts,
  // the home questions, adding a thing) while "All properties" is in
  // view: the screen is about one house, so ask which rather than quietly
  // use the first.
  import { call } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import HomeLinks from './HomeLinks.svelte';

  let { what, links = false }: { what: string; links?: boolean } = $props();

  async function pick(id: string) {
    try {
      app.status = await call('set_current_property', { id });
      refresh();
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }
</script>

<section aria-labelledby="choose-h">
  {#if links}<HomeLinks />{/if}
  <h1 id="choose-h">Which property?</h1>
  <p class="muted">{what} is about one property. Choose which one; you can switch back to all of them at the top.</p>
  <ul class="stack plain" data-testid="choose-property">
    {#each app.status?.properties ?? [] as p (p.id)}
      <li><button class="choice" onclick={() => pick(p.id)}>{p.name}</button></li>
    {/each}
  </ul>
</section>

<style>
  .plain {
    list-style: none;
    padding: 0;
  }
  .choice {
    width: 100%;
    text-align: left;
  }
</style>
