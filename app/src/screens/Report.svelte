<script lang="ts">
  // One problem report or job update (Phase 12). Everything the sender
  // wrote is shown as text; their photos were decoded and saved again on
  // this household's device before anyone sees them. Nothing changes the
  // plan until someone here chooses to: make a task, send an update,
  // confirm a job, or close it.
  import { call, ApiFailure, type ReportDetail, type ReportStatus, type ContractorInfo, type Member } from '../lib/api';
  import { app, go, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { when } from '../lib/format';
  import { attachmentUrl } from '../lib/files';

  let { id }: { id: string } = $props();
  let r = $state<ReportDetail | null>(null);
  let error = $state<string | null>(null);
  let photos = $state<Record<string, string>>({});
  let members = $state<Member[]>([]);
  let contractors = $state<ContractorInfo[]>([]);
  let mode = $state<'task' | 'update' | null>(null);
  let title = $state('');
  let owner = $state('');
  let contractor = $state('');
  let message = $state('');
  let status = $state<ReportStatus>('scheduled');

  $effect(() => {
    call('report', { id })
      .then((d) => {
        r = d;
        for (const p of d.photo_ids) attachmentUrl(p, 'image/jpeg', true).then((u) => (photos[p] = u)).catch(() => {});
      })
      .catch((e) => (error = errorText(e)));
    call('members').then((m) => {
      members = m;
      owner = app.status?.me?.id ?? m[0]?.id ?? '';
    });
    call('contractors').then((c) => (contractors = c));
  });

  async function act<T>(f: () => Promise<T>) {
    try {
      await f();
      refresh();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function toTask(e: SubmitEvent) {
    e.preventDefault();
    await act(async () => {
      r = await call('report_to_task', {
        id,
        title: title || undefined,
        owner_id: owner || undefined,
        contractor_id: contractor || undefined,
        message: message || undefined,
      });
      mode = null;
      message = '';
      toast({ text: 'Added to the plan. They will see "Scheduled".' });
    });
  }

  async function update(e: SubmitEvent) {
    e.preventDefault();
    await act(async () => {
      r = await call('report_status', { id, status, text: message || undefined });
      mode = null;
      message = '';
      toast({ text: 'Sent.' });
    });
  }

  async function confirmJob() {
    try {
      r = await call('confirm_job', { id });
      toast({ text: 'Recorded as done, via their link.' });
      refresh();
    } catch (e) {
      if (e instanceof ApiFailure && e.code === 'already_confirmed') {
        if (!confirm(`${e.message}\n\nRecord it as done again?`)) return;
        await act(async () => {
          r = await call('confirm_job', { id, again: true });
          toast({ text: 'Recorded as done again, via their link.' });
        });
      } else toast({ text: errorText(e) });
    }
  }

  async function remove() {
    if (!confirm('Delete this report? Use this for spam; for a real report, close it instead so the sender sees.')) return;
    await act(async () => {
      await call('delete_report', { id });
      go('#/reports');
    });
  }

  const pref = { text: 'Text message', call: 'Phone call', email: 'Email', link_only: 'Through the link only' };
  const urgencyText = { emergency: 'They said it is an emergency', soon: 'Soon, in the next few days', whenever: 'Whenever is convenient' };
</script>

<section aria-labelledby="r-h">
  <p><a href="#/reports">← Problem reports</a></p>
  {#if error}
    <p role="alert">{error}</p>
  {:else if r}
    <h1 id="r-h">{r.kind === 'job' ? `Job update from ${r.link_label}` : 'Problem report'}</h1>
    <p class="small muted">
      {r.property_name}{r.unit_name ? `, ${r.unit_name}` : ''} · {when(r.received_at)} · <span class="pill">{r.status_label}</span>
    </p>
    <div class="card">
      {#if r.item_id && r.item_name}
        <p data-testid="report-thing"><strong>About:</strong> <a href={`#/thing/${r.item_id}`}>{r.item_name}</a> <span class="muted small">(from its sticker)</span></p>
      {/if}
      {#if r.area}<p><strong>Where:</strong> {r.area}</p>{/if}
      {#if r.kind === 'report'}<p><strong>How soon:</strong> {urgencyText[r.urgency]}</p>{/if}
      {#if r.done}<p><strong>They say the job is done.</strong></p>{/if}
      <p class="message" data-testid="report-text">{r.text}</p>
      {#if r.photo_ids.length}
        <div class="row">
          {#each r.photo_ids as p (p)}
            {#if photos[p]}<img class="photo" src={photos[p]} alt="Sent with the report" />{/if}
          {/each}
        </div>
      {/if}
      {#if r.name || r.contact}
        <p class="small">
          From {r.name ?? 'someone who left no name'}{r.contact ? `, ${r.contact}` : ''}{r.contact_pref ? ` (prefers: ${pref[r.contact_pref]})` : ''}
        </p>
      {/if}
      <p class="small muted">Sent through a link. Check anything surprising with them directly before acting on it.</p>
    </div>

    {#if r.task_id}
      <p>On the plan: <a href={`#/task/${r.task_id}`}>{r.task_title ?? 'the task'}</a></p>
    {/if}
    {#if r.kind === 'job' && r.done && !r.completion_id && r.job_task_id}
      <div class="card">
        <p>Confirm the job is done? It is recorded as done by {r.contractor_name ?? 'them'}, via their link, with their notes and photos.</p>
        <button class="primary" onclick={confirmJob} data-testid="confirm-job">Confirm it is done</button>
      </div>
    {/if}

    <div class="row actions">
      {#if r.kind === 'report' && !r.task_id && r.status !== 'closed'}
        <button class="primary" onclick={() => (mode = 'task')} data-testid="make-task">Make it a task</button>
      {/if}
      {#if r.link_active}<button onclick={() => (mode = 'update')} data-testid="send-update">Send an update</button>{/if}
      <button class="quiet" onclick={remove}>Delete</button>
    </div>

    {#if mode === 'task'}
      <form class="card" onsubmit={toTask}>
        <label for="t-title">What to do</label>
        <input id="t-title" bind:value={title} placeholder={r.area ? `${r.area}: ${r.text.slice(0, 40)}` : r.text.slice(0, 50)} />
        <label for="t-owner">Who follows it up</label>
        <select id="t-owner" bind:value={owner}>
          {#each members as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
        </select>
        <label for="t-con">Contractor (optional)</label>
        <select id="t-con" bind:value={contractor}>
          <option value="">Nobody yet</option>
          {#each contractors as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
        <label for="t-msg">A message back (optional)</label>
        <input id="t-msg" bind:value={message} placeholder="A plumber is booked for Thursday morning." maxlength="1000" />
        <p class="row"><button class="primary" type="submit">Add to the plan</button> <button type="button" class="quiet" onclick={() => (mode = null)}>Cancel</button></p>
      </form>
    {:else if mode === 'update'}
      <form class="card" onsubmit={update}>
        <label for="u-st">Status</label>
        <select id="u-st" bind:value={status}>
          <option value="seen">Seen</option>
          <option value="scheduled">Scheduled</option>
          <option value="done">Fixed</option>
          <option value="closed">Closed</option>
        </select>
        <label for="u-msg">Message (optional)</label>
        <textarea id="u-msg" bind:value={message} maxlength="1000"></textarea>
        <p class="small muted">They see the status and this message on their link's page.</p>
        <p class="row"><button class="primary" type="submit">Send</button> <button type="button" class="quiet" onclick={() => (mode = null)}>Cancel</button></p>
      </form>
    {/if}

    {#if r.replies.length}
      <h2>What you have told them</h2>
      <ul class="stack plain">
        {#each r.replies as x, i (i)}
          <li class="small">{when(x.at)} · {x.by_name}{x.status_label ? ` · ${x.status_label}` : ''}{x.text ? `: ${x.text}` : ''}</li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .message {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .photo {
    width: 8rem;
    height: 8rem;
    object-fit: cover;
    border-radius: 8px;
  }
  .plain {
    list-style: none;
    padding: 0;
  }
  .actions {
    margin: 1rem 0;
  }
</style>
