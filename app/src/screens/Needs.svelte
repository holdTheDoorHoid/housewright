<script lang="ts">
  // "What you'll need" (D-172): each tool or supply as "you have it (where
  // it is)", "running low" or "need to buy", so whoever does the task
  // knows what to grab or buy first. It never blocks Done (P1).
  import { call, type NeedLine } from '../lib/api';
  import { refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { resync } from '../lib/reminders';

  let {
    taskId,
    needs,
    waiting,
    canWait,
  }: { taskId: string; needs: NeedLine[]; waiting: boolean; canWait: boolean } = $props();

  const missing = $derived(needs.filter((n) => n.status === 'buy' && !n.optional));

  function label(n: NeedLine): string {
    return n.qty > 1 ? `${n.name} ×${n.qty}` : n.name;
  }

  function where(n: NeedLine): string {
    const h = n.have[0];
    if (!h) return '';
    const place = h.location ? ` — ${h.location}` : '';
    const own = h.name.toLowerCase() !== n.name.toLowerCase() ? ` (${h.name})` : '';
    const count = h.count !== null && n.kind === 'counted' ? `, ${h.count} left` : '';
    return `${place}${own}${count}`;
  }

  function status(n: NeedLine): string {
    switch (n.status) {
      case 'have':
        return `You have it${where(n)}`;
      case 'low':
        return n.last_one ? `This uses your last one${where(n)}` : `Running low${where(n)}`;
      case 'buy':
        if (n.kind === 'counted' && n.buy < n.qty) return `Need to buy ${n.buy} more`;
        return n.out ? 'Need to buy — you’re out' : 'Need to buy';
      default:
        return 'Check you have one';
    }
  }

  async function haveIt(n: NeedLine) {
    try {
      await call('save_supply', {
        name: n.name,
        types: [n.supply],
        attr: n.attr,
        count: n.kind === 'counted' ? n.qty : null,
      });
      toast({ text: `Added ${n.name} to your tools and supplies. Say where it is kept there.` }, 5000);
      refresh();
      resync();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function waitForTrip() {
    try {
      await call('snooze_store_trip', { id: taskId });
      toast(
        { text: 'This waits for your next store trip. It comes back once the shopping list items for it are ticked off, or in 30 days.' },
        6000,
      );
      refresh();
      resync();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }
</script>

{#if needs.length}
  <section aria-labelledby="needs-h" data-testid="needs">
    <h2 id="needs-h">What you’ll need</h2>
    <ul class="needs">
      {#each needs as n (n.key + n.supply)}
        <li class={`need ${n.status}`} data-testid="need" data-status={n.status}>
          <div class="line">
            <span class="name">{label(n)}{#if n.optional}<span class="muted small"> (optional)</span>{/if}</span>
            <span class="state">{status(n)}</span>
          </div>
          {#if n.note}<div class="muted small">{n.note}</div>{/if}
          {#if n.part_name}<div class="muted small">{n.part_name}</div>{/if}
          {#if n.options.length}
            <div class="muted small">One of these, depending on your model: {n.options.join('; ')}</div>
          {/if}
          {#if n.check_attr}<div class="muted small">Its {n.attr_label?.toLowerCase() ?? 'size'} is not recorded: check it fits.</div>{/if}
          {#if n.status === 'buy' && !n.out}
            <button class="quiet small" onclick={() => haveIt(n)}>I have this</button>
          {/if}
        </li>
      {/each}
    </ul>
    {#if waiting}
      <p class="card small" data-testid="waiting-for-store">
        Waiting for your next store trip. It comes back when the things on the shopping list for it are
        bought, or in 30 days.
      </p>
    {:else if missing.length}
      <p class="row">
        <a class="button" href="#/shopping">Shopping list</a>
        {#if canWait}<button onclick={waitForTrip}>Wait for my next store trip</button>{/if}
      </p>
    {/if}
  </section>
{/if}

<style>
  .needs {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .need {
    padding: 0.45rem 0;
    border-bottom: 1px solid var(--line);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0 0.75rem;
  }
  .name {
    font-weight: 550;
  }
  .state {
    color: var(--muted);
  }
  .need.buy .state {
    color: var(--attention);
    font-weight: 550;
  }
  .need.low .state {
    color: var(--attention);
  }
  .need.have .state {
    color: var(--accent);
  }
  .small.quiet {
    min-height: 36px;
    padding: 0;
  }
</style>
