<script lang="ts">
  import { call, type ClimateInfo, type ProfileAnswers } from '../lib/api';
  import QuestionParts from './QuestionParts.svelte';
  import { QUESTIONS, answered, clear, fromProfile, toSend } from '../lib/questions';
  import { go, refresh } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { setPlanNote } from '../lib/plan-note';

  let { redo = false }: { redo?: boolean } = $props();

  let step = $state(0);
  let a = $state<ProfileAnswers>({});
  let busy = $state(false);
  let error = $state<string | null>(null);
  let loaded = $state(false);
  let climate = $state<ClimateInfo | null>(null);

  $effect(() => {
    if (!redo) {
      loaded = true;
      return;
    }
    call('profile')
      .then((p) => {
        a = fromProfile(p.profile);
        climate = p.climate;
      })
      .catch((e) => (error = errorText(e)))
      .finally(() => (loaded = true));
  });

  const total = QUESTIONS.length;
  const q = $derived(QUESTIONS[step]);
  const lone = $derived(q.parts.length === 1 && q.parts[0].kind === 'single');

  function back() {
    error = null;
    if (step > 0) step--;
    else go(redo ? '#/settings' : '#/');
  }

  function skip() {
    a = clear(q, a);
    if (q.parts.some((p) => p.kind === 'zip')) climate = null;
    next();
  }

  function next() {
    error = null;
    if (step < total - 1) step++;
    else finish();
  }

  async function finish() {
    busy = true;
    try {
      const plan = await call('onboard', { profile: toSend(a) });
      setPlanNote(redo ? 'redo' : 'first', plan);
      refresh();
      go('#/plan');
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="questions" aria-labelledby="q-h">
  {#if !loaded}
    <p class="muted">Loading…</p>
  {:else}
    <p class="muted small progress" aria-live="polite">
      Question {step + 1} of {total}{step === 0 && !redo ? ' · about 3 minutes in all' : ''}
    </p>
    <div class="bar" aria-hidden="true"><span style:width="{((step + 1) / total) * 100}%"></span></div>
    <h1 id="q-h">{q.title}</h1>
    {#if q.help}<p class="muted small">{q.help}</p>{/if}

    {#key step}<QuestionParts {q} bind:a bind:climate onpicked={next} />{/key}

    {#if error}<p role="alert">{error}</p>{/if}
    <div class="nav">
      <button type="button" onclick={back} disabled={busy}>Back</button>
      <button type="button" class="quiet" onclick={skip} disabled={busy}>Not sure</button>
      {#if !lone || answered(q, a) || step === total - 1}
        <button type="button" class="primary" onclick={next} disabled={busy}>
          {step === total - 1 ? 'Show my plan' : 'Next'}
        </button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .questions {
    max-width: 32rem;
    margin: 0 auto;
  }
  .progress {
    margin: 0;
  }
  .bar {
    height: 6px;
    background: var(--surface-2);
    border-radius: 3px;
    margin: 0.3rem 0 1rem;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .nav {
    display: flex;
    gap: 0.5rem;
    margin-top: 1.5rem;
    position: sticky;
    bottom: env(safe-area-inset-bottom);
    background: var(--bg);
    padding: 0.5rem 0;
  }
  .nav .primary {
    margin-left: auto;
  }
</style>
