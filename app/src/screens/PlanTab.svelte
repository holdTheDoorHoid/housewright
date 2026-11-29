<script lang="ts">
  // Plan: every task in one place, switched on or suggested, with how often
  // and whose it is (owner-approved navigation, 2026-11-29). Before, the
  // full list was reachable only through "See everything we suggested".
  import { call, type StartingPlan } from '../lib/api';
  import { app, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { saveFile } from '../lib/files';
  import Suggested from './Suggested.svelte';

  let plan = $state<StartingPlan | null>(null);
  let error = $state<string | null>(null);
  let view = $state<'on' | 'suggested'>('on');

  $effect(() => {
    void app.tick;
    call('starting_plan')
      .then((p) => {
        plan = p;
        error = null;
      })
      .catch((e) => (error = errorText(e)));
  });

  async function calendar() {
    try {
      await saveFile('calendar_ics', { months: 12 }, 'housewright-next-12-months.ics', 'text/calendar');
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }
</script>

<section aria-labelledby="plan-h">
  <h1 id="plan-h">Plan</h1>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !plan}
    <p class="muted">Loading…</p>
  {:else}
    <div class="seg" role="group" aria-label="Which tasks">
      <button type="button" aria-pressed={view === 'on'} onclick={() => (view = 'on')}
        >Switched on ({plan.switched_on.length})</button
      >
      <button type="button" aria-pressed={view === 'suggested'} onclick={() => (view = 'suggested')}
        >Suggested ({plan.suggested_count})</button
      >
    </div>
    {#if view === 'on'}
      {#if plan.switched_on.length === 0}
        <p class="muted">Nothing is switched on yet. Look at what is suggested, or add a thing on the House tab.</p>
      {:else}
        <ul class="list card" data-testid="plan-on">
          {#each plan.switched_on as t (t.card.id)}
            <li>
              <a href={`#/task/${t.card.id}`}>
                <span class="title">{t.card.title}</span>
                <span class="muted small"
                  >{t.card.schedule_text}{t.card.state === 'paused' ? ' · Paused' : ''}{t.card.owner_name
                    ? ` · ${t.card.owner_name}`
                    : ''}</span
                >
              </a>
            </li>
          {/each}
        </ul>
      {/if}
      <p class="muted small">
        <button class="quiet" onclick={calendar}>Download the next 12 months for your calendar</button>
      </p>
    {:else}
      <Suggested embedded />
    {/if}
  {/if}
</section>

<style>
  .seg {
    display: inline-flex;
    margin-bottom: 0.9rem;
    border: 1px solid var(--control-line, var(--line));
    border-radius: 999px;
    overflow: hidden;
  }
  .seg button {
    min-height: var(--tap);
    padding: 0 1rem;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: inherit;
  }
  .seg button[aria-pressed='true'] {
    background: var(--accent);
    color: var(--accent-text);
    font-weight: 600;
  }
  .list {
    list-style: none;
    padding: 0.2rem 1rem;
    margin: 0;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list a {
    display: flex;
    flex-direction: column;
    justify-content: center;
    min-height: var(--tap);
    padding: 0.45rem 0;
    color: inherit;
    text-decoration: none;
  }
  .title {
    font-weight: 600;
  }
</style>
