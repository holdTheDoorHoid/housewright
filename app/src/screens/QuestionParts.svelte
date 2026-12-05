<script lang="ts">
  // The answer controls of one home question (D-24, D-65), shared by the
  // questions walk-through and Home details, which opens one at a time
  // (D-368).
  import type { ClimateInfo, ProfileAnswers } from '../lib/api';
  import type { Part, Question } from '../lib/questions';
  import ZipField from './ZipField.svelte';

  let {
    q,
    a = $bindable({}),
    climate = $bindable(null),
    onpicked,
  }: {
    q: Question;
    a?: ProfileAnswers;
    climate?: ClimateInfo | null;
    /** A single-choice question with one part was just given an answer. */
    onpicked?: () => void;
  } = $props();

  const PETS: [boolean, string][] = [
    [true, 'Yes'],
    [false, 'No'],
  ];
  const lone = $derived(q.parts.length === 1 && q.parts[0].kind === 'single');

  function pick(p: Part & { kind: 'single' }, value: string) {
    const cur = (a as Record<string, unknown>)[p.key];
    a = { ...a, [p.key]: cur === value ? undefined : value };
    if (lone && cur !== value) onpicked?.();
  }

  function toggle(p: Part & { kind: 'multi' }, value: string) {
    const cur = (a[p.key] ?? []) as string[];
    const nextVals = cur.includes(value) ? cur.filter((v) => v !== value) : [...cur, value];
    a = { ...a, [p.key]: nextVals };
  }

  function tick(key: string) {
    const f = { ...(a.features ?? {}) };
    f[key] = !f[key];
    a = { ...a, features: f };
  }

  function count(key: 'adults' | 'children' | 'older_adults', delta: number) {
    const people = { ...(a.people ?? {}) };
    const v = Math.max(0, Math.min(20, (people[key] ?? 0) + delta));
    people[key] = v;
    a = { ...a, people };
  }
</script>

{#each q.parts as p, i (i)}
  {#if p.kind === 'single'}
    {#if p.label}<h2>{p.label}</h2>{/if}
    <div class="options" role="group" aria-label={p.label ?? q.title}>
      {#each p.options as [value, label] (value)}
        <button
          type="button"
          class="option"
          aria-pressed={(a as Record<string, unknown>)[p.key] === value}
          onclick={() => pick(p, value)}>{label}</button
        >
      {/each}
    </div>
  {:else if p.kind === 'multi'}
    <div class="options" role="group" aria-label={q.title}>
      {#each p.options as [value, label] (value)}
        <button
          type="button"
          class="option"
          aria-pressed={((a[p.key] ?? []) as string[]).includes(value)}
          onclick={() => toggle(p, value)}>{label}</button
        >
      {/each}
    </div>
  {:else if p.kind === 'checklist'}
    <div class="options grid" role="group" aria-label={q.title}>
      {#each p.options as [value, label] (value)}
        <button type="button" class="option" aria-pressed={!!a.features?.[value]} onclick={() => tick(value)}
          >{label}</button
        >
      {/each}
    </div>
  {:else if p.kind === 'zip'}
    <ZipField bind:value={() => a.zip ?? '', (v) => (a = { ...a, zip: v })} bind:climate />
  {:else if p.kind === 'count'}
    <div class="row count">
      <span class="count-label" id={`c-${p.key}`}>{p.label}</span>
      <button type="button" aria-label={`Fewer ${p.label.toLowerCase()}`} onclick={() => count(p.key, -1)}>−</button>
      <span class="count-value" aria-labelledby={`c-${p.key}`}>{a.people?.[p.key] ?? '–'}</span>
      <button type="button" aria-label={`More ${p.label.toLowerCase()}`} onclick={() => count(p.key, 1)}>+</button>
    </div>
  {:else if p.kind === 'pets'}
    <h2>Pets?</h2>
    <div class="options row" role="group" aria-label="Pets">
      {#each PETS as [v, label] (label)}
        <button
          type="button"
          class="option"
          aria-pressed={a.people?.pets === v}
          onclick={() => (a = { ...a, people: { ...(a.people ?? {}), pets: a.people?.pets === v ? undefined : v } })}
          >{label}</button
        >
      {/each}
    </div>
  {/if}
{/each}

<style>
  .options {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .options.grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
  }
  .options.row {
    flex-direction: row;
  }
  .option {
    justify-content: flex-start;
    text-align: left;
    padding: 0.55rem 1rem;
    line-height: 1.25;
  }
  .option[aria-pressed='true'] {
    background: var(--accent-soft);
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .count {
    margin: 0.5rem 0;
  }
  .count-label {
    flex: 1;
    font-weight: 550;
  }
  .count-value {
    min-width: 2rem;
    text-align: center;
  }
</style>
