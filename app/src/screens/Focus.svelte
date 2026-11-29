<script lang="ts">
  // "Do one now": one task, its steps one at a time, an optional timer.
  // For people a list stops rather than starts (feature review, 2026-11-29):
  // no list, no counts, no sound; "not this one" is always there.
  import { call, type Card, type TaskDetail } from '../lib/api';
  import { markDone, errorText } from '../lib/actions';
  import { toast } from '../lib/state.svelte';
  import { placeText } from '../lib/format';

  let { cards, onclose }: { cards: Card[]; onclose: () => void } = $props();

  let index = $state(0);
  let doneIds = $state<string[]>([]);
  const remaining = $derived(cards.filter((c) => !doneIds.includes(c.id)));
  let detail = $state<TaskDetail | null>(null);
  let step = $state(-1); // -1: the overview; 0..n-1: one step at a time
  let finished = $state(false);
  let busy = $state(false);

  // Timer: minutes left, counting down once a second while running.
  let secondsLeft = $state<number | null>(null);
  let timer: ReturnType<typeof setInterval> | null = null;
  function startTimer(minutes: number) {
    stopTimer();
    secondsLeft = minutes * 60;
    timer = setInterval(() => {
      if (secondsLeft !== null && secondsLeft > 0) secondsLeft -= 1;
      if (secondsLeft === 0) stopTimer();
    }, 1000);
  }
  function stopTimer() {
    if (timer) clearInterval(timer);
    timer = null;
  }
  $effect(() => () => stopTimer());

  const card = $derived(remaining[index] ?? null);
  $effect(() => {
    const c = card;
    detail = null;
    step = -1;
    secondsLeft = null;
    stopTimer();
    if (c) {
      call('task', { id: c.id })
        .then((d) => (detail = d))
        .catch(() => (detail = null));
    }
  });

  function notThisOne() {
    if (index + 1 < remaining.length) index += 1;
    else index = 0;
  }

  async function done() {
    if (!card) return;
    busy = true;
    try {
      await markDone(card);
      stopTimer();
      doneIds = [...doneIds, card.id];
      finished = true;
    } catch (e) {
      toast({ text: errorText(e) });
    } finally {
      busy = false;
    }
  }

  function another() {
    finished = false;
    if (index >= remaining.length) index = 0;
  }

  const steps = $derived(detail?.steps ?? []);
  const clock = $derived(
    secondsLeft === null ? '' : `${Math.floor(secondsLeft / 60)}:${String(secondsLeft % 60).padStart(2, '0')}`,
  );
</script>

<div class="card focus" role="dialog" aria-labelledby="focus-h" data-testid="focus">
  {#if finished}
    <h2 id="focus-h">Done. That's one.</h2>
    <p class="muted">That counts. You can stop here.</p>
    <div class="row">
      {#if remaining.length > 0}<button onclick={another}>Another one</button>{/if}
      <button class="primary" onclick={onclose}>That's enough for now</button>
    </div>
  {:else if !card}
    <h2 id="focus-h">Nothing needs doing right now.</h2>
    <button class="primary" onclick={onclose}>Back to Today</button>
  {:else}
    <p class="muted small">Just this one</p>
    <h2 id="focus-h">{card.title}</h2>
    {#if placeText(card)}<p class="muted">{placeText(card)}</p>{/if}

    {#if step < 0}
      {#if card.minutes}<p>About {card.minutes} minutes.</p>{/if}
      {#if detail?.needs?.length}
        <p class="small">
          You'll need: {detail.needs.map((n) => n.name).join(', ')}.
        </p>
      {/if}
      {#if steps.length}
        <button class="primary big" onclick={() => (step = 0)}>Start: step 1 of {steps.length}</button>
      {/if}
    {:else}
      <p class="muted small" aria-live="polite">Step {step + 1} of {steps.length}</p>
      <p class="step" data-testid="focus-step">{steps[step]}</p>
      <div class="row">
        {#if step > 0}<button onclick={() => (step -= 1)}>Back</button>{/if}
        {#if step + 1 < steps.length}
          <button class="primary" onclick={() => (step += 1)}>Next step</button>
        {/if}
      </div>
    {/if}

    <div class="timer">
      {#if secondsLeft === null}
        <button class="quiet" onclick={() => startTimer(card.minutes && card.minutes <= 60 ? card.minutes : 10)}>
          Start a {card.minutes && card.minutes <= 60 ? card.minutes : 10}-minute timer
        </button>
      {:else if secondsLeft > 0}
        <span class="clock" aria-live="off">{clock}</span>
        <button class="quiet" onclick={() => (stopTimer(), (secondsLeft = null))}>Stop timer</button>
      {:else}
        <span>Time's up. Finished, or keep going? Either is fine.</span>
      {/if}
    </div>

    <div class="row end">
      <button class="primary big" disabled={busy} onclick={done}>Done</button>
      <button disabled={busy} onclick={notThisOne}>{remaining.length > 1 ? 'Not this one' : 'Not now'}</button>
      <button class="quiet" onclick={onclose}>Close</button>
    </div>
  {/if}
</div>

<style>
  .focus {
    display: grid;
    gap: 0.6rem;
    padding: 1.2rem;
  }
  .focus h2 {
    margin: 0;
    font-size: 1.5rem;
  }
  .step {
    font-size: 1.25rem;
    line-height: 1.5;
    margin: 0.4rem 0;
  }
  .big {
    min-height: 56px;
  }
  .timer {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    min-height: var(--tap);
  }
  .clock {
    font-size: 1.6rem;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }
  .end {
    margin-top: 0.4rem;
  }
</style>
