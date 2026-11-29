<script lang="ts">
  // A job link for a contractor (Phase 12, D-23): they see only this task,
  // and what the household chooses to include. What they send back is a
  // suggestion: it becomes a completion only when someone here confirms.
  import { call, type ContractorInfo, type LinkInfo, type TaskDetail, type AttachmentInfo } from '../lib/api';
  import { toast } from '../lib/state.svelte';
  import { errorText } from '../lib/actions';
  import { attachmentUrl, isShowableImage } from '../lib/files';

  let { taskId }: { taskId: string } = $props();
  let t = $state<TaskDetail | null>(null);
  let contractors = $state<ContractorInfo[]>([]);
  let photos = $state<AttachmentInfo[]>([]);
  let thumbs = $state<Record<string, string>>({});
  let contractorId = $state('');
  let steps = $state(true);
  let place = $state(true);
  let notes = $state('');
  let chosen = $state<string[]>([]);
  let days = $state(30);
  let made = $state<LinkInfo | null>(null);
  let busy = $state(false);
  // A thing marked sensitive is never named, located or shown through a
  // link (L1).
  let sensitiveThing = $state(false);

  $effect(() => {
    call('task', { id: taskId }).then(async (d) => {
      t = d;
      if (d.card.item_id) {
        sensitiveThing = (await call('item', { id: d.card.item_id })).sensitive;
        if (sensitiveThing) {
          // Warn, don't block (D-193): the place, photos and parts list are
          // left out; the steps start unticked.
          place = false;
          steps = false;
          return;
        }
        const all = await call('attachments', { about_kind: 'item', about_id: d.card.item_id });
        photos = all.filter((a) => isShowableImage(a.media_type) && !a.sensitive);
        for (const a of photos) attachmentUrl(a.id, a.media_type, true).then((u) => (thumbs[a.id] = u)).catch(() => {});
      }
    });
    call('contractors').then((c) => (contractors = c));
  });

  async function make(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      made = await call('create_job_link', {
        task_id: taskId,
        contractor_id: contractorId || undefined,
        include_steps: steps,
        include_place: place,
        notes: notes || undefined,
        photo_ids: chosen,
        days,
      });
    } catch (err) {
      toast({ text: errorText(err) });
    } finally {
      busy = false;
    }
  }

  async function copy() {
    if (!made?.url) return;
    try {
      await navigator.clipboard.writeText(made.url);
      toast({ text: 'Link copied.' });
    } catch {
      toast({ text: 'Select the link and copy it.' });
    }
  }
</script>

<section aria-labelledby="jl-h">
  <p><a href={`#/task/${taskId}`}>← The task</a></p>
  <h1 id="jl-h">Send this job to a contractor</h1>
  {#if t}
    <p><strong>{t.card.title}</strong></p>
    {#if made?.url}
      <div class="card" data-testid="job-link-made">
        <p>Send this link to {made.contractor_name ?? 'the contractor'}. It shows only this job, and works for {days} days unless you stop it.</p>
        {#if made.qr_svg}<div class="qr">{@html made.qr_svg}</div>{/if}
        {#if place && !sensitiveThing && !made.shares.job?.place}
          <p class="small muted" data-testid="place-left-out">
            "Where it is" was left out: where this thing is kept is marked sensitive.
          </p>
        {/if}
        {#if chosen.length > (made.shares.job?.photos?.length ?? 0)}
          <p class="small muted" data-testid="photos-left-out">
            {chosen.length - (made.shares.job?.photos?.length ?? 0)} of the photos could not be read and were left out.
          </p>
        {/if}
        <p class="url"><code data-testid="job-link-url">{made.url}</code></p>
        <p class="row"><button onclick={copy}>Copy link</button> <a href="#/links">All links</a></p>
      </div>
    {:else}
      <form class="card" onsubmit={make}>
        <label for="jl-c">Who it is for</label>
        <select id="jl-c" bind:value={contractorId}>
          <option value="">Someone not in your contractors</option>
          {#each contractors as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
        <p class="small muted">They will see:</p>
        {#if sensitiveThing}
          <p class="small attention-text" data-testid="sensitive-thing">
            This thing is marked sensitive. The link leaves out its name, where it is, its photos and the parts list.
            The task's title still goes out as written ("{t.card.title}"), and so do the steps if you tick them: rename
            the task first if either names the thing.
          </p>
        {:else}
          <label class="check"><input type="checkbox" bind:checked={place} /> Where it is ({t.card.room_name ?? 'room'}{t.card.item_name ? `, ${t.card.item_name}` : ''})</label>
        {/if}
        <label class="check"><input type="checkbox" bind:checked={steps} /> The steps</label>
        <label for="jl-n">A note for them (optional)</label>
        <textarea id="jl-n" bind:value={notes} maxlength="2000" placeholder="The side door is open from 9."></textarea>
        {#if photos.length}
          <fieldset>
            <legend>Photos to include</legend>
            <div class="row">
              {#each photos.slice(0, 12) as a (a.id)}
                <label class="pick">
                  <input type="checkbox" value={a.id} bind:group={chosen} disabled={!chosen.includes(a.id) && chosen.length >= 4} />
                  {#if thumbs[a.id]}<img src={thumbs[a.id]} alt={a.name} />{:else}{a.name}{/if}
                </label>
              {/each}
            </div>
          </fieldset>
        {/if}
        <label for="jl-d">Works for</label>
        <select id="jl-d" bind:value={days}>
          <option value={7}>1 week</option>
          <option value={30}>30 days</option>
          <option value={90}>90 days</option>
        </select>
        <p class="small muted">Nothing else about your home is shared. Codes and anything marked sensitive never are.</p>
        <button class="primary" type="submit" disabled={busy}>Make the job link</button>
      </form>
    {/if}
  {/if}
</section>

<style>
  .attention-text {
    color: var(--attention);
  }
  .pick {
    display: flex;
    flex-direction: column;
    align-items: center;
    font-weight: 450;
  }
  .pick img {
    width: 5rem;
    height: 5rem;
    object-fit: cover;
    border-radius: 8px;
  }
  fieldset {
    border: 0;
    padding: 0;
  }
  .qr {
    max-width: 14rem;
    background: #fff;
    padding: 0.5rem;
    border-radius: 8px;
  }
  .url code {
    word-break: break-all;
  }
</style>
