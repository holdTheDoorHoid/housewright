<script module lang="ts">
  export interface Tab {
    hash: string;
    name: string;
    label: string;
    icon: string;
  }
</script>

<script lang="ts">
  import Icon from './Icon.svelte';

  // The four tabs (owner-approved navigation, 2026-11-29), drawn as in
  // D-371: an icon above each word; the current tab has an outlined pill
  // and a bolder word, never colour alone.
  let { tabs, current }: { tabs: Tab[]; current: string } = $props();
</script>

<nav aria-label="Main">
  {#each tabs as t (t.name)}
    <a href={t.hash} aria-current={current === t.name ? 'page' : undefined} data-testid={`tab-${t.name}`}
      ><span class="pill-bg"><Icon name={t.icon} /></span><span class="tab-word">{t.label}</span></a
    >
  {/each}
</nav>

<style>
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
    min-width: 0;
    min-height: 60px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.1rem;
    padding: 0.35rem 0.1rem 0.45rem;
    color: var(--muted);
    text-decoration: none;
    font-weight: 600;
    font-size: 0.8rem;
    line-height: 1.2;
  }
  .pill-bg {
    display: grid;
    place-items: center;
    padding: 0.15rem 0.9rem;
    border-radius: 999px;
    /* Transparent until chosen, so nothing shifts. */
    border: 1.5px solid transparent;
  }
  .tab-word {
    max-width: 100%;
    overflow-wrap: anywhere;
    text-align: center;
  }
  /* The accent is 12:1 against the bar, well over 3:1. */
  nav a[aria-current='page'] {
    color: var(--text);
    font-weight: 800;
  }
  nav a[aria-current='page'] .pill-bg {
    border-color: var(--accent);
    background: var(--tab-pill);
  }
</style>
