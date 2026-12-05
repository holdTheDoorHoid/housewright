<script lang="ts">
  // Home details (D-368): what first run and the home questions set up, each
  // with its current value and a Change button that edits it in place. The
  // ZIP code comes first: it is the one people most often get wrong.
  import { call, type ClimateInfo, type HomeDetails, type ProfileAnswers } from '../lib/api';
  import { app, refresh } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { climateLine, zipLooksRight, ZIP_SHAPE_NOTE, ZIP_UNKNOWN_NOTE } from '../lib/climate';
  import { QUESTIONS, fromProfile, summary, toSend } from '../lib/questions';
  import ZipField from './ZipField.svelte';
  import QuestionParts from './QuestionParts.svelte';

  let d = $state<HomeDetails | null>(null);
  let loadError = $state<string | null>(null);
  /** The row being changed. */
  let editing = $state<string | null>(null);
  let text = $state('');
  let zipClimate = $state<ClimateInfo | null>(null);
  let draft = $state<ProfileAnswers>({});
  let busy = $state(false);
  let rowError = $state<string | null>(null);
  /** The row just saved, and what to say about it. */
  let saved = $state<{ key: string; text: string } | null>(null);

  $effect(() => {
    void app.tick;
    call('home_details')
      .then((x) => (d = x))
      .catch((e) => (loadError = errorText(e)));
  });

  const answers = $derived(fromProfile(d?.profile ?? null));
  const questions = QUESTIONS.filter((q) => q.id !== 'zip');

  const FALLBACK_ZONES = [
    'America/New_York',
    'America/Chicago',
    'America/Denver',
    'America/Phoenix',
    'America/Los_Angeles',
    'America/Anchorage',
    'Pacific/Honolulu',
    'America/Puerto_Rico',
    'America/Toronto',
    'America/Vancouver',
    'Europe/London',
    'Europe/Dublin',
    'Europe/Paris',
    'Europe/Berlin',
    'Australia/Sydney',
    'Pacific/Auckland',
    'UTC',
  ];
  function zones(current: string): string[] {
    let list: string[];
    try {
      const s = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf;
      list = s ? s('timeZone') : FALLBACK_ZONES;
    } catch {
      list = FALLBACK_ZONES;
    }
    if (!list.length) list = FALLBACK_ZONES;
    return list.includes(current) ? list : [current, ...list];
  }
  /** "America/New_York" reads as "America / New York". */
  const zoneLabel = (z: string) => z.replaceAll('_', ' ').replaceAll('/', ' / ');

  function open(key: string, value = '') {
    editing = key;
    text = value;
    rowError = null;
    saved = null;
    zipClimate = d?.climate ?? null;
    draft = { ...answers };
  }

  function cancel() {
    editing = null;
    rowError = null;
  }

  async function save(key: string, run: () => Promise<string>) {
    busy = true;
    rowError = null;
    try {
      const said = await run();
      editing = null;
      saved = { key, text: said };
      app.status = await call('status');
      refresh();
    } catch (e) {
      rowError = errorText(e);
    } finally {
      busy = false;
    }
  }

  function zipSaid(x: HomeDetails): string {
    if (!x.zip) return 'ZIP code cleared. Seasonal jobs use general dates.';
    return climateLine(x.climate) ?? ZIP_UNKNOWN_NOTE;
  }

  const saveZip = (zip: string) =>
    save('zip', async () => {
      if (zip.trim() && !zipLooksRight(zip)) throw new Error(ZIP_SHAPE_NOTE);
      d = await call('set_zip', { zip: zip.trim() });
      return `Saved. ${zipSaid(d)}`;
    });

  const saveHomeName = () =>
    save('home', async () => {
      await call('save_property', { id: d!.property_id, name: text });
      d = await call('home_details');
      return 'Saved.';
    });

  const saveMyName = () =>
    save('me', async () => {
      d = await call('set_my_name', { name: text });
      return 'Saved.';
    });

  const saveHousehold = () =>
    save('household', async () => {
      d = await call('set_household_name', { name: text });
      return 'Saved.';
    });

  const saveZone = () =>
    save('tz', async () => {
      d = await call('set_time_zone', { time_zone: text });
      return 'Saved. Due dates and reminder times now follow this time zone.';
    });

  const saveAnswer = (id: string) =>
    save(`q-${id}`, async () => {
      const plan = await call('onboard', { profile: toSend(draft) });
      d = await call('home_details');
      return plan.new_things === 0
        ? 'Saved. Nothing new came up.'
        : `Saved. ${plan.new_things} new ${plan.new_things === 1 ? 'thing was' : 'things were'} added, with suggested jobs switched off.`;
    });

  function submit(e: SubmitEvent, run: () => void) {
    e.preventDefault();
    run();
  }
</script>

{#snippet value(key: string, label: string, shown: string | null, empty: string, allowed: boolean, reason: string, start: string = shown ?? '')}
  <div class="head">
    <div class="what">
      <span class="label" id="hd-{key}">{label}</span>
      <span class="value" class:muted={!shown} data-testid="hd-value-{key}">{shown ?? empty}</span>
    </div>
    {#if editing !== key}
      {#if allowed}
        <button class="quiet" aria-describedby="hd-{key}" onclick={() => open(key, start)}>Change</button>
      {:else}
        <span class="small muted">{reason}</span>
      {/if}
    {/if}
  </div>
{/snippet}

{#snippet status(key: string)}
  {#if saved?.key === key}<p class="small" role="status" data-testid="hd-saved">{saved.text}</p>{/if}
  {#if editing === key && rowError}<p class="small" role="alert">{rowError}</p>{/if}
{/snippet}

{#snippet buttons(extra?: () => void, extraLabel?: string)}
  <p class="row">
    <button class="primary" type="submit" disabled={busy}>Save</button>
    <button type="button" class="quiet" onclick={cancel} disabled={busy}>Cancel</button>
    {#if extra}<button type="button" class="quiet" onclick={extra} disabled={busy}>{extraLabel}</button>{/if}
  </p>
{/snippet}

<section aria-labelledby="hd-h">
  <p><a href="#/more">← More</a></p>
  <h1 id="hd-h">Home details</h1>
  {#if loadError}
    <p role="alert">{loadError}</p>
  {:else if !d}
    <p class="muted">Loading…</p>
  {:else}
    <p class="muted small">What you set up at the start. Change any of it here.</p>
    <p class="small">
      Want to go further? <a href="#/deep" data-testid="hd-deep">Get to know your home</a> asks a few more questions at a
      time and fills in your house binder.
    </p>
    {@const homeReason = 'Only an owner or a member can change this'}
    {@const ownerReason = 'Only an owner can change this'}
    <ul class="list card">
      <li data-testid="hd-row-zip">
        {@render value('zip', 'ZIP code', d.zip, 'Not answered', d.can.home, homeReason)}
        {#if editing === 'zip'}
          <form onsubmit={(e) => submit(e, () => saveZip(text))}>
            <ZipField id="hd-zip-input" bind:value={text} bind:climate={zipClimate} />
            <p class="small muted">Used only on this device, to look up your average frost dates for seasonal jobs. US only for now.</p>
            {@render buttons(d.zip ? () => saveZip('') : undefined, 'Clear the ZIP code')}
          </form>
        {:else if saved?.key !== 'zip'}
          <p class="small muted" data-testid="frost-line">{d.zip ? (climateLine(d.climate) ?? ZIP_UNKNOWN_NOTE) : 'Seasonal jobs use general dates.'}</p>
        {/if}
        {@render status('zip')}
      </li>

      <li>
        {@render value('home', 'This home’s name', d.home_name, 'Not set', d.can.home, homeReason)}
        {#if editing === 'home'}
          <form onsubmit={(e) => submit(e, saveHomeName)}>
            <label for="hd-home-input">This home’s name</label>
            <input id="hd-home-input" bind:value={text} required maxlength="120" />
            {@render buttons()}
          </form>
        {/if}
        {@render status('home')}
      </li>

      <li>
        {@render value('me', 'Your name', d.my_name, 'Not set', d.can.my_name, 'Set when it was connected')}
        {#if editing === 'me'}
          <form onsubmit={(e) => submit(e, saveMyName)}>
            <label for="hd-me-input">Your name</label>
            <input id="hd-me-input" bind:value={text} required maxlength="120" autocomplete="name" />
            <p class="small muted">Everyone in the household sees this name on the jobs you do.</p>
            {@render buttons()}
          </form>
        {/if}
        {@render status('me')}
      </li>

      <li>
        {@render value('household', 'Household name', d.household_name, 'Not set', d.can.household, ownerReason)}
        {#if editing === 'household'}
          <form onsubmit={(e) => submit(e, saveHousehold)}>
            <label for="hd-household-input">Household name</label>
            <input id="hd-household-input" bind:value={text} required maxlength="120" />
            {@render buttons()}
          </form>
        {/if}
        {@render status('household')}
      </li>

      <li>
        {@render value('tz', 'Time zone', zoneLabel(d.time_zone), 'Not set', d.can.household, ownerReason, d.time_zone)}
        {#if editing === 'tz'}
          <form onsubmit={(e) => submit(e, saveZone)}>
            <label for="hd-tz-input">Time zone</label>
            <select id="hd-tz-input" bind:value={text} aria-describedby="hd-tz-help">
              {#each zones(d.time_zone) as z (z)}
                <option value={z}>{zoneLabel(z)}</option>
              {/each}
            </select>
            <p class="small muted" id="hd-tz-help">
              Due dates and reminder times follow this time zone. Pick the one where the home is, even when you are away.
            </p>
            {@render buttons()}
          </form>
        {/if}
        {@render status('tz')}
      </li>
    </ul>

    <h2 id="hd-answers-h">Answers about the house</h2>
    <p class="muted small">
      Changing an answer can add things and suggested jobs. It never removes anything you already have.
    </p>
    <ul class="list card" aria-labelledby="hd-answers-h">
      {#each questions as q (q.id)}
        <li data-testid="hd-row-q-{q.id}">
          {@render value(`q-${q.id}`, q.title, summary(q, answers), 'Not answered', d.can.home, homeReason)}
          {#if editing === `q-${q.id}`}
            <form onsubmit={(e) => submit(e, () => saveAnswer(q.id))} aria-labelledby="hd-q-{q.id}">
              {#if q.help}<p class="small muted">{q.help}</p>{/if}
              <QuestionParts {q} bind:a={draft} />
              {@render buttons()}
            </form>
          {/if}
          {@render status(`q-${q.id}`)}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .list {
    list-style: none;
    padding: 0.1rem 1rem;
    margin: 0 0 1rem;
  }
  .list li {
    padding: 0.5rem 0;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.6rem;
    min-height: var(--tap);
  }
  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .label {
    font-weight: 550;
  }
  .value {
    overflow-wrap: anywhere;
  }
  .head > .small {
    text-align: right;
    max-width: 45%;
  }
  form {
    margin-top: 0.4rem;
  }
  select {
    max-width: 100%;
  }
</style>
