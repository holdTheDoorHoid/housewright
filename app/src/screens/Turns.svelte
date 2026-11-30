<script lang="ts">
  // Taking turns (D-350): two or more people share a recurring job. After one
  // of them marks it done, it passes to the next; whoever actually did it
  // counts, so covering for someone does not skip your own turn.
  import { call, type Member, type TaskDetail } from '../lib/api';
  import { refresh, toast } from '../lib/state.svelte';
  import { resync } from '../lib/reminders';
  import { errorText } from '../lib/actions';

  let {
    taskId,
    turns,
    onsaved,
    onclose,
  }: {
    taskId: string;
    turns: { id: string; name: string }[];
    onsaved: (t: TaskDetail) => void;
    onclose: () => void;
  } = $props();

  let people = $state<Member[]>([]);
  // svelte-ignore state_referenced_locally
  let chosen = $state<string[]>(turns.map((t) => t.id));
  let busy = $state(false);
  $effect(() => {
    call('members')
      .then((m) => (people = m.filter((p) => p.is_person !== false)))
      .catch(() => (people = []));
  });

  function toggle(id: string) {
    chosen = chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id];
  }

  async function save(members: string[]) {
    busy = true;
    try {
      await call('review', { id: taskId, action: 'set_turns', members });
      onsaved(await call('task', { id: taskId }));
      toast({ text: members.length ? 'Saved. It passes to the next person after each Done.' : 'No more turns. The owner stays as it is.' }, 4000);
      refresh();
      resync();
      onclose();
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      busy = false;
    }
  }
</script>

<div class="card sheet" role="group" aria-labelledby="turns-h" data-testid="turns">
  <h2 id="turns-h">Take turns</h2>
  <p class="muted small">
    Tick who shares this job. After each Done it goes to the next person, in the order you tick them. Whoever does it
    counts: if you cover someone's turn, the next turn is counted from you.
  </p>
  {#each people as p (p.id)}
    <label class="check">
      <input type="checkbox" checked={chosen.includes(p.id)} onchange={() => toggle(p.id)} />
      {p.name}{#if chosen.includes(p.id)}<span class="muted small"> · {chosen.indexOf(p.id) + 1}</span>{/if}
    </label>
  {/each}
  {#if chosen.length === 1}<p class="small" role="status">Choose at least one more person.</p>{/if}
  <div class="row">
    <button class="primary" disabled={busy || chosen.length < 2} onclick={() => save(chosen)}>Save turns</button>
    {#if turns.length}<button disabled={busy} onclick={() => save([])}>Stop taking turns</button>{/if}
    <button class="quiet" onclick={onclose}>Cancel</button>
  </div>
</div>
