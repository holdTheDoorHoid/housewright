<script lang="ts">
  // The "getting due" bar (D-351): a calm alternative to due dates, chosen
  // per device in Settings. Both the bar and the date are drawn; the
  // `data-dates` setting on the page root decides which one shows, so a
  // change in Settings applies everywhere at once.
  import type { Card } from '../lib/api';
  import { dueBar } from '../lib/format';

  let { card }: { card: Card } = $props();
  const bar = $derived(dueBar(card));
</script>

{#if bar}
  <span
    class="due-bar"
    class:ready={bar.fraction >= 1}
    role="img"
    aria-label={`${bar.words}: about ${Math.round(bar.fraction * 100)}% of the way`}
    data-testid="due-bar"
  >
    <span class="track"><span class="fill" style:width={`${Math.round(bar.fraction * 100)}%`}></span></span>
    <span class="words small">{bar.words}</span>
  </span>
{/if}

<style>
  .due-bar {
    display: none;
    align-items: center;
    gap: 0.5rem;
  }
  :global(:root[data-dates='bar']) .due-bar {
    display: inline-flex;
  }
  .track {
    width: 6rem;
    height: 0.5rem;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--control-line);
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .ready .words {
    font-weight: 600;
  }
</style>
