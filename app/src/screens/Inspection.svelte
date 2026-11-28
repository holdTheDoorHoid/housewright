<script lang="ts">
  // One inspection: rooms, lines with a condition, a note and photos,
  // the comparison with an earlier one, sign-off and the PDF.
  import { call, upload, type InspectionFull, type InspectionRoom, type Condition } from '../lib/api';
  import { go, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { attachmentUrl, openFile, readFile } from '../lib/files';
  import { shortDate } from '../lib/format';

  let { id }: { id: string } = $props();
  let data = $state<InspectionFull | null>(null);
  let rooms = $state<InspectionRoom[]>([]);
  let error = $state<string | null>(null);
  let dirty = $state(false);
  let thumbs = $state<Record<string, string>>({});
  let signName = $state('');
  let signRole = $state('Tenant');
  let newRoom = $state('');
  let busy = $state(false);

  function load(d: InspectionFull) {
    data = d;
    rooms = structuredClone($state.snapshot(d.inspection.rooms)) as InspectionRoom[];
    dirty = false;
    for (const r of rooms)
      for (const e of r.entries)
        for (const p of e.photos ?? []) if (!thumbs[p]) attachmentUrl(p, 'image/jpeg', true).then((u) => (thumbs[p] = u)).catch(() => {});
  }

  $effect(() => {
    call('inspection', { id }).then(load).catch((e) => (error = errorText(e)));
  });

  const conditions: [Condition, string][] = [
    ['good', 'Good'],
    ['fair', 'Fair'],
    ['poor', 'Poor'],
    ['damaged', 'Damaged'],
    ['none', 'N/A'],
  ];

  async function save() {
    try {
      load(await call('save_inspection', { id, rooms }));
      toast({ text: 'Saved.' });
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function addPhoto(ri: number, ei: number, ev: Event) {
    const f = (ev.currentTarget as HTMLInputElement).files?.[0];
    if (!f) return;
    try {
      const a = await upload('attach', { about_kind: 'inspection', about_id: id, kind: 'photo', name: f.name }, await readFile(f));
      const e = rooms[ri].entries[ei];
      e.photos = [...(e.photos ?? []), a.id];
      attachmentUrl(a.id, a.media_type, true).then((u) => (thumbs[a.id] = u)).catch(() => {});
      await save();
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function sign(e: SubmitEvent) {
    e.preventDefault();
    try {
      if (dirty) await save();
      load(await call('sign_inspection', { id, name: signName, role: signRole }));
      signName = '';
    } catch (err) {
      toast({ text: errorText(err) });
    }
  }

  async function pdf() {
    if (!data) return;
    busy = true;
    try {
      if (dirty) await save();
      await openFile('inspection_pdf', { id }, `${data.filename}.pdf`, 'application/pdf');
    } catch (e) {
      toast({ text: errorText(e) });
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!confirm('Delete this inspection?')) return;
    await call('delete_inspection', { id });
    go('#/inspections');
  }

  const condLabel = (c: Condition | null) => conditions.find(([k]) => k === c)?.[1] ?? 'Not checked';
</script>

<section aria-labelledby="i1-h">
  <p><a href="#/inspections">← Inspections</a></p>
  {#if error}
    <p role="alert">{error}</p>
  {:else if data}
    <h1 id="i1-h">{data.kind_label}</h1>
    <p class="small muted">{shortDate(data.date)} · {data.property_name}{data.unit_name ? `, ${data.unit_name}` : ''}{data.tenant ? ` · ${data.tenant}` : ''}</p>

    {#each rooms as room, ri (ri)}
      <div class="card room">
        <h2>{room.name}</h2>
        {#each room.entries as e, ei (ei)}
          <div class="entry" data-testid="inspection-entry">
            <div class="label">{e.label}</div>
            <div class="row conds" role="radiogroup" aria-label={`${room.name}: ${e.label}`}>
              {#each conditions as [k, l] (k)}
                <label class="cond" class:on={e.condition === k}>
                  <input
                    type="radio"
                    name={`c-${ri}-${ei}`}
                    value={k}
                    checked={e.condition === k}
                    onchange={() => {
                      e.condition = k;
                      dirty = true;
                    }}
                  />
                  {l}
                </label>
              {/each}
            </div>
            <input aria-label={`Notes: ${room.name}, ${e.label}`} placeholder="Notes" bind:value={e.note} oninput={() => (dirty = true)} />
            <div class="row">
              {#each e.photos ?? [] as p (p)}{#if thumbs[p]}<img class="mini" src={thumbs[p]} alt={e.label} />{/if}{/each}
              <label class="add-photo small">Add photo<input type="file" accept="image/*" capture="environment" onchange={(ev) => addPhoto(ri, ei, ev)} /></label>
            </div>
          </div>
        {/each}
        <button
          class="quiet small"
          onclick={() => {
            const label = prompt('What to add to this room?');
            if (label?.trim()) {
              room.entries.push({ label: label.trim(), condition: null, note: '', photos: [] });
              dirty = true;
            }
          }}>Add a line</button
        >
      </div>
    {/each}
    <form
      class="row"
      onsubmit={(e) => {
        e.preventDefault();
        if (!newRoom.trim()) return;
        rooms.push({ name: newRoom.trim(), entries: ['Walls', 'Floor', 'Ceiling', 'Windows', 'Doors'].map((label) => ({ label, condition: null, note: '', photos: [] })) });
        newRoom = '';
        dirty = true;
      }}
    >
      <input aria-label="Add a room" placeholder="Add a room" bind:value={newRoom} />
      <button type="submit">Add room</button>
    </form>
    <p class="row sticky">
      <button class="primary" onclick={save} disabled={!dirty} data-testid="save-inspection">Save</button>
      <button onclick={pdf} disabled={busy} data-testid="inspection-pdf">PDF</button>
      <button class="quiet" onclick={remove}>Delete</button>
    </p>

    {#if data.compare.length}
      <h2>Compared with {data.before_date ? shortDate(data.before_date) : 'the earlier one'}</h2>
      <table class="small" data-testid="compare">
        <thead><tr><th></th><th>Before</th><th>Now</th></tr></thead>
        <tbody>
          {#each data.compare.filter((c) => c.changed) as c, i (i)}
            <tr class:worse={c.worse}>
              <td>{c.room}: {c.label}</td>
              <td>{condLabel(c.before)}{c.before_note ? ` (${c.before_note})` : ''}</td>
              <td>{condLabel(c.after)}{c.after_note ? ` (${c.after_note})` : ''}{c.worse ? ' · worse' : ''}</td>
            </tr>
          {:else}
            <tr><td colspan="3" class="muted">Nothing has changed.</td></tr>
          {/each}
        </tbody>
      </table>
    {/if}

    <h2>Sign-off</h2>
    {#if data.inspection.signatures?.length}
      <ul>
        {#each data.inspection.signatures as s, i (i)}<li>{s.name} ({s.role}), {shortDate(s.date)}</li>{/each}
      </ul>
    {/if}
    <form class="card" onsubmit={sign}>
      <label for="s-name">Name</label>
      <input id="s-name" bind:value={signName} required />
      <label for="s-role">As</label>
      <select id="s-role" bind:value={signRole}>
        <option>Tenant</option>
        <option>Owner</option>
        <option>Agent</option>
      </select>
      <p class="small muted">Signing records the name and today's date. The PDF also has lines to sign by hand.</p>
      <button type="submit" disabled={!signName.trim()}>Sign</button>
    </form>
  {/if}
</section>

<style>
  .entry {
    border-top: 1px solid var(--line);
    padding: 0.5rem 0;
  }
  .label {
    font-weight: 600;
  }
  .conds {
    gap: 0.3rem;
    margin: 0.3rem 0;
  }
  .cond {
    display: inline-flex;
    align-items: center;
    margin: 0;
    padding: 0.3rem 0.6rem;
    border: 1px solid var(--line);
    border-radius: 999px;
    font-weight: 450;
    min-height: 40px;
  }
  .cond input {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
  }
  .cond.on {
    background: var(--accent-soft);
    border-color: var(--accent);
  }
  .mini {
    width: 3.5rem;
    height: 3.5rem;
    object-fit: cover;
    border-radius: 6px;
  }
  .add-photo input {
    display: block;
    max-width: 12rem;
  }
  .room h2 {
    margin-top: 0;
  }
  .room + .room {
    margin-top: 0.8rem;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  td,
  th {
    text-align: left;
    padding: 0.3rem;
    border-bottom: 1px solid var(--line);
    vertical-align: top;
  }
  tr.worse td {
    background: var(--attention-soft);
  }
  .sticky {
    margin: 1rem 0;
  }
</style>
