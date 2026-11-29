<script lang="ts">
  // Search across everything (D-320): things, tasks, jobs done (with their
  // notes: part numbers, where it was bought), contractors, home facts and
  // notes. Private values are never searched.
  import { call, type SearchHit } from '../lib/api';
  import { errorText } from '../lib/actions';

  let q = $state('');
  let hits = $state<SearchHit[] | null>(null);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function changed() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(run, 200);
  }
  async function run() {
    error = null;
    if (q.trim().length < 2) {
      hits = null;
      return;
    }
    try {
      hits = await call('search', { q });
    } catch (e) {
      error = errorText(e);
    }
  }

  const LABEL: Record<SearchHit['kind'], string> = {
    thing: 'Things',
    task: 'Tasks',
    job: 'Jobs done',
    contractor: 'Contractors',
    fact: 'Home facts',
    note: 'Notes',
  };
  const ORDER: SearchHit['kind'][] = ['thing', 'task', 'job', 'contractor', 'fact', 'note'];
  const groups = $derived(
    ORDER.map((k) => [k, (hits ?? []).filter((h) => h.kind === k)] as const).filter(([, hs]) => hs.length > 0),
  );
</script>

<section aria-labelledby="search-h">
  <h1 id="search-h">Search</h1>
  <label for="search-q" class="visually-hidden">Search for</label>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    id="search-q"
    type="search"
    placeholder="A thing, a model or part number, a contractor…"
    bind:value={q}
    oninput={changed}
    autofocus
    autocomplete="off"
  />
  {#if error}
    <p role="alert">{error}</p>
  {:else if hits && hits.length === 0}
    <p class="muted" role="status">Nothing found for “{q.trim()}”.</p>
  {:else if hits}
    <p class="visually-hidden" role="status">{hits.length} found</p>
    {#each groups as [kind, hs] (kind)}
      <h2>{LABEL[kind]}</h2>
      <ul class="list card" data-testid={`search-${kind}`}>
        {#each hs as h (h.kind + h.id)}
          <li>
            <a href={`#/${h.open}`}>
              <span class="title">{h.title}</span>
              {#if h.detail}<span class="muted small">{h.detail}</span>{/if}
            </a>
          </li>
        {/each}
      </ul>
    {/each}
  {:else}
    <p class="muted small">Every word you type must appear. Codes and other private details are never searched.</p>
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
    flex-direction: column;
    justify-content: center;
    min-height: var(--tap);
    padding: 0.4rem 0;
    color: inherit;
    text-decoration: none;
  }
  .title {
    font-weight: 600;
  }
</style>
