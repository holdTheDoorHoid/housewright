<script lang="ts">
  // US product recalls (D-27, D-153, D-154, D-158), matched on this device. Off
  // until switched on; then checked by itself: through the household's sync
  // server's recall feed about hourly, or from the US Consumer Product
  // Safety Commission about daily. Nothing about your home is sent.
  import { call, type Recalls, type RecallMatch, type QuietRecall } from '../lib/api';
  import { checkRecalls } from '../lib/recalls';
  import { resync } from '../lib/reminders';
  import { app, refresh, toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { shortDate, when } from '../lib/format';
  import { openExternal } from '../lib/links';

  let r = $state<Recalls | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let progress = $state('');
  let showDismissed = $state(false);

  $effect(() => {
    void app.tick;
    call('recalls')
      .then((x) => (r = x))
      .catch((e) => (error = errorText(e)));
  });

  let openQuiet = $state<Record<string, boolean>>({});

  /** "Check now": the feed and, when this device needs it, the CPSC. */
  async function check() {
    if (!r) return;
    busy = true;
    try {
      r = await checkRecalls(true, (t) => (progress = t));
      progress = '';
      refresh();
      resync();
      const n = r.matches.length;
      toast(
        {
          text: n
            ? `${n} ${n === 1 ? 'recall names one of your models' : 'recalls name your models'}.`
            : r.quiet.length
              ? 'No recall names your models. Some things have no model recorded; see below.'
              : 'No recalls found for your things.',
        },
        5000,
      );
    } catch (e) {
      progress = '';
      const msg = errorText(e);
      toast({
        text: /fetch|network|load/i.test(msg)
          ? 'Could not reach the recall service. Check the connection and try again.'
          : msg,
      });
    } finally {
      busy = false;
    }
  }

  async function noneMine(q: QuietRecall) {
    r = await call('dismiss_recall', { item_id: q.item_id, numbers: q.recalls.map((m) => m.recall.number) });
    refresh();
    toast({ text: `Noted: none of these are your ${q.item_name.toLowerCase()}.` }, 3000);
  }

  const SOURCE: Record<string, string> = {
    no_sync: 'This device downloads the list from the CPSC about once a day while the app is used.',
    feed_off: 'Your sync server does not keep the recall list, so this device downloads it from the CPSC about once a day.',
    feed_stale:
      'Your sync server has not refreshed the recall list for a few days, so this device is also downloading it from the CPSC.',
  };

  async function setOn(on: boolean) {
    try {
      r = await call('set_recalls', { on });
      refresh();
      if (on) await check();
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  async function notMine(m: RecallMatch) {
    r = await call('dismiss_recall', { item_id: m.item_id, number: m.recall.number });
    refresh();
    toast({ text: `Noted: not your ${m.item_name}.` }, 3000);
  }

  async function undo(m: RecallMatch) {
    if (!m.dismissal_id) return;
    r = await call('undismiss_recall', { id: m.dismissal_id });
    refresh();
  }

  async function openNotice(url: string) {
    try {
      await openExternal(url);
    } catch (e) {
      toast({ text: errorText(e) });
    }
  }

  const LEVEL: Record<string, string> = {
    model: 'This recall names your model',
    model_series: 'Your model is part of a recalled series',
    brand_and_kind: 'Same brand and kind of thing',
  };
</script>

{#snippet match(m: RecallMatch, dismissed: boolean)}
  <li class="card" class:strong={m.tier === 'alert'} data-testid="recall-match">
    <div class="small muted">{LEVEL[m.level]}</div>
    <h3><a href={`#/thing/${m.item_id}`}>{m.item_name}</a>{#if m.room_name}<span class="muted small"> · {m.room_name}</span>{/if}</h3>
    <p><strong>{m.recall.title}</strong> <span class="small muted">({shortDate(m.recall.date)}, recall {m.recall.number})</span></p>
    <ul class="small evidence" aria-label="Why it matched">
      {#each m.evidence as e, i (i)}<li>{e}</li>{/each}
    </ul>
    {#if m.recall.hazard}<p class="small"><strong>Hazard:</strong> {m.recall.hazard}</p>{/if}
    {#if m.recall.remedy}<p class="small"><strong>What to do:</strong> {m.recall.remedy}</p>{/if}
    <div class="row">
      <button class="primary" onclick={() => openNotice(m.recall.url)}>Read the official notice</button>
      {#if dismissed}
        <button class="quiet" onclick={() => undo(m)}>Show it again</button>
      {:else}
        <button class="quiet" onclick={() => notMine(m)}>Not mine</button>
      {/if}
    </div>
  </li>
{/snippet}

<section aria-labelledby="r-h">
  <p><a href="#/home">← Home facts</a></p>
  <h1 id="r-h">Product recalls</h1>
  {#if error}
    <p role="alert">{error}</p>
  {:else if !r}
    <p class="muted">Loading…</p>
  {:else if !r.enabled}
    <div class="card stack">
      <p>
        Check your things against US product recalls. Your phone downloads the public recall list from the US
        Consumer Product Safety Commission; nothing about your home is sent.
      </p>
      <p class="small muted">
        Once on, it checks by itself: through your household's sync server about every hour if you sync (the
        server keeps the public list; it is never told what you own), otherwise straight from the CPSC about once a
        day. Without sync the first check downloads about ten years of recalls (roughly 13 MB). You get a
        notification only when a recall names the exact model of one of your things.
      </p>
      <p><button class="primary" onclick={() => setOn(true)} data-testid="recalls-on">Turn on recall checks</button></p>
    </div>
  {:else}
    <p class="small muted" data-testid="recall-status">
      {#if r.synced_to}
        {r.stored} recalls on this device, up to {shortDate(r.synced_to)}{#if r.checked_at}; checked {when(r.checked_at)}{/if}.
      {:else}
        Not downloaded yet.
      {/if}
      {#if r.source.sync && !r.source.direct_reason}
        Checked through your sync server about every hour.
      {:else if r.source.direct_reason}
        {SOURCE[r.source.direct_reason]}
      {/if}
      {#if r.source.feed_error}<br />The sync server's recall feed: {r.source.feed_error}{/if}
    </p>
    <p class="row">
      <button onclick={check} disabled={busy} data-testid="recalls-check">{busy ? progress || 'Checking…' : 'Check now'}</button>
    </p>
    {#if r.synced_to}
      {#if r.matches.length === 0}
        <p data-testid="no-recalls">No recall names the model of any of your things.</p>
      {:else}
        <p>
          These recalls name the model of one of your things. Check the model number on the thing against the
          official notice, then follow its steps.
        </p>
        <ul class="stack list">{#each r.matches as m (m.item_id + m.recall.number)}{@render match(m, false)}{/each}</ul>
      {/if}
      {#if r.quiet.length}
        <h2>Add a model number to check these exactly</h2>
        <p class="small muted">
          These things have a brand but no model recorded, and there are recalls for that brand and kind of thing.
          Most will not be yours. With the model added, Housewright can tell, and unrelated recalls stop showing.
        </p>
        <ul class="stack list">
          {#each r.quiet as q (q.item_id)}
            <li class="card quiet" data-testid="recall-quiet">
              <h3><a href={`#/thing/${q.item_id}`}>{q.item_name}</a>{#if q.room_name}<span class="muted small"> · {q.room_name}</span>{/if}</h3>
              <p class="small">
                {q.recalls.length} {q.recalls.length === 1 ? 'recall' : 'recalls'} for {q.make} products of this kind. No
                model number is recorded for this {q.item_name.toLowerCase()}.
              </p>
              <div class="row">
                <a class="button primary" href={`#/thing/${q.item_id}/label`}>Photograph the label</a>
                <a class="button" href={`#/thing/${q.item_id}/edit`}>Type the model</a>
              </div>
              <p>
                <button class="quiet small" onclick={() => (openQuiet[q.item_id] = !openQuiet[q.item_id])}>
                  {openQuiet[q.item_id] ? 'Hide' : 'Show'} the {q.recalls.length === 1 ? 'recall' : 'recalls'}
                </button>
                <button class="quiet small" onclick={() => noneMine(q)}>None of these are mine</button>
              </p>
              {#if openQuiet[q.item_id]}
                <ul class="small evidence">
                  {#each q.recalls as m (m.recall.number)}
                    <li>
                      {m.recall.title} ({shortDate(m.recall.date)})
                      <button class="quiet small" onclick={() => openNotice(m.recall.url)}>Official notice</button>
                    </li>
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    {#if r.dismissed.length}
      <p>
        <button class="quiet small" onclick={() => (showDismissed = !showDismissed)}>
          {showDismissed ? 'Hide' : 'Show'} {r.dismissed.length} marked “not mine”
        </button>
      </p>
      {#if showDismissed}
        <ul class="stack list">{#each r.dismissed as m (m.item_id + m.recall.number)}{@render match(m, true)}{/each}</ul>
      {/if}
    {/if}
    <p class="small muted">
      Recall data: US Consumer Product Safety Commission (public domain). Only recalls announced in the US are
      covered.
    </p>
    <p><button class="quiet small" onclick={() => setOn(false)}>Turn off recall checks and remove the downloaded list</button></p>
  {/if}
</section>

<style>
  .list {
    list-style: none;
    padding: 0;
  }
  .strong {
    border-left: 4px solid var(--accent);
  }
  .quiet {
    background: var(--surface-2);
  }
  h3 {
    margin: 0.2rem 0;
    font-size: 1.05rem;
  }
  .evidence {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
