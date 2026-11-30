<script lang="ts">
  // One contractor's page: call or email them, their licence and insurance
  // (with the certificate attached), the jobs they did and what they cost.
  import { call, type ContractorPage, type ContractorJobs } from '../lib/api';
  import { app, go, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { money, COST_KINDS } from '../lib/money';
  import { telHref, mailHref, webHref, openExternal } from '../lib/links';
  import { shortDate as date } from '../lib/format';
  import Attachments from './Attachments.svelte';
  import ContractorForm from './ContractorForm.svelte';

  let { id }: { id: string } = $props();
  let page = $state<ContractorPage | null>(null);
  let error = $state<string | null>(null);
  let editing = $state(false);
  let tick = $state(0);
  let note = $state('');
  let saving = $state(false);

  $effect(() => {
    void app.tick;
    void tick;
    call('contractor', { id })
      .then((p) => (page = p))
      .catch((e) => (error = errorText(e)));
  });

  // Their open jobs, each with its own job link, sent in one message
  // (D-330). Owners and members only; nothing to show otherwise.
  let open_jobs = $state<ContractorJobs | null>(null);
  $effect(() => {
    void app.tick;
    void tick;
    call('contractor_jobs', { id })
      .then((j) => (open_jobs = j))
      .catch(() => (open_jobs = null));
  });
  async function copyJobs() {
    if (!open_jobs?.message) return;
    try {
      await navigator.clipboard.writeText(open_jobs.message);
      toast({ text: 'Copied: every open job and its link.' });
    } catch {
      toast({ text: 'Could not copy here. Open each job and copy its link.' });
    }
  }

  const c = $derived(page?.contractor);
  const tel = $derived(telHref(c?.phone));
  const mail = $derived(mailHref(c?.email));
  const web = $derived(webHref(c?.website));

  async function open(href: string) {
    try {
      await openExternal(href);
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function rate(rating: number | undefined, again: 'yes' | 'no' | '' | undefined) {
    if (!c?.id) return;
    try {
      await call('rate_contractor', {
        id: c.id,
        ...(rating !== undefined ? { rating } : {}),
        ...(again !== undefined ? { would_hire_again: again } : {}),
      });
      tick++;
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function addNote(e: SubmitEvent) {
    e.preventDefault();
    if (!c?.id || !note.trim()) return;
    saving = true;
    try {
      await call('add_contractor_note', { id: c.id, text: note });
      note = '';
      tick++;
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      saving = false;
    }
  }

  async function removeNote(nid: string) {
    if (!confirm('Remove this note for everyone in the household?')) return;
    try {
      await call('remove_contractor_note', { id: nid });
      tick++;
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  const againText = (v: boolean | null) => (v === true ? 'would hire again' : v === false ? 'would not hire again' : '');
  const againValue = (v: boolean | null): 'yes' | 'no' | '' => (v === true ? 'yes' : v === false ? 'no' : '');

  async function remove() {
    if (!c?.id) return;
    if (!confirm(`Remove ${c.name}? The jobs they did stay in the history.`)) return;
    await call('delete_contractor', { id: c.id });
    go('#/contractors');
  }

  const STATE: Record<string, string> = {
    ok: 'Current',
    ending_soon: 'Ends soon',
    ended: 'Ended',
    no_date: 'No end date recorded',
  };
  const kindLabel = (k: string) => COST_KINDS.find(([x]) => x === k)?.[1] ?? k;
</script>

<section aria-labelledby="kp-h">
  <p><a href="#/contractors">← Contractors</a></p>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !page || !c}
    <p class="muted">Loading…</p>
  {:else if editing}
    <h1 id="kp-h">Edit {c.name}</h1>
    <ContractorForm
      start={c}
      onsaved={() => {
        editing = false;
        tick++;
      }}
      oncancel={() => (editing = false)}
    />
  {:else}
    <h1 id="kp-h">{c.name}</h1>
    {#if c.company}<p class="muted">{c.company}</p>{/if}
    {#if c.trades.length}<p>{c.trades.join(', ')}</p>{/if}

    <div class="row actions">
      {#if tel}<button class="primary" onclick={() => open(tel)} data-testid="call">Call {c.phone}</button>{/if}
      {#if mail}<button onclick={() => open(mail)} data-testid="email">Email</button>{/if}
      {#if web}<button class="quiet" onclick={() => open(web)}>Website</button>{/if}
      <button class="quiet" onclick={() => (editing = true)}>Edit</button>
    </div>
    {#if c.service_area}<p class="small muted">Works in: {c.service_area}</p>{/if}
    {#if c.emergency}<p class="small"><span class="pill">Emergency</span> Listed on the binder's first page.</p>{/if}

    <h2>License and insurance</h2>
    <dl class="pairs">
      <dt>License</dt>
      <dd data-testid="licence">
        {#if c.licence}
          {c.licence.number ?? 'Hidden'}{#if c.licence.expires}, ends {date(c.licence.expires)}{/if}
          <span class="pill" class:attention={c.licence.state === 'ended' || c.licence.state === 'ending_soon'}>{STATE[c.licence.state]}</span>
        {:else}<span class="muted">Not recorded</span>{/if}
      </dd>
      <dt>Insurance</dt>
      <dd data-testid="insurance">
        {#if c.insurance}
          {#if c.insurance.number}{c.insurance.number}{#if c.insurance.expires}, {/if}{/if}{#if c.insurance.expires}ends {date(c.insurance.expires)}{/if}
          <span class="pill" class:attention={c.insurance.state === 'ended' || c.insurance.state === 'ending_soon'}>{STATE[c.insurance.state]}</span>
        {:else}<span class="muted">Not recorded</span>{/if}
      </dd>
    </dl>
    {#if (c.licence?.state === 'ending_soon' || c.licence?.state === 'ended' || c.insurance?.state === 'ending_soon' || c.insurance?.state === 'ended')}
      <p class="small">Before they next work on the house, ask for the renewed {c.licence?.state === 'ending_soon' || c.licence?.state === 'ended' ? 'licence' : 'insurance certificate'} and update it here.</p>
    {/if}
    <h3 class="small">Certificate and other papers</h3>
    <Attachments aboutKind="contractor" aboutId={c.id ?? id} items={page.attachments} addLabel="Attach the insurance certificate" onchange={() => tick++} />

    {#if c.notes}
      <h2>Notes</h2>
      <p>{c.notes}{#if c.notes_private} <span class="pill">Kept out of the main binder</span>{/if}</p>
    {/if}

    {#if c.private}
      {@const o = c.private}
      <section class="card private" aria-labelledby="kp-private" data-testid="private">
        <h2 id="kp-private">Your household's view <span class="pill">Household only</span></h2>
        <p class="small muted">
          Seen by the people in your household{#if !o.can_rate} (an owner lets limited members see it){/if}. Never
          printed, never sent to Home Assistant or anywhere else.
        </p>
        <p data-testid="household-score">
          {#if o.average !== null}
            Household score: <strong>{o.average.toFixed(1)} of 5</strong>
            <span class="muted">({o.count} {o.count === 1 ? 'rating' : 'ratings'})</span>
          {:else}
            No ratings yet.
          {/if}
          {#if o.yes || o.no}
            <br /><span class="small">Would hire again: {o.yes} yes, {o.no} no.</span>
          {/if}
        </p>
        {#if o.ratings.length}
          <ul class="ratings small" aria-label="Everyone's ratings">
            {#each o.ratings as r (r.member_id ?? 'earlier')}
              <li>
                <strong>{r.mine ? 'You' : r.name}</strong>:
                {r.rating ? `${r.rating} of 5` : 'not rated'}{#if againText(r.would_hire_again)}, {againText(r.would_hire_again)}{/if}
                {#if r.at}<span class="muted"> · {date(r.at.slice(0, 10))}</span>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if o.can_rate}
          <div class="row mine">
            <div>
              <label for="kp-rating">Your rating</label>
              <select
                id="kp-rating"
                value={o.rating ?? 0}
                onchange={(e) => rate(Number((e.currentTarget as HTMLSelectElement).value), undefined)}
              >
                <option value={0}>Not rated</option>
                <option value={5}>5: excellent</option>
                <option value={4}>4: good</option>
                <option value={3}>3: fine</option>
                <option value={2}>2: poor</option>
                <option value={1}>1: never again</option>
              </select>
            </div>
            <div>
              <label for="kp-again">Would you hire them again?</label>
              <select
                id="kp-again"
                value={againValue(o.my_would_hire_again)}
                onchange={(e) => rate(undefined, (e.currentTarget as HTMLSelectElement).value as 'yes' | 'no' | '')}
              >
                <option value="">Not sure yet</option>
                <option value="yes">Yes</option>
                <option value="no">No</option>
              </select>
            </div>
          </div>
        {/if}
        <h3>Notes</h3>
        {#if o.notes.length === 0}<p class="small muted">No notes yet.</p>{/if}
        <ul class="notes">
          {#each o.notes as n, i (n.id ?? `earlier-${i}`)}
            <li data-testid="household-note">
              <p>{n.text}</p>
              <p class="small muted">
                {#if n.by}{n.by}{#if n.at}, {date(n.at.slice(0, 10))}{/if}{:else}Saved before notes had authors{/if}
                {#if n.can_remove && n.id}
                  <button class="quiet small" onclick={() => removeNote(n.id ?? '')}>Remove</button>
                {/if}
              </p>
            </li>
          {/each}
        </ul>
        {#if o.can_rate}
          <form class="stack" onsubmit={addNote}>
            <label for="kp-note">Add a note for your household</label>
            <textarea id="kp-note" bind:value={note} placeholder="Quotes, how it went"></textarea>
            <p><button type="submit" disabled={saving || !note.trim()}>Add note</button></p>
          </form>
        {/if}
      </section>
    {/if}

    {#if c.look_up?.length}
      <section aria-labelledby="kp-look">
        <h2 id="kp-look">Look them up</h2>
        <div class="row actions">
          {#each c.look_up as l (l.site)}
            <button class="quiet" onclick={() => open(l.url)} data-testid={`look-up-${l.site}`}>{l.label}</button>
          {/each}
        </div>
        <p class="small muted">
          Opens a search for {c.company || c.name}{#if c.service_area} in {c.service_area}{/if} on that site, outside
          Housewright. The site sees what was searched for; nothing is fetched or saved here.
        </p>
      </section>
    {/if}

    {#if open_jobs?.jobs.length}
      <section class="card" data-testid="open-jobs" aria-labelledby="kp-open">
        <h2 id="kp-open">Open jobs with a link</h2>
        <ul class="small">
          {#each open_jobs.jobs as j (j.link_id)}
            <li><a href={`#/task/${j.task_id}`}>{j.task_title}</a> <span class="muted">· link works until {date(j.expires.slice(0, 10))}</span></li>
          {/each}
        </ul>
        {#if open_jobs.message}
          <p>
            <button onclick={copyJobs} data-testid="copy-jobs">Copy all their job links</button>
          </p>
          <p class="small muted">
            One message with each job's own link, to send by text or email. Each link still shows only its own job,
            never the others, your tenants or your other things. A task on something you marked private is called
            “A job” in the message.
          </p>
        {/if}
      </section>
    {/if}

    <h2>Jobs</h2>
    {#if page.jobs.length === 0}
      <p class="muted small">
        None yet. After you mark a job done, choose “Add details”, then “Who did it”, to link it here.
      </p>
    {:else}
      <p data-testid="contractor-total">
        {page.jobs.length} {page.jobs.length === 1 ? 'job' : 'jobs'}, <strong>{money(c.spent ?? 0, page.currency)}</strong> in all.
      </p>
      <ul class="stack jobs">
        {#each page.jobs as j (j.completion_id)}
          <li class="card" data-testid="job">
            <div class="row">
              <a class="grow" href={`#/task/${j.task_id}`}>{j.task_title}</a>
              <strong>{j.total ? money(j.total, page.currency) : ''}</strong>
            </div>
            <div class="small muted">
              {date(j.at.slice(0, 10))}{#if j.item_name} · {#if j.item_id}<a href={`#/thing/${j.item_id}`}>{j.item_name}</a>{:else}{j.item_name}{/if}{/if}{#if j.room_name} · {j.room_name}{/if}
            </div>
            {#if j.costs.length > 1}
              <div class="small muted">{j.costs.map((l) => `${kindLabel(l.kind)} ${money(l.minor, l.currency)}`).join(', ')}</div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    <p><button class="quiet" onclick={remove}>Remove this contractor</button></p>
  {/if}
</section>

<style>
  .actions {
    flex-wrap: wrap;
    margin: 0.75rem 0;
  }
  .pairs {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.4rem 1rem;
  }
  .pairs dt {
    color: var(--muted);
  }
  .pairs dd {
    margin: 0;
  }
  .private {
    background: var(--surface-2);
    margin: 1rem 0;
  }
  .private h2 {
    margin-top: 0;
  }
  .ratings,
  .notes {
    list-style: none;
    padding: 0;
  }
  .notes li {
    border-top: 1px solid var(--line);
    padding: 0.4rem 0;
  }
  .notes p {
    margin: 0.2rem 0;
  }
  .mine {
    flex-wrap: wrap;
    gap: 1rem;
    margin: 0.5rem 0;
  }
  .jobs {
    list-style: none;
    padding: 0;
  }
  .grow {
    flex: 1;
  }
</style>
