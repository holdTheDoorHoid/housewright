<script lang="ts">
  import { openExternal } from '../lib/links';
  import { call, type TaskDetail } from '../lib/api';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { dueText, placeText, when, everyText } from '../lib/format';
  import { markDone, errorText } from '../lib/actions';
  import { resync } from '../lib/reminders';
  import Reschedule from './Reschedule.svelte';
  import CompletionDetails from './CompletionDetails.svelte';
  import Needs from './Needs.svelte';
  import WasDueAsk from './WasDue.svelte';
  import Turns from './Turns.svelte';
  import DueBar from './DueBar.svelte';
  import { money } from '../lib/money';
  import { attachmentUrl, addToCalendar } from '../lib/files';

  let { id, sheet }: { id: string; sheet?: 'reschedule' | 'details' } = $props();
  let t = $state<TaskDetail | null>(null);
  let error = $state<string | null>(null);
  let rescheduling = $state(false);
  let detailsFor = $state<string | null>(null);
  let turning = $state(false);
  let thumbs = $state<Record<string, string>>({});

  $effect(() => {
    void app.tick;
    call('task', { id })
      .then((d) => {
        t = d;
        error = null;
      })
      .catch((e) => (error = errorText(e)));
  });
  $effect(() => {
    if (sheet === 'reschedule') rescheduling = true;
  });
  // "Add details" from the Done toast opens the newest record's form.
  let opened = false;
  $effect(() => {
    if (sheet === 'details' && t && !opened) {
      opened = true;
      detailsFor = t.completions.find((c) => !c.voided)?.id ?? null;
    }
  });
  $effect(() => {
    for (const c of t?.completions ?? []) {
      for (const a of c.attachments) {
        if (a.has_thumb && !thumbs[a.id]) {
          attachmentUrl(a.id, a.media_type, true).then((u) => (thumbs[a.id] = u)).catch(() => {});
        }
      }
    }
  });

  async function setUnit(unit: string) {
    try {
      await call('review', { id, action: 'set_unit', unit: unit || undefined });
      refresh();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }
  // Learn the interval (D-340).
  let deciding = $state(false);
  async function decide(accept: boolean) {
    if (!t?.interval_suggestion || deciding) return;
    const s = t.interval_suggestion;
    deciding = true;
    try {
      t = await call('decide_interval', { task_id: id, accept });
      toast({ text: accept ? `Now every ${s.every}.` : `Kept every ${s.now}. We'll ask again only if it keeps happening.` }, 4000);
      refresh();
      resync();
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      deciding = false;
    }
  }
  const newest = $derived(t?.completions.find((x) => !x.voided)?.id ?? null);

  async function setActive(active: boolean) {
    await call('set_active', { id, active });
    refresh();
    resync();
  }
</script>

{#if error}
  <p role="alert">{error}</p>
{:else if t}
  {@const c = t.card}
  <article>
    <p><a href="#/">← Today</a></p>
    <h1>{c.title}</h1>
    <p class="muted">
      {#if c.item_id}<a href={`#/thing/${c.item_id}`}>{placeText(c)}</a>{:else}{placeText(c)}{/if}
    </p>
    <p class="row">
      <DueBar card={c} />
      <span>{dueText(c)}</span>
      <span class="pill">{c.priority_label}</span>
      {#if c.minutes}<span class="pill">about {c.minutes} min</span>{/if}
    </p>
    <p class="muted small">
      Repeats: {everyText(c.schedule_text)}. Owner: {c.owner_name}{#if t.next_turn}, then {t.next_turn} (taking turns){/if}.
      {#if c.active && (app.status?.me?.role === 'owner' || app.status?.me?.role === 'member')}
        <button class="quiet small inline-link" data-testid="turns-open" onclick={() => (turning = !turning)}
          >{t.turns?.length ? 'Change turns' : 'Take turns'}</button
        >
      {/if}
    </p>
    {#if turning}
      <Turns taskId={id} turns={t.turns ?? []} onsaved={(d) => (t = d)} onclose={() => (turning = false)} />
    {/if}
    {#if t.units?.length}
      <!-- Which unit this is for (D-326): from its room unless chosen here. -->
      <p class="small unit">
        <label for="task-unit">Unit</label>
        <select id="task-unit" data-testid="task-unit" value={t.unit_set ?? ''} onchange={(e) => setUnit(e.currentTarget.value)}>
          <option value="">{c.unit_name && !t.unit_set ? `From its room (${c.unit_name})` : 'From its room, or the whole building'}</option>
          {#each t.units as u (u.id)}<option value={u.id}>{u.name}</option>{/each}
        </select>
      </p>
    {/if}

    {#if !c.active}
      <div class="card">
        <p>This is a suggestion and is switched off.</p>
        <button class="primary" onclick={() => setActive(true)}>Switch on</button>
      </div>
    {:else if c.state === 'paused' || c.state === 'not_applicable'}
      <div class="card">
        <p>This is {c.state === 'paused' ? 'paused' : 'marked not applicable'}.</p>
        <button
          onclick={async () => {
            await call('review', { id, action: 'resume' });
            refresh();
            resync();
          }}>Bring it back</button
        >
      </div>
    {:else}
      <div class="row actions">
        <button class="primary big" onclick={() => markDone(c).catch((e) => toast({ text: errorText(e) }))}
          >Done</button
        >
        <button class="big" onclick={() => (rescheduling = !rescheduling)}>Reschedule</button>
      </div>
      {#if c.due}
        <p>
          <button class="quiet" data-testid="add-to-calendar" onclick={() => addToCalendar(c).catch((e) => toast({ text: errorText(e) }))}
            >Add to my calendar</button
          >
        </p>
      {/if}
      {#if rescheduling}
        <Reschedule
          card={c}
          interval={t.interval}
          storeTrip={t.needs.some((n) => n.status === 'buy' && !n.optional)}
          onclose={() => (rescheduling = false)}
        />
      {:else if c.needs_review}
        <p class="pill attention">Moved {c.snooze_count} times. Tap Reschedule for other options.</p>
      {/if}
      {#if t.interval_suggestion}
        {@const s = t.interval_suggestion}
        <div class="card suggest" data-testid="interval-suggestion">
          <p>
            {s.answers === 2 ? 'Twice in a row' : `${s.answers} times in a row`} you said it {s.longer
              ? 'could have waited'
              : 'should have been sooner'}. Every {s.every} instead of every {s.now}?
          </p>
          {#if app.status?.me?.role === 'owner' || app.status?.me?.role === 'member'}
            <div class="row">
              <button class="primary" disabled={deciding} onclick={() => decide(true)}>Change to every {s.every}</button>
              <button disabled={deciding} onclick={() => decide(false)}>Keep every {s.now}</button>
            </div>
          {:else}
            <p class="muted small">The owner can change how often this comes round.</p>
          {/if}
        </div>
      {/if}
    {/if}

    {#if t.why}
      <h2>Why it matters</h2>
      <p>{t.why}</p>
      {#if t.source}<p class="muted small" data-testid="task-source">Source: {t.source}{#if t.source_link}
          · <button type="button" class="quiet srclink" onclick={() => t?.source_link && openExternal(t.source_link)}>the manufacturer’s page</button>{/if}</p>{/if}
    {/if}

    <Needs
      taskId={id}
      needs={t.needs ?? []}
      waiting={t.waiting_for_store ?? false}
      canWait={c.active && c.state !== 'paused' && c.state !== 'not_applicable'}
    />

    {#if t.steps.length}
      <h2>Steps</h2>
      <ol class="steps">
        {#each t.steps as s, i (i)}<li>{s}</li>{/each}
      </ol>
    {/if}

    {#if app.status?.me?.role !== 'limited'}
      <p class="small"><a href={`#/joblink/${t.card.id}`} data-testid="job-link">Send this job to a contractor</a></p>
    {/if}

    <h2>Done before</h2>
    {#if t.completions.length === 0}
      <p class="muted">Not recorded yet.</p>
    {:else}
      <ul class="stack history">
        {#each t.completions as h (h.id)}
          <li class="card" class:voided={h.voided}>
            <div>{when(h.at)} · {h.by_name}{h.voided ? ' · undone' : ''}</div>
            {#if h.contractor_id}<div class="small">Done by <a href={`#/contractor/${h.contractor_id}`}>{h.contractor_name ?? 'a contractor'}</a></div>{/if}
            {#if h.via_link}<div class="small muted" data-testid="via-link">Reported {h.via_link}, confirmed by {h.by_name}</div>{/if}
            {#each h.notes as n, i (i)}<div class="muted">{n}</div>{/each}
            {#if t.asks_was_due && h.id === newest}
              <WasDueAsk completionId={h.id} answer={h.was_due ?? null} onsaved={(d) => (t = d)} />
            {:else if h.was_due && !h.voided}
              <div class="small muted">
                {h.was_due === 'could_wait' ? 'Could have waited' : h.was_due === 'overdue' ? 'Should have been sooner' : 'Was about right'}
              </div>
            {/if}
            {#if h.cost_total !== null || h.values.length || h.attachments.length}
              <div class="extras small">
                {#if h.cost_total !== null}<span>Cost {money(h.cost_total, app.status?.currency ?? 'USD')}</span>{/if}
                {#each h.values as v (v.key)}<span>{v.label}: {v.sensitive ? 'hidden' : v.value.replaceAll('_', ' ')}</span>{/each}
              </div>
              {#if h.attachments.length}
                <div class="row">
                  {#each h.attachments as a (a.id)}
                    {#if thumbs[a.id]}<img class="mini" src={thumbs[a.id]} alt={a.name} />{/if}
                  {/each}
                </div>
              {/if}
            {/if}
            {#if !h.voided}
              {#if detailsFor === h.id}
                <CompletionDetails
                  completion={h}
                  fields={t.completion_fields}
                  onsaved={(d) => {
                    t = d;
                    refresh();
                  }}
                  onclose={() => (detailsFor = null)}
                />
              {:else}
                <button class="quiet" onclick={() => (detailsFor = h.id)}>Add a note, photo or cost</button>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if c.active}
      <p><button class="quiet" onclick={() => setActive(false)}>Switch this task off</button></p>
    {/if}
  </article>
{:else}
  <p class="muted">Loading…</p>
{/if}

<style>
  .inline-link {
    min-height: auto;
    padding: 0 0.25rem;
  }
  .suggest {
    margin: 1rem 0;
  }
  .unit {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .actions {
    margin: 1rem 0;
  }
  .big {
    flex: 1;
    min-height: 56px;
    font-size: 1.05rem;
  }
  .steps li {
    margin: 0.35rem 0;
  }
  .history {
    padding: 0;
    list-style: none;
  }
  .voided {
    opacity: 0.6;
  }
  .extras {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    color: var(--muted);
  }
  .mini {
    width: 64px;
    height: 64px;
    object-fit: cover;
    border-radius: 8px;
  }
  .srclink {
    min-height: 0;
    padding: 0;
  }
</style>
