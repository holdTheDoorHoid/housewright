<script lang="ts">
  // Bring old records in (D-318): a spreadsheet of past jobs becomes
  // completions and dated notes. Preview first; nothing is written until
  // the person says so, and importing the same file again adds nothing.
  import { call, type HistoryPreview, type HistoryRow } from '../lib/api';
  import { refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { resync } from '../lib/reminders';
  import { shortDate } from '../lib/format';

  let csv = $state('');
  let fileName = $state('');
  let preview = $state<HistoryPreview | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  async function pick(e: Event) {
    const f = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!f) return;
    fileName = f.name;
    csv = await f.text();
    await look();
  }

  async function look() {
    error = null;
    preview = null;
    if (!csv.trim()) return;
    busy = true;
    try {
      preview = await call('history_import_preview', { csv });
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function bringIn() {
    busy = true;
    try {
      const r = await call('history_import', { csv });
      refresh();
      resync();
      const parts = [
        r.completions ? `${r.completions} ${r.completions === 1 ? 'job' : 'jobs'} recorded as done` : '',
        r.notes ? `${r.notes} dated ${r.notes === 1 ? 'note' : 'notes'}` : '',
      ].filter(Boolean);
      toast({ text: parts.length ? `Brought in: ${parts.join(' and ')}.` : 'Nothing new to bring in.' });
      csv = '';
      fileName = '';
      preview = null;
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  function outcomeText(r: HistoryRow): string {
    switch (r.outcome.kind) {
      case 'completion':
        return `Done: “${r.outcome.task_title}”`;
      case 'note_on_thing':
        return `A dated note on ${r.outcome.thing_name}`;
      case 'note_on_house':
        return r.thing ? `A dated note on the house (no thing called “${r.thing}”)` : 'A dated note on the house';
      case 'already_recorded':
        return 'Already here';
      case 'skipped':
        return `Left out: ${r.outcome.reason}`;
    }
  }
  const newRows = $derived(preview ? preview.completions + preview.notes : 0);
</script>

<section aria-labelledby="imp-h">
  <p><a href="#/settings">← Settings</a></p>
  <h1 id="imp-h">Bring in old records</h1>
  <p class="muted">
    A notebook or spreadsheet of past jobs, saved as CSV. The first row names the columns: at least
    <strong>Date</strong> and <strong>What</strong> (or Task, Job). <strong>Thing</strong>,
    <strong>Cost</strong> and any other columns (Vendor, Part number…) are kept too.
  </p>
  <pre class="example" aria-label="An example">Date,What,Thing,Cost,Vendor
3/14/2026,Replace the furnace filter,Furnace,12.50,Hardware store
2009-06,Replaced the pressure tank,Well pump,640,Joe's Well Service</pre>
  <p class="muted small">
    A job that matches one of your tasks is recorded as done on that date. Anything else becomes a
    dated note on the thing, or on the house. You see each row first; nothing changes until you
    say so.
  </p>

  <label for="imp-file">The file</label>
  <input id="imp-file" type="file" accept=".csv,text/csv,text/plain" onchange={pick} />
  <details>
    <summary>Or paste the rows</summary>
    <label for="imp-text" class="visually-hidden">Rows</label>
    <textarea id="imp-text" rows="6" bind:value={csv}></textarea>
    <p><button onclick={look} disabled={busy || !csv.trim()}>Look at it first</button></p>
  </details>

  {#if error}<p role="alert">{error}</p>{/if}

  {#if preview}
    <div class="card summary" role="status" data-testid="import-summary">
      <p>
        <strong>{fileName || 'These rows'}:</strong>
        {preview.completions} done, {preview.notes} {preview.notes === 1 ? 'note' : 'notes'}{preview.already
          ? `, ${preview.already} already here`
          : ''}{preview.skipped ? `, ${preview.skipped} left out` : ''}.
      </p>
      {#if preview.extra_columns.length}
        <p class="muted small">Kept in the notes: {preview.extra_columns.join(', ')}.</p>
      {/if}
      <p class="row">
        <button class="primary" onclick={bringIn} disabled={busy || newRows === 0} data-testid="import-go"
          >{newRows === 0 ? 'Nothing new to bring in' : `Bring in ${newRows} ${newRows === 1 ? 'row' : 'rows'}`}</button
        >
      </p>
    </div>
    <ol class="rows">
      {#each preview.rows as r (r.line)}
        <li class:skipped={r.outcome.kind === 'skipped'}>
          <span class="when">{r.date ? shortDate(r.date) : r.date_text || '?'}</span>
          <span class="what">{r.what || '(nothing)'}</span>
          <span class="muted small">{outcomeText(r)}</span>
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .example {
    font-size: 0.85rem;
    background: var(--surface-2);
    padding: 0.6rem 0.8rem;
    border-radius: 10px;
    overflow-x: auto;
  }
  .summary {
    margin-top: 1rem;
  }
  .rows {
    list-style: none;
    padding: 0;
    margin: 1rem 0 0;
  }
  .rows li {
    display: grid;
    grid-template-columns: 6.5rem 1fr;
    gap: 0.1rem 0.8rem;
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--line);
  }
  .rows li .muted {
    grid-column: 2;
  }
  .rows li.skipped .what {
    color: var(--attention);
  }
  .when {
    font-variant-numeric: tabular-nums;
  }
</style>
