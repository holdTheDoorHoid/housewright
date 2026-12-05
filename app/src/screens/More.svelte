<script lang="ts">
  // More: everything used now and then, in labelled groups instead of one
  // wall of buttons (owner-approved navigation, 2026-11-29). Rental tools
  // appear only when there is something to rent out (P3).
  import { app } from '../lib/state.svelte';
  import { call } from '../lib/api';
  import { PREVIEW } from '../lib/preview';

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

  type Link = { href: string; label: string; hint?: string };
  const records: Link[] = [
    { href: '#/binder', label: 'House binder', hint: 'Print' },
    { href: '#/contractors', label: 'Contractors' },
    { href: '#/costs', label: 'Costs' },
    { href: '#/insurance', label: 'Insurance list' },
    { href: '#/history', label: 'Activity', hint: 'Who did what' },
  ];
  const supplies: Link[] = [
    { href: '#/supplies', label: 'Tools and supplies' },
    { href: '#/shopping', label: 'Shopping list' },
  ];
  const rentalLinks = $derived<Link[]>([
    ...(several ? [{ href: '#/portfolio', label: 'Your properties' }] : []),
    { href: '#/reports', label: 'Problem reports' },
    { href: '#/links', label: 'Report and job links' },
    { href: '#/inspections', label: 'Inspections' },
    { href: '#/alarm-log', label: 'Smoke and CO alarm log', hint: 'Per unit' },
  ]);
  const settings: Link[] = [
    { href: '#/home-details', label: 'Home details', hint: 'ZIP code, names, time zone' },
    { href: '#/deep', label: 'Get to know your home', hint: 'Fills in your binder' },
    { href: '#/settings', label: 'Reminders, calendar and settings' },
    { href: '#/sync', label: 'Sync and devices' },
    { href: '#/properties', label: 'Properties and units' },
    { href: '#/home-assistant', label: 'Connect and extend', hint: 'Home Assistant' },
    // No hosting in a preview build (D-366).
    ...(PREVIEW ? [] : [{ href: '#/extras', label: 'Hosting and extras' }]),
  ];
</script>

<section aria-labelledby="more-h">
  <h1 id="more-h">More</h1>

  {#snippet group(title: string, links: Link[], id: string)}
    <h2 id={id}>{title}</h2>
    <ul class="list card" aria-labelledby={id}>
      {#each links as l (l.href)}
        <li>
          <a href={l.href}><span>{l.label}</span>{#if l.hint}<span class="muted small">{l.hint}</span>{/if}</a>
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
    padding: 0.1rem 1rem;
    margin: 0;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list a {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.6rem;
    min-height: var(--tap);
    padding: 0.2rem 0;
    color: inherit;
    text-decoration: none;
    font-weight: 550;
  }
</style>
