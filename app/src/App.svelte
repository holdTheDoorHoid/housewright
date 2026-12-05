<script lang="ts">
  import { autoCheckLibrary } from './lib/library';
  import { autoCheckRecalls } from './lib/recalls';
  import { onMount } from 'svelte';
  import { connect, call, onCommand, ApiFailure, type Status } from './lib/api';
  import { onStopped } from './lib/api/stopped';
  import { STOPPED_TEXT } from './lib/api/worker-guard';
  import { changed, startSync } from './lib/sync';
  import Sync from './screens/Sync.svelte';
  import Extras from './screens/Extras.svelte';
  import HomeAssistant from './screens/HomeAssistant.svelte';
  import { app, go, refresh, noticeHash } from './lib/state.svelte';
  import { reminders, resync } from './lib/reminders';
  import { errorText } from './lib/actions';
  import Today from './screens/Today.svelte';
  import TaskDetail from './screens/TaskDetail.svelte';
  import Things from './screens/Things.svelte';
  import PlanTab from './screens/PlanTab.svelte';
  import More from './screens/More.svelte';
  import ImportHistory from './screens/ImportHistory.svelte';
  import Search from './screens/Search.svelte';
  import Thing from './screens/Thing.svelte';
  import AddThing from './screens/AddThing.svelte';
  import History from './screens/History.svelte';
  import Settings from './screens/Settings.svelte';
  import HomeDetails from './screens/HomeDetails.svelte';
  import DeepQuestions from './screens/DeepQuestions.svelte';
  import FirstRun from './screens/FirstRun.svelte';
  import Questions from './screens/Questions.svelte';
  import StartingPlan from './screens/StartingPlan.svelte';
  import Suggested from './screens/Suggested.svelte';
  import Home from './screens/Home.svelte';
  import Costs from './screens/Costs.svelte';
  import Labels from './screens/Labels.svelte';
  import Scan from './screens/Scan.svelte';
  import Binder from './screens/Binder.svelte';
  import Plans from './screens/Plans.svelte';
  import Contractors from './screens/Contractors.svelte';
  import Contractor from './screens/Contractor.svelte';
  import Warranties from './screens/Warranties.svelte';
  import Recalls from './screens/Recalls.svelte';
  import Insurance from './screens/Insurance.svelte';
  import Inventory from './screens/Inventory.svelte';
  import Supplies from './screens/Supplies.svelte';
  import Shopping from './screens/Shopping.svelte';
  import PropertySwitcher from './screens/PropertySwitcher.svelte';
  import ChooseProperty from './screens/ChooseProperty.svelte';
  import Portfolio from './screens/Portfolio.svelte';
  import Properties from './screens/Properties.svelte';
  import Links from './screens/Links.svelte';
  import JobLink from './screens/JobLink.svelte';
  import Reports from './screens/Reports.svelte';
  import Report from './screens/Report.svelte';
  import Inspections from './screens/Inspections.svelte';
  import AlarmLog from './screens/AlarmLog.svelte';
  import Inspection from './screens/Inspection.svelte';
  import PreviewNotice from './screens/PreviewNotice.svelte';
  import { PREVIEW } from './lib/preview';

  let fatal = $state<{ text: string; locked: boolean; stopped?: boolean } | null>(null);

  async function pending() {
    const p = await reminders().takePendingAction();
    if (p?.action === 'reschedule') go(`#/task/${p.taskId}/reschedule`);
    else if (p?.action === 'open') go(`#/task/${p.taskId}`);
    else if (p?.action === 'open_item') go(`#/thing/${p.taskId}`);
    else if (p?.action === 'open_notice') go(noticeHash(p.taskId));
  }

  function started(s: Status, fresh = false) {
    app.status = s;
    if (fresh) go('#/questions');
    if (s.initialized) {
      resync();
      pending();
      void startSync();
      // Weekly, only when switched on in Settings (D-148).
      void autoCheckLibrary();
      // While recall checks are on: the sync server's feed about hourly, or
      // the CPSC about daily (D-154). Quiet unless something is found.
      void autoCheckRecalls();
    }
  }

  onMount(() => {
    onCommand(changed);
    const offStopped = onStopped(() => (fatal = { text: STOPPED_TEXT, locked: false, stopped: true }));
    (async () => {
      try {
        await connect();
        started(await call('status'));
      } catch (e) {
        fatal = { text: errorText(e), locked: e instanceof ApiFailure && e.code === 'locked' };
      }
    })();
    // A notification's Done button may have changed data while we were hidden.
    const onVisible = () => {
      if (document.visibilityState === 'visible' && app.status?.initialized) {
        refresh();
        pending();
      }
    };
    document.addEventListener('visibilitychange', onVisible);
    // The iOS plugin says when a notification was answered while the app
    // was already on screen (Done recorded, or a tap to open something).
    const onNative = () => {
      if (app.status?.initialized) {
        refresh();
        pending();
      }
    };
    window.addEventListener('housewright:native', onNative);
    return () => {
      offStopped();
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('housewright:native', onNative);
    };
  });

  // Four areas, one job each (owner-approved mockup, 2026-11-29): Today
  // (do), House (the things), Plan (every task), More (records, supplies,
  // rentals, settings).
  const tabs = [
    { hash: '#/', name: 'today', label: 'Today' },
    { hash: '#/things', name: 'things', label: 'House' },
    { hash: '#/tasks', name: 'tasks', label: 'Plan' },
    { hash: '#/more', name: 'more', label: 'More' },
  ];
  // Screens about one property (Phase 12): with "All properties" in view
  // they ask which property first.
  const oneProperty: Record<string, string> = {
    home: 'The home facts sheet',
    binder: 'The house binder',
    plans: 'A floor plan',
    insurance: 'The insurance inventory',
    questions: 'The home questions',
    'home-details': 'Home details',
    deep: 'Get to know your home',
    plan: 'The starting plan',
    add: 'Adding a thing',
    labels: 'A sticker sheet',
  };
  const choose = $derived(app.status?.all_properties ? (oneProperty[app.route.name] ?? null) : null);

  const house = ['things', 'thing', 'add', 'scan', 'search', 'labels', 'home', 'plans', 'warranties', 'recalls', 'inventory'];
  const plan = ['tasks', 'plan', 'suggested'];
  const current = $derived(
    app.route.name === 'today' || app.route.name === 'task'
      ? 'today'
      : house.includes(app.route.name)
        ? 'things'
        : plan.includes(app.route.name)
          ? 'tasks'
          : 'more',
  );
</script>

{#if fatal}
  <main class="page">
    {#if PREVIEW}<PreviewNotice />{/if}
    <h1>{fatal.locked ? 'Already open elsewhere' : fatal.stopped ? 'Housewright stopped' : 'Something went wrong'}</h1>
    <p role="alert">{fatal.text}</p>
    {#if fatal.stopped}
      <button class="primary" onclick={() => location.reload()}>Reload</button>
    {/if}
    {#if fatal.locked}
      <p class="muted">
        Housewright keeps your data in this browser and only one tab can use it at a time, so nothing
        gets overwritten.
      </p>
      <button class="primary" onclick={() => location.reload()}>Try again</button>
    {/if}
  </main>
{:else if !app.status}
  <main class="page">{#if PREVIEW}<PreviewNotice />{/if}<p class="muted">Opening…</p></main>
{:else if !app.status.initialized}
  <main class="page">{#if PREVIEW}<PreviewNotice />{/if}<FirstRun ondone={started} /></main>
{:else}
  <main class="page">
    {#if PREVIEW}<PreviewNotice />{/if}
    {#if app.route.name !== 'questions'}<PropertySwitcher />{/if}
    {#if choose}<ChooseProperty what={choose} links={app.route.name === 'home'} />
    {:else if app.route.name === 'today'}<Today />
    {:else if app.route.name === 'task'}{#key app.route.id}<TaskDetail id={app.route.id} sheet={app.route.sheet} />{/key}
    {:else if app.route.name === 'things'}<Things />
    {:else if app.route.name === 'tasks'}<PlanTab />
    {:else if app.route.name === 'more'}<More />
    {:else if app.route.name === 'search'}<Search />
    {:else if app.route.name === 'thing'}{#key `${app.route.id}/${app.route.edit ?? ''}`}<Thing id={app.route.id} edit={app.route.edit ?? null} />{/key}
    {:else if app.route.name === 'add'}<AddThing />
    {:else if app.route.name === 'history'}<History />
    {:else if app.route.name === 'settings'}<Settings />
    {:else if app.route.name === 'home-details'}<HomeDetails />
    {:else if app.route.name === 'deep'}{#key app.route.section}<DeepQuestions section={app.route.section} />{/key}
    {:else if app.route.name === 'import-history'}<ImportHistory />
    {:else if app.route.name === 'sync'}<Sync />
    {:else if app.route.name === 'extras'}{#if PREVIEW}<More />{:else}<Extras />{/if}
    {:else if app.route.name === 'home-assistant'}<HomeAssistant />
    {:else if app.route.name === 'questions'}{#key app.route.redo}<Questions redo={app.route.redo} />{/key}
    {:else if app.route.name === 'plan'}<StartingPlan />
    {:else if app.route.name === 'suggested'}<Suggested />
    {:else if app.route.name === 'home'}<Home />
    {:else if app.route.name === 'costs'}<Costs />
    {:else if app.route.name === 'labels'}<Labels />
    {:else if app.route.name === 'scan'}<Scan />
    {:else if app.route.name === 'binder'}<Binder />
    {:else if app.route.name === 'contractors'}<Contractors />
    {:else if app.route.name === 'contractor'}{#key app.route.id}<Contractor id={app.route.id} />{/key}
    {:else if app.route.name === 'warranties'}<Warranties />
    {:else if app.route.name === 'recalls'}<Recalls />
    {:else if app.route.name === 'insurance'}<Insurance />
    {:else if app.route.name === 'supplies'}<Supplies />
    {:else if app.route.name === 'shopping'}<Shopping />
    {:else if app.route.name === 'inventory'}{#key app.route.add}<Inventory add={app.route.add} />{/key}
    {:else if app.route.name === 'plans'}{#key `${app.route.floor}/${app.route.place}`}<Plans floorId={app.route.floor} pinId={app.route.pin} placeItem={app.route.place} />{/key}
    {:else if app.route.name === 'portfolio'}<Portfolio />
    {:else if app.route.name === 'properties'}<Properties />
    {:else if app.route.name === 'links'}<Links />
    {:else if app.route.name === 'joblink'}{#key app.route.task}<JobLink taskId={app.route.task} />{/key}
    {:else if app.route.name === 'reports'}<Reports />
    {:else if app.route.name === 'report'}{#key app.route.id}<Report id={app.route.id} />{/key}
    {:else if app.route.name === 'inspections'}<Inspections />
    {:else if app.route.name === 'alarm-log'}<AlarmLog />
    {:else if app.route.name === 'inspection'}{#key app.route.id}<Inspection id={app.route.id} />{/key}
    {/if}
  </main>
  {#if app.route.name !== 'questions'}
  <nav aria-label="Main">
    {#each tabs as t (t.name)}
      <a href={t.hash} aria-current={current === t.name ? 'page' : undefined}>{t.label}</a>
    {/each}
  </nav>
  {/if}
{/if}

{#if app.toast}
  <div class="toast" role="status" aria-live="polite">
    <span>{app.toast.text}</span>
    {#each app.toast.actions ?? [] as a (a.label)}
      <button
        class="quiet"
        onclick={() => {
          app.toast = null;
          a.run();
        }}>{a.label}</button
      >
    {/each}
  </div>
{/if}

<style>
  .page {
    max-width: 40rem;
    margin: 0 auto;
    padding: calc(env(safe-area-inset-top) + 1rem) 1rem calc(6rem + env(safe-area-inset-bottom));
  }
  nav {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    display: flex;
    background: var(--surface);
    border-top: 1px solid var(--line);
    padding-bottom: env(safe-area-inset-bottom);
  }
  nav a {
    flex: 1;
    min-height: 60px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    text-decoration: none;
    font-weight: 550;
  }
  nav a[aria-current='page'] {
    color: var(--accent);
    box-shadow: inset 0 3px 0 var(--accent);
  }
  .toast {
    position: fixed;
    left: 0.75rem;
    right: 0.75rem;
    bottom: calc(70px + env(safe-area-inset-bottom));
    max-width: 38rem;
    margin: 0 auto;
    background: var(--text);
    color: var(--bg);
    border-radius: 12px;
    padding: 0.5rem 0.5rem 0.5rem 1rem;
    display: flex;
    align-items: center;
    gap: 0.25rem;
    flex-wrap: wrap;
  }
  .toast span {
    flex: 1;
  }
  .toast button {
    color: var(--bg);
    text-decoration: underline;
  }
</style>
