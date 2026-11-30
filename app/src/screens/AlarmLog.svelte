<script lang="ts">
  // The smoke and CO alarm log (D-329): every test, battery and
  // replacement done on a smoke or CO alarm, per unit, newest first, from
  // the household's own records (completions are never edited). For a
  // landlord's file, a housing inspector, or a tenant who asks.
  import { call, type AlarmLog } from '../lib/api';
  import { app, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { saveFile } from '../lib/files';
  import { shortDate } from '../lib/format';

  let log = $state<AlarmLog | null>(null);
  let error = $state<string | null>(null);
  let propertyId = $state('');
  let unitId = $state('');

  $effect(() => {
    void app.tick;
    call('alarm_log', { property_id: propertyId || undefined, unit_id: unitId || undefined })
      .then((l) => {
        log = l;
        propertyId ||= l.property_id;
        error = null;
      })
      .catch((e) => (error = errorText(e)));
  });

  function changeProperty() {
    unitId = '';
  }

  async function csv() {
    if (!log) return;
    try {
      await saveFile('alarm_log_csv', { property_id: log.property_id, unit_id: log.unit_id ?? undefined }, log.filename, 'text/csv');
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  const resultText = (r: string | null) => (r === 'pass' ? 'Passed' : r === 'fail' ? 'Failed' : '');
</script>

<section aria-labelledby="alarm-h">
  <p class="no-print"><a href="#/more">← More</a></p>
  <h1 id="alarm-h">Smoke and CO alarm log</h1>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !log}
    <p class="muted">Loading…</p>
  {:else}
    <div class="row no-print">
      {#if (app.status?.properties.length ?? 0) > 1}
        <label for="al-prop" class="visually-hidden">Property</label>
        <select id="al-prop" bind:value={propertyId} onchange={changeProperty}>
          {#each app.status?.properties ?? [] as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      {/if}
      {#if log.units.length}
        <label for="al-unit" class="visually-hidden">Unit</label>
        <select id="al-unit" bind:value={unitId} data-testid="alarm-unit">
          <option value="">Every alarm in the building</option>
          {#each log.units as u (u.id)}<option value={u.id}>{u.name}</option>{/each}
        </select>
      {/if}
    </div>
    <h2 data-testid="alarm-where">{log.property_name}{log.unit_name ? `, ${log.unit_name}` : ''}</h2>
    {#if log.lines.length}
      <table data-testid="alarm-log">
        <thead>
          <tr>
            <th scope="col">Date</th>
            <th scope="col">Alarm</th>
            {#if log.units.length && !log.unit_id}<th scope="col">Unit</th>{/if}
            <th scope="col">What was done</th>
            <th scope="col">Result</th>
            <th scope="col">By</th>
          </tr>
        </thead>
        <tbody>
          {#each log.lines as l (l.completion_id)}
            <tr>
              <td>{shortDate(l.date)}</td>
              <td>{l.alarm}{l.room ? `, ${l.room}` : ''}</td>
              {#if log.units.length && !log.unit_id}<td>{l.unit_name ?? 'Shared'}</td>{/if}
              <td>{l.task}</td>
              <td>{resultText(l.result)}</td>
              <td>{l.who}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {:else if log.alarms === 0}
      <p class="muted" data-testid="alarm-none">
        No smoke or CO alarms are recorded here yet. Add each alarm as a thing (House, Add) in its room, and its tests
        are logged here every time someone taps Done.
      </p>
    {:else}
      <p class="muted" data-testid="alarm-empty">
        {log.alarms}
        {log.alarms === 1 ? 'alarm is' : 'alarms are'} recorded here, with no tests logged yet. Each time someone taps
        Done on a test, it is added here.
      </p>
    {/if}
    <p class="row no-print">
      <button onclick={() => window.print()}>Print</button>
      <button onclick={csv} data-testid="alarm-csv">Download as a spreadsheet (CSV)</button>
    </p>
    <p class="small muted">
      From the jobs marked done in Housewright. A record is never changed after it is made; one entered by mistake is
      crossed out on the task and left out here.
    </p>
  {/if}
</section>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.95rem;
  }
  th,
  td {
    text-align: left;
    padding: 0.35rem 0.4rem;
    border-bottom: 1px solid var(--line);
    vertical-align: top;
  }
  @media print {
    .no-print {
      display: none;
    }
  }
</style>
