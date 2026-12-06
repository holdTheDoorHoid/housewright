<script lang="ts">
  import Icon from './Icon.svelte';
  // Each topic's icon and colour (D-371), from the binder's set.
  const TOPIC: Record<string, [string, string]> = {
    emergency: ['triangle-alert', 'sec-safety'],
    utilities: ['zap', 'sec-electrical'],
    sizes: ['wrench', 'sec-slate'],
    systems: ['flame', 'sec-heating'],
    outside: ['leaf', 'sec-outside'],
    quirks: ['lightbulb', 'sec-teal'],
    people: ['users', 'sec-slate'],
  };
  const topic = (k: string): [string, string] => TOPIC[k] ?? ['file-text', 'sec-slate'];
  // "Get to know your home" (D-369): the deeper, optional questions that
  // fill in the house binder a few at a time. Topic sections with
  // progress; inside one, a question per screen like the home questions.
  // Each answer is saved the moment it is given, as an ordinary fact,
  // quirk note or contractor, so "Done for now" never loses anything.
  import { call, type DeepAnswer, type DeepQuestion, type DeepQuestions, type NoteAbout } from '../lib/api';
  import { go } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { markSkipped, progressText, skipped, startAt } from '../lib/deep';

  let { section = null }: { section?: string | null } = $props();

  let d = $state<DeepQuestions | null>(null);
  let loadError = $state<string | null>(null);
  let step = $state(0);
  let finished = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let saved = $state<string | null>(null);

  // The answer being written.
  let value = $state('');
  let account = $state('');
  let phone = $state('');
  let whatFor = $state('');
  let room = $state('');
  let about = $state('property');
  let priv = $state(false);

  const sec = $derived(d && section ? (d.sections.find((s) => s.key === section) ?? null) : null);
  const q = $derived<DeepQuestion | null>(sec ? (sec.questions[step] ?? null) : null);
  const many = $derived(q?.kind === 'quirk' || q?.kind === 'facts');

  function reset(question: DeepQuestion | null) {
    error = null;
    value = question && (question.kind === 'fact' || question.kind === 'account') ? (question.fact?.value ?? '') : '';
    account = '';
    phone = '';
    whatFor = '';
    room = '';
    about = 'property';
    priv = question ? question.always_sealed || (question.fact?.sensitive ?? question.private_default) : false;
  }

  call('deep_questions')
    .then((r) => {
      d = r;
      const s = section ? r.sections.find((x) => x.key === section) : null;
      if (s) {
        step = startAt(s);
        reset(s.questions[step] ?? null);
      }
    })
    .catch((e) => (loadError = errorText(e)));

  function move(to: number) {
    saved = null;
    if (!sec) return;
    if (to >= sec.questions.length) {
      finished = true;
      return;
    }
    step = Math.max(0, to);
    reset(sec.questions[step]);
  }

  function back() {
    if (step > 0) move(step - 1);
    else go('#/deep');
  }

  function skip() {
    if (q && !q.answered) markSkipped(q.key);
    move(step + 1);
  }

  function find(key: string): DeepQuestion | undefined {
    return d?.sections.flatMap((s) => s.questions).find((x) => x.key === key);
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!q || busy) return;
    busy = true;
    error = null;
    const key = q.key;
    try {
      const args: DeepAnswer = { key, value };
      if (q.kind === 'account') args.account = account;
      if (q.kind === 'contact') {
        args.phone = phone;
        args.notes = whatFor;
        if (priv) args.sensitive = true;
      }
      if (q.kind === 'facts' && room) args.room_id = room;
      if (q.kind === 'quirk' && about !== 'property') {
        const [kind, id] = about.split(':');
        args.about_kind = kind as NoteAbout;
        args.about_id = id;
      }
      // Private is sent only when the person changed it; otherwise the
      // question's default and the answer's own words decide.
      if (q.kind !== 'account' && q.kind !== 'contact' && !q.always_sealed && priv !== (q.fact?.sensitive ?? q.private_default)) {
        args.sensitive = priv;
      }
      const before = q.notes.length;
      d = await call('deep_answer', args);
      markSkipped(key, false);
      if (many) {
        const after = find(key);
        const added = after && after.notes.length > before ? after.notes[after.notes.length - 1] : null;
        const keep = { room, about };
        reset(after ?? null);
        room = keep.room;
        about = keep.about;
        saved =
          added?.sensitive && !priv
            ? 'Saved. That sounds private, so it is kept for the sealed volume.'
            : 'Saved. Add another, or go on.';
      } else {
        move(step + 1);
        saved = 'Saved.';
      }
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function removeNote(id: string) {
    if (!confirm('Remove this answer?')) return;
    try {
      await call('delete_note', { id });
      d = await call('deep_questions');
    } catch (err) {
      error = errorText(err);
    }
  }

  const skippedCount = $derived(sec ? sec.questions.filter((x) => !x.answered && skipped().has(x.key)).length : 0);
</script>

<section class="deep" aria-labelledby="deep-h">
  {#if loadError}
    <p><a class="back" href="#/more"><Icon name="chevron-left" size={1.1} /><span class="visually-hidden">{'Back to '}</span>More</a></p>
    <h1 id="deep-h">Get to know your home</h1>
    <p role="alert">{loadError}</p>
  {:else if !d}
    <h1 id="deep-h">Get to know your home</h1>
    <p class="muted">Loading…</p>
  {:else if !sec}
    <p><a class="back" href="#/more"><Icon name="chevron-left" size={1.1} /><span class="visually-hidden">{'Back to '}</span>More</a></p>
    <h1 id="deep-h">Get to know your home</h1>
    <p>
      A few questions at a time fill in your house binder: where things are, sizes, ages, the people you call,
      and the quirks only you know. Skip anything. Stop whenever you like: every answer is saved as you go.
    </p>
    <p class="muted small" data-testid="deep-total">{progressText(d.answered, d.total)} answered</p>
    {#if !d.can_edit}
      <p class="muted small">Only an owner or a member can answer these. You can see what is recorded.</p>
    {/if}
    <ul class="list card" aria-label="Topics">
      {#each d.sections as s (s.key)}
        <li class={topic(s.key)[1]}>
          <a href={`#/deep/${s.key}`} data-testid={`deep-section-${s.key}`}>
            <span class="chip"><Icon name={topic(s.key)[0]} /></span>
            <span class="what">
              <span class="title">{s.title}</span>
              <span class="muted small">{s.intro}</span>
              <span class="muted small count" class:done={s.answered === s.total}>
                {s.answered === s.total ? 'All done' : progressText(s.answered, s.total)}
              </span>
            </span>
            <span class="chev"><Icon name="chevron-right" size={1.1} /></span>
          </a>
        </li>
      {/each}
    </ul>
    <p class="small"><a href="#/binder">See the house binder</a></p>
  {:else if finished}
    <h1 id="deep-h">{sec.title}: done</h1>
    <p role="status">
      {#if sec.answered === sec.total}
        That is every question in this topic. Thank you: it is all in your binder now.
      {:else}
        That is the end of this topic. What you answered is in your binder now.
      {/if}
    </p>
    {#if skippedCount > 0}
      <p class="muted small">
        You skipped {skippedCount === 1 ? 'one question' : `${skippedCount} questions`}. They are still here whenever you
        want them.
      </p>
    {/if}
    <p><a class="button primary" href="#/deep">Back to the topics</a></p>
  {:else if q}
    <p class="muted small progress" aria-live="polite">
      {sec.title} · question {step + 1} of {sec.questions.length} · {progressText(sec.answered, sec.total)} answered
    </p>
    <div class="bar" aria-hidden="true"><span style:width="{((step + 1) / sec.questions.length) * 100}%"></span></div>
    <h1 id="deep-h">{q.question}</h1>
    {#if saved}<p class="small" role="status" data-testid="deep-saved">{saved}</p>{/if}

    {#if q.kind === 'fact' || q.kind === 'account'}
      {#if q.fact}
        <p class="small" data-testid="deep-current">
          Recorded: {q.fact.value ?? 'kept private (only the owner can see it)'}
          {#if q.fact.sensitive}<span class="pill">sealed volume</span>{/if}
        </p>
      {/if}
      {#if q.account}<p class="small">Account number recorded <span class="pill">sealed volume</span></p>{/if}
    {:else if q.kind === 'facts' && q.facts.length > 0}
      <ul class="answers" aria-label="Recorded">
        {#each q.facts as f (f.id)}
          <li>{f.label}: {f.value ?? 'kept private'}</li>
        {/each}
      </ul>
    {:else if q.kind === 'quirk' && q.notes.length > 0}
      <ul class="answers" aria-label="Recorded">
        {#each q.notes as n (n.id)}
          <li class="row">
            <span class="grow">
              {n.text ?? 'Private note (only the owner can see it)'}
              {#if n.about !== 'The house'}<span class="muted small"> · {n.about}</span>{/if}
              {#if n.sensitive}<span class="pill">sealed volume</span>{/if}
            </span>
            {#if d.can_edit}<button class="quiet" onclick={() => removeNote(n.id)} aria-label="Remove answer">Remove</button>{/if}
          </li>
        {/each}
      </ul>
    {:else if q.kind === 'contact' && q.contacts.length > 0}
      <ul class="answers" aria-label="Recorded">
        {#each q.contacts as k (k.id)}
          <li><a href={`#/contractor/${k.id}`}>{k.name}</a>{#if k.phone}<span class="muted small"> · {k.phone}</span>{/if}</li>
        {/each}
      </ul>
    {/if}

    {#if d.can_edit}
      <form onsubmit={save} aria-labelledby="deep-h">
        {#if q.kind === 'contact'}
          <label for="deep-name">Name</label>
          <input id="deep-name" bind:value placeholder={q.example} autocomplete="off" />
          <label for="deep-phone">Phone</label>
          <input id="deep-phone" bind:value={phone} type="tel" placeholder="215-555-0100" autocomplete="off" />
          <label for="deep-for">What for (optional)</label>
          <input id="deep-for" bind:value={whatFor} placeholder="Fixed the water heater in 2023" autocomplete="off" />
          <p class="muted small">They go in your contractors and the binder’s “Who to call”.</p>
        {:else if q.kind === 'account'}
          <label for="deep-value">Provider</label>
          <input id="deep-value" bind:value placeholder={q.example} autocomplete="off" />
          <label for="deep-account">Account number (optional)</label>
          <input
            id="deep-account"
            bind:value={account}
            placeholder={q.account ? 'Recorded; type to replace it' : '1234-5678'}
            autocomplete="off"
          />
          <p class="muted small">The account number is kept for the sealed volume only.</p>
        {:else}
          {#if q.kind === 'facts'}
            <label for="deep-room">Room</label>
            <select id="deep-room" bind:value={room}>
              <option value="">The whole house</option>
              {#each d.rooms as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
            </select>
          {:else if q.kind === 'quirk'}
            <label for="deep-about">About</label>
            <select id="deep-about" bind:value={about}>
              <option value="property">The house</option>
              {#each d.rooms as r (r.id)}<option value={`room:${r.id}`}>{r.name}</option>{/each}
              {#each d.things as t (t.id)}<option value={`item:${t.id}`}>{t.name}</option>{/each}
            </select>
          {/if}
          <label for="deep-value">{many ? 'Your answer' : q.label}</label>
          <textarea id="deep-value" bind:value placeholder={q.example} rows="2"></textarea>
        {/if}
        {#if q.always_sealed}
          <label class="check">
            <input type="checkbox" checked disabled />
            Always kept in the sealed volume
          </label>
        {:else if q.kind !== 'account'}
          <label class="check">
            <input type="checkbox" bind:checked={priv} />
            {q.kind === 'contact'
              ? 'Private: print “what for” only in the sealed volume'
              : 'Private: print it only in the sealed volume'}
          </label>
          <p class="muted small">Codes, combinations, passwords and hiding places are always kept sealed.</p>
        {/if}
        <button type="submit" disabled={busy || (!value.trim() && !(q.kind === 'account' && account.trim()))}>
          {many && q.answered ? 'Add another' : 'Save'}
        </button>
      </form>
    {/if}

    {#if error}<p role="alert">{error}</p>{/if}
    <div class="nav">
      <button type="button" onclick={back} disabled={busy}>Back</button>
      <button type="button" class="quiet" onclick={() => go('#/deep')} disabled={busy}>Done for now</button>
      {#if q.answered || !d.can_edit}
        <button type="button" class="primary" onclick={() => move(step + 1)} disabled={busy}>Next</button>
      {:else}
        <button type="button" class="primary" onclick={skip} disabled={busy}>Skip</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .back {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
    min-height: var(--tap);
    font-weight: 600;
  }
  .deep {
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
  .list {
    list-style: none;
    padding: 0.1rem 0.75rem;
    margin: 0 0 1rem;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list a {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    min-height: var(--tap);
    padding: 0.6rem 0;
    color: inherit;
    text-decoration: none;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .what .title {
    font-weight: 700;
  }
  .count.done {
    color: var(--text);
    font-weight: 600;
  }
  .chev {
    color: var(--muted);
    display: inline-flex;
  }
  .answers {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0;
  }
  .answers li {
    border-bottom: 1px solid var(--line);
    padding: 0.3rem 0;
  }
  .grow {
    flex: 1;
  }
  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    font-weight: normal;
  }
  .check input {
    width: auto;
    min-height: 0;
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
