<script lang="ts">
  // More: everything used now and then, in labelled groups instead of one
  // wall of buttons (owner-approved navigation, 2026-11-29). Rental tools
  // appear only when there is something to rent out (P3).
  import { app } from '../lib/state.svelte';
  import { call } from '../lib/api';
  import { PREVIEW } from '../lib/preview';
  import Icon from './Icon.svelte';

  const several = $derived((app.status?.properties.length ?? 0) > 1);
  let asked = $state(false);
  try {
    asked = localStorage.getItem('hw-show-rentals') === '1';
  } catch {
    /* private mode */
  }
  let inUse = $state(false);
  Promise.all([
    call('properties').then((ps) => ps.some((p) => p.units.length > 0)),
    call('share_links').then((l) => l.length > 0),
    call('inspections').then((i) => i.length > 0),
  ])
    .then((r) => (inUse = r.some(Boolean)))
    .catch(() => (inUse = false));
  const rentals = $derived(several || inUse || asked);
  function showRentals() {
    asked = true;
    try {
      localStorage.setItem('hw-show-rentals', '1');
    } catch {
      /* private mode */
    }
  }

  // Each row has one of the binder's icons beside its word (D-371).
  type Link = { href: string; label: string; hint?: string; icon: string };
  const records: Link[] = [
    { href: '#/binder', label: 'House binder', hint: 'Print', icon: 'book-open' },
    { href: '#/contractors', label: 'Contractors', icon: 'phone' },
    { href: '#/costs', label: 'Costs', icon: 'receipt' },
    { href: '#/insurance', label: 'Insurance list', icon: 'file-text' },
    { href: '#/history', label: 'Activity', hint: 'Who did what', icon: 'history' },
  ];
  const supplies: Link[] = [
    { href: '#/supplies', label: 'Tools and supplies', icon: 'wrench' },
    { href: '#/shopping', label: 'Shopping list', icon: 'clipboard-list' },
  ];
  const rentalLinks = $derived<Link[]>([
    ...(several ? [{ href: '#/portfolio', label: 'Your properties', icon: 'house' }] : []),
    { href: '#/reports', label: 'Problem reports', icon: 'triangle-alert' },
    { href: '#/links', label: 'Report and job links', icon: 'key-round' },
    { href: '#/inspections', label: 'Inspections', icon: 'clipboard-list' },
    { href: '#/alarm-log', label: 'Smoke and CO alarm log', hint: 'Per unit', icon: 'bell' },
  ]);
  const settings: Link[] = [
    { href: '#/home-details', label: 'Home details', hint: 'ZIP code, names, time zone', icon: 'house' },
    { href: '#/deep', label: 'Get to know your home', hint: 'Fills in your binder', icon: 'pencil-line' },
    { href: '#/settings', label: 'Reminders, calendar and settings', icon: 'settings' },
    { href: '#/sync', label: 'Sync and devices', icon: 'refresh-cw' },
    { href: '#/properties', label: 'Properties and units', icon: 'map' },
    { href: '#/home-assistant', label: 'Connect and extend', hint: 'Home Assistant', icon: 'lightbulb' },
    // No hosting in a preview build (D-366).
    ...(PREVIEW ? [] : [{ href: '#/extras', label: 'Hosting and extras', icon: 'plus' }]),
  ];
</script>

<section aria-labelledby="more-h">
  <h1 id="more-h">More</h1>

  {#snippet group(title: string, links: Link[], id: string)}
    <h2 id={id}>{title}</h2>
    <ul class="list card sec-slate" aria-labelledby={id}>
      {#each links as l (l.href)}
        <li>
          <!-- The hint sits under the word, so a long word never wraps for it. -->
          <a href={l.href}
            ><span class="chip"><Icon name={l.icon} /></span><span class="word"
              ><span>{l.label}</span>{#if l.hint}<span class="muted small">{l.hint}</span>{/if}</span
            ><span class="chev"><Icon name="chevron-right" size={1.1} /></span></a
          >
        </li>
      {/each}
    </ul>
  {/snippet}

  {@render group('Records', records, 'more-records')}
  {@render group('Supplies', supplies, 'more-supplies')}
  {#if rentals}
    {@render group('Rentals', rentalLinks, 'more-rentals')}
  {/if}
  {@render group('Settings', settings, 'more-settings')}
  {#if !rentals}
    <p class="muted small">
      Rent out a home, or part of this one?
      <button class="quiet" onclick={showRentals} data-testid="show-rentals">Show tools for tenants</button>
    </p>
  {/if}
</section>

<style>
  .list {
    list-style: none;
    padding: 0.1rem 0.85rem;
    margin: 0;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list a {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    min-height: var(--tap);
    padding: 0.35rem 0;
    color: inherit;
    text-decoration: none;
    font-weight: 600;
  }
  .list .word {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
  .list .small {
    font-weight: 400;
  }
  .chev {
    color: var(--muted);
    display: inline-flex;
  }
</style>
