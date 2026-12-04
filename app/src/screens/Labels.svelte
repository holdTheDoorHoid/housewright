<script lang="ts">
  // A printable sheet of QR stickers (D-30): one per thing, with its short
  // code and name. The sheet is a PDF so it prints the same from a phone or
  // a computer. Label grids vary; a test print on plain paper is the check.
  //
  // "Report a problem" stickers (D-352 to D-357) open the household's
  // problem-report page with the thing already chosen, for tenants, family
  // or guests with no app. They use a report link; anyone who can see a
  // sticker can use it, and the screen says so.
  import { call, type Sticker, type SheetLayout, type LinkInfo, type ReportSticker } from '../lib/api';
  import { app, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { openFile } from '../lib/files';
  import { shortDate } from '../lib/format';

  // What scanning a sticker does: open the thing in this app, or report a
  // problem on the household's page.
  let mode = $state<'app' | 'report'>('app');
  let reportLinks = $state<LinkInfo[] | null>(null);
  let linkId = $state('');
  let reportStickers = $state<ReportSticker[]>([]);
  let reportChosen = $state<string[]>([]);
  let privateLeftOut = $state(0);
  let currentLink = $state<LinkInfo | null>(null);
  let reportError = $state<string | null>(null);
  let makingLink = $state(false);
  let untilMoveOut = $state(false);
  let confirmShared = $state(false);

  let stickers = $state<Sticker[]>([]);
  let presets = $state<{ key: string; label: string; layout: SheetLayout }[]>([]);
  let chosen = $state<string[]>([]);
  let preset = $state('letter-30');
  let custom = $state<SheetLayout | null>(null);
  let outline = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    call('label_sheet', {})
      .then((r) => {
        stickers = r.stickers;
        presets = r.presets;
        chosen = r.stickers.map((s) => s.item_id);
      })
      .catch((e) => (error = errorText(e)));
  });

  const layout = $derived<SheetLayout | null>(
    preset === 'custom' ? custom : (presets.find((p) => p.key === preset)?.layout ?? null),
  );

  function toggle(id: string) {
    chosen = chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id];
  }

  function useCustom() {
    custom = { ...(presets.find((p) => p.key === 'letter-30')?.layout ?? presets[0].layout) };
  }

  async function make() {
    if (!layout) return;
    busy = true;
    try {
      await openFile(
        'label_sheet_pdf',
        { item_ids: chosen, layout: { ...layout, outline } },
        'housewright-stickers.pdf',
        'application/pdf',
      );
    } catch (e) {
      toast({ text: errorText(e) });
    } finally {
      busy = false;
    }
  }

  // Links made on this screen for stickers come first; a tenant's own link
  // can be chosen, but only after a warning (D-358). The list is read again
  // each time, so a link stopped elsewhere is not offered (review N3).
  async function chooseReport() {
    mode = 'report';
    reportError = null;
    // Report stickers hold a longer web address, so their code needs bigger
    // labels to scan (D-352, N-L4): start on the recommended 1½ inch squares.
    if (preset === 'letter-30' && presets.some((p) => p.key === 'letter-24-square')) preset = 'letter-24-square';
    try {
      const all = await call('share_links');
      const usable = all.filter((l) => l.kind === 'report' && l.active && !l.needs_remaking);
      reportLinks = [...usable.filter((l) => l.stickers), ...usable.filter((l) => !l.stickers)];
      if (!reportLinks.some((l) => l.id === linkId)) linkId = reportLinks.find((l) => l.stickers)?.id ?? '';
      await loadLink();
    } catch (e) {
      reportError = errorText(e);
    }
  }

  async function loadLink() {
    reportError = null;
    reportStickers = [];
    currentLink = null;
    confirmShared = false;
    if (!linkId) return;
    try {
      const r = await call('report_stickers', { link_id: linkId });
      reportStickers = r.stickers;
      privateLeftOut = r.private_left_out;
      currentLink = r.link;
      if (!presets.length) presets = r.presets;
      reportChosen = r.stickers.filter((s) => s.on_link).map((s) => s.item_id);
    } catch (e) {
      reportError = errorText(e);
    }
  }

  // A new report link just for stickers, so stopping it never touches a
  // tenant's own link (D-355, D-358).
  async function makeStickerLink() {
    makingLink = true;
    reportError = null;
    try {
      const propertyId = app.status?.property?.id ?? app.status?.properties?.[0]?.id ?? '';
      const opts = await call('link_options', { property_id: propertyId || undefined });
      if (!opts.sync_ready) {
        reportError =
          'Report stickers use a report link, which lives on your own sync server. Set up sync first (Settings, Sync and devices).';
        return;
      }
      const made = await call('create_report_link', {
        property_id: opts.property_id,
        label: `Stickers at ${opts.title}`,
        areas: opts.areas,
        emergency: opts.emergency.filter((e) => e.from === 'Emergency contact').map((e) => [e.label, e.phone] as [string, string]),
        until_move_out: untilMoveOut || undefined,
        stickers: true,
      });
      reportLinks = [made, ...(reportLinks ?? [])];
      linkId = made.id;
      await loadLink();
    } catch (e) {
      reportError = errorText(e);
    } finally {
      makingLink = false;
    }
  }

  function toggleReport(id: string) {
    reportChosen = reportChosen.includes(id) ? reportChosen.filter((x) => x !== id) : [...reportChosen, id];
  }

  // Take a thing off the link's page (D-361): its printed sticker then
  // opens the plain form.
  async function removeSticker(s: ReportSticker) {
    if (!confirm(`Take "${s.name}" off this link? Its printed sticker will then open the plain report form, without the thing chosen.`)) return;
    try {
      const r = await call('remove_report_stickers', { link_id: linkId, item_ids: [s.item_id] });
      reportStickers = r.stickers;
      reportChosen = reportChosen.filter((x) => x !== s.item_id);
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  const needsConfirm = $derived(!!currentLink && !currentLink.stickers);
  // Only adding things to a tenant's link needs the confirmation; printing
  // things already on it does not (review nit).
  const adding = $derived(reportChosen.some((id) => !reportStickers.find((s) => s.item_id === id)?.on_link));

  async function makeReport() {
    if (!layout || !linkId) return;
    busy = true;
    try {
      // Things not yet on the link go on it first (the page must know
      // them), then the sheet is made on this device.
      const missing = reportChosen.filter((id) => !reportStickers.find((s) => s.item_id === id)?.on_link);
      if (missing.length) {
        const r = await call('prepare_report_stickers', {
          link_id: linkId,
          item_ids: missing,
          confirm_shared: needsConfirm && confirmShared ? true : undefined,
        });
        reportStickers = r.stickers;
      }
      await openFile(
        'label_sheet_pdf',
        { link_id: linkId, item_ids: reportChosen, layout: { ...layout, outline } },
        'housewright-report-stickers.pdf',
        'application/pdf',
      );
    } catch (e) {
      toast({ text: errorText(e) });
    } finally {
      busy = false;
    }
  }

  const n = (v: number) => Math.round(v * 10) / 10;
  const perPage = $derived(layout ? layout.columns * layout.rows : 0);
</script>

<section aria-labelledby="labels-h">
  <p><a href="#/things">← House</a></p>
  <h1 id="labels-h">Print stickers</h1>
  <fieldset class="modes">
    <legend>What should scanning a sticker do?</legend>
    <label class="check">
      <input type="radio" name="mode" value="app" checked={mode === 'app'} onchange={() => (mode = 'app')} />
      <span><strong>Open it in Housewright</strong><br /><span class="small muted">For your household: the thing, its next job and a Done button.</span></span>
    </label>
    <label class="check">
      <input type="radio" name="mode" value="report" checked={mode === 'report'} onchange={chooseReport} data-testid="mode-report" />
      <span><strong>Report a problem</strong><br /><span class="small muted">For tenants, family or guests: any phone camera opens a page to tell you what is wrong with this thing. No app or account.</span></span>
    </label>
  </fieldset>
  {#if mode === 'report'}
    <div data-testid="report-stickers">
      <p class="card notice small" data-testid="sticker-warning">
        Anyone who can see one of these stickers can use it: visitors, workers, anyone who takes a photo of it. They
        can send you reports (at most 10 a day per link) but cannot read what you or anyone else sent. If that becomes a
        problem, stop the link: every sticker for it stops working at once, and you print new ones with a new link.
      </p>
      {#if reportError}<p role="alert">{reportError}</p>{/if}
      {#if reportLinks !== null}
        <label for="sticker-link">Which report link?</label>
        <select id="sticker-link" bind:value={linkId} onchange={loadLink}>
          {#each reportLinks as l (l.id)}
            <option value={l.id}>{l.label}{l.unit_name ? ` (${l.unit_name})` : ''}{l.stickers ? '' : ' (not made for stickers)'}</option>
          {/each}
          <option value="">A new link just for these stickers</option>
        </select>
        {#if !linkId}
          <div class="card newlink">
            <p class="small">
              Best: a link only for stickers. Stopping it then never touches a tenant's own link, and visitors cannot use
              up a tenant's daily reports.
            </p>
            <label class="check"><input type="checkbox" bind:checked={untilMoveOut} /> Keep it working until a move-out is recorded</label>
            <p class="small muted">
              {untilMoveOut
                ? 'Your devices renew it each year while you use Housewright; it stops on the day of a move-out inspection, or when you press Stop.'
                : 'It works for a year. Extend it from Report and job links before then, and the same stickers keep working.'}
            </p>
            <button onclick={makeStickerLink} disabled={makingLink} data-testid="make-sticker-link">
              {makingLink ? 'Making the link…' : 'Make the link'}
            </button>
          </div>
        {:else}
          <p class="small muted">
            Reports from these stickers arrive like any report through this link{currentLink?.unit_name
              ? `, for ${currentLink.unit_name}. Only things in ${currentLink.unit_name}'s own rooms can have a sticker on it; use a link for the whole property for shared things`
              : ''}.
          </p>
        {/if}
        {#if needsConfirm}
          <div class="card notice small" data-testid="shared-link-warning">
            <p>
              This link was not made for stickers{currentLink?.until_move_out ? ' and stops by itself at move-out' : ''}.
              Anyone who sees a sticker could use up its 10 reports a day, so its tenant could not report, and stopping it
              stops the tenant's link and every sticker together.
            </p>
            <label class="check"><input type="checkbox" bind:checked={confirmShared} data-testid="confirm-shared" /> Use it for stickers anyway</label>
          </div>
        {/if}
      {/if}
      {#if currentLink}
        <p class="small" data-testid="sticker-lifetime">
          {currentLink.until_move_out
            ? 'These stickers work until a move-out is recorded or you stop the link.'
            : `These stickers work until ${shortDate(currentLink.expires.slice(0, 10))}. Extend the link before then to keep them working.`}
          If the link is stopped or runs out, scanning says the sticker no longer works, and you print new ones.
        </p>
      {/if}
    </div>
  {:else}
    <p class="muted small">
      Stick one on each appliance. Scanning it with the phone's camera opens the thing in Housewright
      with its next job and a Done button. The code under it can be typed instead.
    </p>
  {/if}
  {#if mode === 'app' && error}
    <p role="alert">{error}</p>
  {:else if mode === 'app' && stickers.length === 0}
    <p class="muted">Add some things first.</p>
  {:else if mode === 'report' && !currentLink}
    <!-- Choose or make a link above first. -->
  {:else}
    <label for="sheet">Sticker sheet</label>
    <select id="sheet" bind:value={preset} onchange={() => preset === 'custom' && !custom && useCustom()}>
      {#each presets as p (p.key)}<option value={p.key}>{p.label}</option>{/each}
      <option value="custom">My own grid…</option>
    </select>
    {#if preset === 'custom' && custom}
      <fieldset class="card grid-form">
        <legend>Grid, in millimetres</legend>
        {#each [['columns', 'Columns'], ['rows', 'Rows'], ['label_width', 'Label width'], ['label_height', 'Label height'], ['margin_left', 'Left margin'], ['margin_top', 'Top margin'], ['gap_x', 'Gap across'], ['gap_y', 'Gap down'], ['page_width', 'Page width'], ['page_height', 'Page height']] as [k, l] (k)}
          <div>
            <label for={`g-${k}`}>{l}</label>
            <input id={`g-${k}`} type="number" step="0.1" inputmode="decimal" bind:value={custom[k as keyof SheetLayout] as number} />
          </div>
        {/each}
      </fieldset>
    {/if}
    {#if layout}
      <p class="muted small">
        {perPage} per page, labels {n(layout.label_width)} × {n(layout.label_height)} mm. Check with a
        test print on plain paper held against a sheet before using label paper; printers differ.
      </p>
    {/if}
    <label class="check"><input type="checkbox" bind:checked={outline} /> Draw outlines (for a test print)</label>

    {#if mode === 'report'}
      {#if currentLink}
        <h2>Things ({reportChosen.length} of {reportStickers.length})</h2>
        {#if privateLeftOut}
          <p class="small muted" data-testid="private-left-out">
            {privateLeftOut} {privateLeftOut === 1 ? 'thing is' : 'things are'} marked private, so {privateLeftOut === 1 ? 'it gets' : 'they get'} no sticker here.
          </p>
        {/if}
        <p class="row">
          <button class="quiet" onclick={() => (reportChosen = reportStickers.map((s) => s.item_id))}>All</button>
          <button class="quiet" onclick={() => (reportChosen = [])}>None</button>
        </p>
        {#if reportStickers.length === 0}<p class="muted">No things here can have a sticker on this link yet.</p>{/if}
        <p class="small muted">
          A ticked thing goes on the link's page when you make the sheet, and stays there, listed by name to anyone who
          has the link or a sticker, until you take it off this link.
        </p>
        <ul class="preview" data-testid="report-sticker-preview">
          {#each reportStickers as s (s.item_id)}
            <li class:off={!reportChosen.includes(s.item_id)} data-url={s.url}>
              <label class="sticker">
                <input type="checkbox" checked={reportChosen.includes(s.item_id)} onchange={() => toggleReport(s.item_id)} />
                <!-- Generated by the core from our own data; contains no markup from people. -->
                <span class="qr" aria-hidden="true">{@html s.qr_svg}</span>
                <span class="text">
                  <strong>{s.code}</strong>
                  <span class="small">{s.name}</span>
                  {#if s.room_name}<span class="small muted">{s.room_name}</span>{/if}
                  {#if s.on_link}<span class="small muted">On this link's page</span>{/if}
                </span>
              </label>
              {#if s.on_link}
                <button class="quiet small" onclick={() => removeSticker(s)} data-testid="remove-sticker">Take off this link</button>
              {/if}
            </li>
          {/each}
        </ul>
        <p class="small muted">These codes hold a whole web address, so they are denser: the 1½ inch squares scan most easily.</p>
        <p class="actions">
          <button class="primary" onclick={makeReport} disabled={busy || reportChosen.length === 0 || !layout || (needsConfirm && adding && !confirmShared)} data-testid="make-report-sheet-pdf">
            {busy ? 'Making the sheet…' : 'Make the sticker sheet (PDF)'}
          </button>
        </p>
      {/if}
    {:else}
    <h2>Things ({chosen.length} of {stickers.length})</h2>
    <p class="row">
      <button class="quiet" onclick={() => (chosen = stickers.map((s) => s.item_id))}>All</button>
      <button class="quiet" onclick={() => (chosen = [])}>None</button>
    </p>
    <ul class="preview" data-testid="sticker-preview">
      {#each stickers as s (s.item_id)}
        <li class:off={!chosen.includes(s.item_id)}>
          <label class="sticker">
            <input type="checkbox" checked={chosen.includes(s.item_id)} onchange={() => toggle(s.item_id)} />
            <!-- Generated by the core from our own data; contains no markup from people. -->
            <span class="qr" aria-hidden="true">{@html s.qr_svg}</span>
            <span class="text">
              <strong>{s.code}</strong>
              <span class="small">{s.name}</span>
              {#if s.room_name}<span class="small muted">{s.room_name}</span>{/if}
            </span>
          </label>
        </li>
      {/each}
    </ul>
    <p class="actions">
      <button class="primary" onclick={make} disabled={busy || chosen.length === 0 || !layout}>
        {busy ? 'Making the sheet…' : 'Make the sticker sheet (PDF)'}
      </button>
    </p>
    {/if}
  {/if}
</section>

<style>
  .preview {
    list-style: none;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
    gap: 0.5rem;
  }
  .sticker {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    background: #fff;
    color: #111;
    border: 1px dashed var(--line);
    border-radius: 8px;
    padding: 0.4rem;
    margin: 0;
    font-weight: 400;
  }
  .sticker input {
    width: 1.3rem;
    min-height: 1.3rem;
  }
  .qr {
    width: 4.5rem;
    height: 4.5rem;
    flex: none;
  }
  .qr :global(svg) {
    width: 100%;
    height: 100%;
  }
  .text {
    display: flex;
    flex-direction: column;
  }
  .off {
    opacity: 0.45;
  }
  .grid-form {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0 0.75rem;
  }
  .check {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }
  .check input {
    width: 1.4rem;
    min-height: 1.4rem;
  }
  .actions {
    margin-top: 1rem;
  }
  .modes {
    border: 0;
    padding: 0;
    margin: 0.5rem 0 1rem;
  }
  .modes legend {
    font-weight: 550;
  }
  .modes .check {
    align-items: flex-start;
    margin: 0.4rem 0;
  }
  .notice {
    border-left: 4px solid var(--attention);
  }
  .newlink {
    margin: 0.75rem 0;
  }
  @media print {
    .sticker input {
      display: none;
    }
  }
</style>
