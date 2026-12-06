<script lang="ts">
  import { call, type Today, type Card, type Member, type WarrantyRow } from '../lib/api';
  import { app } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import TaskRow from './TaskRow.svelte';
  import SuggestionCard from './SuggestionCard.svelte';
  import Portfolio from './Portfolio.svelte';
  import Focus from './Focus.svelte';
  import { PREVIEW } from '../lib/preview';
  import { cardDue, notNow } from '../lib/deep';
  import type { DeepQuestions, ClimateInfo } from '../lib/api';
  import { seasonLine } from '../lib/season';
  import { longDate } from '../lib/format';
  import Icon from './Icon.svelte';

  let today = $state<Today | null>(null);
  let error = $state<string | null>(null);
  let dismissed = $state(false);
  let focusing = $state(false);

  // Things that need a decision come here as cards, so nobody has to
  // remember to visit Warranties or the shopping list (owner-approved
  // navigation, 2026-11-29). Only when there is something to act on.
  let ending = $state<WarrantyRow[]>([]);
  let toBuy = $state(0);
  $effect(() => {
    void app.tick;
    call('warranties')
      .then((w) => (ending = w.ending_soon.slice(0, 2)))
      .catch(() => (ending = []));
    call('shopping_list', {})
      .then((s) => (toBuy = s.to_buy))
      .catch(() => (toBuy = 0));
  });

  $effect(() => {
    void app.tick;
    call('today')
      .then((t) => {
        today = t;
        error = null;
      })
      .catch((e) => (error = errorText(e)));
  });

  async function back() {
    dismissed = true;
    await call('mark_seen');
  }

  // Housewright hosting's calm banner (D-199): from what this device last
  // saw, no network; dismissed, the same words do not come back.
  let banner = $state<string | null>(null);
  // Not in a preview build, which has no hosting (D-366).
  if (!PREVIEW) call('hosting_banner')
    .then((b) => {
      let seen: string | null = null;
      try {
        seen = localStorage.getItem('hw-banner-seen');
      } catch {
        /* private mode */
      }
      banner = b.banner && b.banner !== seen ? b.banner : null;
    })
    .catch(() => (banner = null));
  function hideBanner() {
    try {
      if (banner) localStorage.setItem('hw-banner-seen', banner);
    } catch {
      /* private mode */
    }
    banner = null;
  }

  // Whose job is it (P8)? Owners show once two or more people share the
  // home; then "Mine" narrows the list to the tasks that are yours.
  let people = $state<Member[]>([]);
  call('members')
    .then((ms) => (people = ms.filter((m) => m.is_person !== false)))
    .catch(() => (people = []));
  const shared = $derived(people.length > 1);
  const meId = $derived(app.status?.me?.id ?? null);
  let mine = $state(false);
  try {
    mine = localStorage.getItem('hw-today-mine') === '1';
  } catch {
    /* private mode */
  }
  function setMine(v: boolean) {
    mine = v;
    try {
      localStorage.setItem('hw-today-mine', v ? '1' : '0');
    } catch {
      /* private mode */
    }
  }
  function ownerOf(c: Card): string | null {
    if (!shared) return null;
    return c.owner_id === meId ? 'You' : c.owner_name;
  }
  const narrow = (cs: Card[]) => (shared && mine && meId ? cs.filter((c) => c.owner_id === meId) : cs);
  const tasks = $derived(today ? narrow(today.tasks) : []);
  const comingUp = $derived(today ? narrow(today.coming_up) : []);

  // A copy from a backup or another phone (SH-1): said once, until OK.
  let moved = $state<string | null>(null);
  call('sync_status')
    .then((s) => (moved = s.moved_copy?.text ?? null))
    .catch(() => (moved = null));
  async function movedSeen() {
    moved = null;
    await call('sync_dismiss_notices').catch(() => {});
  }

  // "Get to know your home" (D-369): offered calmly once first run is
  // done, until about half is answered; "Not now" hides it for 30 days.
  let deep = $state<DeepQuestions | null>(null);
  let deepLater = $state(false);
  $effect(() => {
    if (!today?.has_profile) return;
    call('deep_questions')
      .then((d) => (deep = d))
      .catch(() => (deep = null));
  });
  const showDeep = $derived(!deepLater && cardDue(deep, !!today?.has_profile));
  function deepNotNow() {
    notNow();
    deepLater = true;
  }

  // The season and the next frost landmark, from the home's ZIP code
  // (D-371). No ZIP code, no line.
  let climate = $state<ClimateInfo | null>(null);
  $effect(() => {
    void app.tick;
    call('profile')
      .then((p) => (climate = p.climate))
      .catch(() => (climate = null));
  });
  const season = $derived(climate ? seasonLine(new Date(), climate) : null);

  const showWelcome = $derived(!!today?.welcome_back && !dismissed && today.welcome_back.focus.length > 0);
</script>

<section aria-labelledby="today-h">
  <p class="date muted small" data-testid="today-date">{longDate()}</p>
  <h1 id="today-h">Today</h1>
  <!-- One line only: the shorter wording at the larger text sizes. -->
  {#if season}<p class="season muted small" data-testid="season-line">
      <Icon name={season.icon} size={1.05} /><span class="long">{season.text}</span><span class="short"
        >{season.short}</span
      >
    </p>{/if}
  {#if banner}
    <div class="card" role="status" data-testid="hosting-banner">
      <p class="small">{banner}</p>
      <p class="row"><a class="button" href="#/sync">See hosting</a> <button class="quiet" onclick={hideBanner}>OK</button></p>
    </div>
  {/if}
  {#if moved}
    <div class="card" role="status" data-testid="moved-copy">
      <p class="small">{moved}</p>
      <p class="row"><a class="button" href="#/sync">How</a> <button class="quiet" onclick={movedSeen}>OK</button></p>
    </div>
  {/if}
  {#if app.status?.all_properties}<Portfolio compact />{/if}
  {#if shared && meId && today && !showWelcome}
    <div class="seg" role="group" aria-label="Whose tasks">
      <button type="button" aria-pressed={!mine} onclick={() => setMine(false)}>Everyone</button>
      <button type="button" aria-pressed={mine} onclick={() => setMine(true)}>Mine</button>
    </div>
  {/if}
  {#if error}
    <p role="alert">{error}</p>
  {:else if !today}
    <p class="muted">Loading…</p>
  {:else if showWelcome && today.welcome_back}
    <div class="card welcome" data-testid="welcome-back">
      <h2>Welcome back</h2>
      <p>
        Here {today.welcome_back.focus.length === 1 ? 'is the one thing' : `are the ${today.welcome_back.focus.length} things`}
        that matter most right now. The rest can wait.
      </p>
      <ul class="stack list">
        {#each today.welcome_back.focus as card (card.id)}
          <TaskRow {card} owner={ownerOf(card)} quietDue />
        {/each}
      </ul>
      <button class="quiet" onclick={back}>Show my full list</button>
    </div>
  {:else}
    {#if tasks.length === 0}
      <div class="card">
        {#if mine && today.tasks.length > 0}
          <p>Nothing of yours needs doing right now.</p>
          <p class="muted small">{today.tasks.length === 1 ? 'One task is' : `${today.tasks.length} tasks are`} due for others.</p>
        {:else if today.active_count === 0}
          <p>No tasks are switched on yet.</p>
          {#if !today.has_profile}
            <p class="muted">
              Answer about 10 questions about your home (about 3 minutes) and Housewright will suggest a
              small plan. Or add a thing yourself, like a smoke alarm.
            </p>
            <p class="row">
              <a class="button primary" href="#/questions">Answer the home questions</a>
              <a class="button" href="#/add">Add a thing</a>
            </p>
          {:else}
            <p class="muted">
              Add a thing in your home, like a smoke alarm or water heater, and Housewright will suggest
              a small plan.
            </p>
            <p><a class="button primary" href="#/add">Add a thing</a></p>
          {/if}
        {:else}
          <p>Nothing needs doing right now.</p>
        {/if}
      </div>
    {:else if focusing}
      <Focus cards={today.tasks} onclose={() => (focusing = false)} />
    {:else}
      <!-- Its own quiet row, not a card's button: it opens the most
           important job and walks through its steps one at a time. -->
      <button class="focus-start" onclick={() => (focusing = true)} data-testid="do-one-now"
        ><span>Walk me through one job</span><Icon name="arrow-right" size={1.1} /></button
      >
      <ul class="stack list" aria-label="Due now and soon">
        {#each tasks as card (card.id)}
          <TaskRow {card} owner={ownerOf(card)} quietDue />
        {/each}
      </ul>
    {/if}
    {#if today.recall_matches > 0}
      <a class="card recall" href="#/recalls" data-testid="recall-card">
        <strong>Product {today.recall_matches === 1 ? 'recall' : 'recalls'} for your things</strong>
        <span class="small">
          {today.recall_matches === 1 ? 'A US recall names the model of one of your things.' : `US recalls name the models of ${today.recall_matches} of your things.`}
          See what to do and the official notice.
        </span>
      </a>
    {:else if today.recall_quiet > 0}
      <a class="card recall quiet" href="#/recalls" data-testid="recall-quiet-card">
        <span class="small">
          {today.recall_quiet === 1 ? 'One thing has' : `${today.recall_quiet} things have`} a brand with recalls but no
          model number recorded. Add the model to check exactly.
        </span>
      </a>
    {/if}
    {#each ending as w (w.item_id)}
      <a class="card recall warranty" href={`#/thing/${w.item_id}`} data-testid="warranty-card">
        <strong>{w.name}: warranty ends in {w.days_left} {w.days_left === 1 ? 'day' : 'days'}</strong>
        <span class="small">Book a check-up while it is covered.</span>
      </a>
    {/each}
    {#if toBuy > 0}
      <a class="card recall quiet" href="#/shopping" data-testid="shopping-card">
        <span class="small">
          {toBuy === 1 ? 'One thing' : `${toBuy} things`} to buy for jobs coming up. See the shopping list.
        </span>
      </a>
    {/if}
    {#if showDeep && deep}
      <div class="card deep" data-testid="deep-card">
        <strong>Fill in your house binder, a few questions at a time</strong>
        <p class="small muted">
          Where things are, sizes, ages and the quirks only you know. {deep.answered} of {deep.total} answered. Stop whenever you
          like.
        </p>
        <p class="row"><a class="button primary" href="#/deep">Start</a> <button class="quiet" onclick={deepNotNow}>Not now</button></p>
      </div>
    {/if}
    {#if today.suggestion}
      {#key today.suggestion.key}<SuggestionCard suggestion={today.suggestion} />{/key}
    {/if}
    {#if comingUp.length > 0}
      <h2>Coming up</h2>
      <ul class="stack list">
        {#each comingUp as card (card.id)}
          <TaskRow {card} showDone={false} owner={ownerOf(card)} />
        {/each}
      </ul>
    {/if}
    {#if today.suggested_count > 0}
      <p class="muted small suggest">
        {today.suggested_count === 1 ? 'One more suggested task is' : `${today.suggested_count} more suggested tasks are`} switched off.
        <a href="#/suggested">See everything we suggested</a>
      </p>
    {/if}
    {#if today.skipped_tasks > 0}
      <p class="muted small" data-testid="skipped-tasks">
        {today.skipped_tasks === 1 ? '1 task' : `${today.skipped_tasks} tasks`} could not be shown because part of
        {today.skipped_tasks === 1 ? 'its record' : 'their records'} could not be read. Everything else here is
        up to date.
      </p>
    {/if}
  {/if}
</section>

<style>
  .seg {
    margin-bottom: 0.9rem;
  }
  .list {
    padding: 0;
    margin: 0;
  }
  .date {
    margin: 0;
  }
  h1 {
    margin-top: 0;
  }
  .season {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin: -0.55rem 0 0.6rem;
    white-space: nowrap;
    overflow: hidden;
  }
  .season span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .season .short {
    display: none;
  }
  :global(:root[data-text]) .season .long {
    display: none;
  }
  :global(:root[data-text]) .season .short {
    display: inline;
  }
  /* A quiet full-width row with an arrow: plainly not part of a card. */
  .focus-start {
    width: 100%;
    justify-content: space-between;
    margin: 0 0 0.75rem;
    padding: 0 0.25rem;
    border: 0;
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    border-radius: 0;
    background: transparent;
    color: var(--text);
    font-weight: 700;
  }
  .welcome h2 {
    margin-top: 0;
  }
  .suggest {
    margin-top: 1.5rem;
  }
  .recall {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    margin: 1rem 0;
    color: inherit;
    text-decoration: none;
    border-left: 4px solid var(--accent);
  }
  .recall.quiet {
    border-left-color: var(--line);
  }
  .deep {
    margin: 1rem 0;
  }
  .deep p {
    margin: 0.3rem 0 0;
  }
  .recall.warranty {
    border-left-color: var(--attention);
  }
</style>
