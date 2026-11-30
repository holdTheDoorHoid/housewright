<script lang="ts">
  // "Was it due?" (D-340): one optional tap on the newest record. Two answers
  // in a row that agree make the task page suggest a new interval; nothing
  // changes by itself.
  import { call, type TaskDetail, type WasDue } from '../lib/api';
  import { toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';

  let {
    completionId,
    answer,
    onsaved,
  }: { completionId: string; answer: WasDue | null; onsaved: (t: TaskDetail) => void } = $props();

  const CHOICES: [WasDue, string][] = [
    ['could_wait', 'Could have waited'],
    ['about_right', 'About right'],
    ['overdue', 'Should have been sooner'],
  ];
  let busy = $state(false);

  async function pick(a: WasDue) {
    if (busy || a === answer) return;
    busy = true;
    try {
      onsaved(await call('was_due', { completion_id: completionId, answer: a }));
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      busy = false;
    }
  }
</script>

<div class="was-due" role="group" aria-labelledby={`wd-${completionId}`} data-testid="was-due">
  <span id={`wd-${completionId}`} class="small">Was it due? <span class="muted">(optional)</span></span>
  <div class="row">
    {#each CHOICES as [k, l] (k)}
      <button type="button" class="small" class:on={answer === k} aria-pressed={answer === k} disabled={busy} onclick={() => pick(k)}
        >{l}</button
      >
    {/each}
  </div>
</div>

<style>
  .was-due {
    margin: 0.5rem 0;
  }
  .was-due .row {
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: 0.3rem;
  }
  .on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
    font-weight: 600;
  }
</style>
