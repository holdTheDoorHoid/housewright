<script lang="ts">
  import type { Card } from '../lib/api';
  import { dueText, dueBar, detailsText } from '../lib/format';
  import DueBar from './DueBar.svelte';
  import { markDone, errorText } from '../lib/actions';
  import { toast } from '../lib/state.svelte';
  import { sectionOf } from '../lib/sections';
  import Icon from './Icon.svelte';

  // `owner`: who owns it ("You", "Sam"), shown only when people share the
  // home (P8: everyone sees whose job it is).
  // `quietDue`: on Today, "Due today" and "Due now" go without saying, so
  // they are left to screen readers and the space goes to more jobs
  // (D-371). Any other wording ("Due in 3 days", "Was due Nov 30") stays.
  let {
    card,
    showDone = true,
    owner = null,
    quietDue = false,
  }: { card: Card; showDone?: boolean; owner?: string | null; quietDue?: boolean } = $props();
  let busy = $state(false);
  // The binder's section for its thing (D-371): icon, colour and name.
  const sec = $derived(sectionOf(card.category));
  const due = $derived(dueText(card));
  const quiet = $derived(quietDue && (due === 'Due today' || due === 'Due now'));
  const place = $derived(detailsText(card));

  async function done() {
    busy = true;
    try {
      await markDone(card);
    } catch (e) {
      toast({ text: errorText(e) });
    } finally {
      busy = false;
    }
  }
</script>

<li class={`card task ${sec.cls}`} data-testid="task-row" data-section={sec.key}>
  <a class="body" href={`#/task/${card.id}`}>
    <span class="chip"><Icon name={sec.icon} /></span>
    <span class="text">
      <span class="sec-label" data-testid="task-section">{sec.name}</span>
      <span class="title">{card.title}</span>
      <!-- One line of details: where, what, when, whose. -->
      <span class="small details" data-testid="task-details"
        >{#if place}<span>{place}</span>{/if}{#if quiet}<span class="visually-hidden">, {due}</span
          >{:else}{#if place}<span aria-hidden="true">{' · '}</span>{/if}<span
            class="due"
            class:attention={card.state === 'overdue'}
            ><span class:due-text={dueBar(card) !== null}>{due}</span><DueBar {card} /></span
          >{/if}{#if owner}<span class="owner" data-testid="task-owner"> · {owner}</span>{/if}</span
      >
      {#if card.needs_review}<span class="pill attention">Moved a few times: review</span>{/if}
    </span>
  </a>
  {#if showDone}
    <!-- Done stays the only filled button; Later opens "when would suit you?" (P7). -->
    <div class="acts">
      <button class="primary done" onclick={done} disabled={busy} aria-label={`Done: ${card.title}`}>
        <Icon name="check" size={1.1} />Done
      </button>
      <a class="button later" href={`#/task/${card.id}/reschedule`} aria-label={`Later: ${card.title}`}
        ><Icon name="clock" size={1.15} />Later</a
      >
    </div>
  {/if}
</li>

<style>
  .task {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    list-style: none;
    padding: 0.65rem 0.75rem;
  }
  .body {
    display: flex;
    align-items: flex-start;
    gap: 0.7rem;
    color: inherit;
    text-decoration: none;
    min-height: var(--tap);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
  }
  .title {
    font-weight: 700;
    font-size: 1.05rem;
    line-height: 1.25;
  }
  .details {
    color: var(--muted);
  }
  .due.attention {
    color: var(--attention);
    font-weight: 600;
  }
  .owner {
    color: var(--text);
    font-weight: 600;
  }
  /* Done and Later side by side, full width, at least 48px tall, also at
     the largest text on a 390px phone. On a narrower one they stack
     rather than squeeze. */
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .acts > * {
    flex: 1 1 5.5rem;
    min-height: max(48px, var(--tap));
    padding: 0 0.6rem;
  }
  .later {
    color: var(--text);
  }
</style>
