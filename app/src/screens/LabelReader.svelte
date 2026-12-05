<script lang="ts" module>
  export interface LabelChoice {
    make: string;
    model: string;
    serial: string;
    template: { id: string; name: string } | null;
    /** An appliance library family the person accepted (D-148). */
    family: FamilyHit | null;
  }
</script>

<script lang="ts">
  // Read brand, model and serial from a photo of a rating plate (D-29),
  // on the device. Everything read is shown and can be corrected; nothing
  // is saved until the person says so.
  import { call, upload, type FamilyHit, type LabelRead, type LibraryMatch } from '../lib/api';
  import FamilySuggestion from './FamilySuggestion.svelte';
  import { readFile } from '../lib/files';
  import { errorText } from '../lib/actions';
  import { PREVIEW } from '../lib/preview';

  let {
    onuse,
    showTemplate = false,
  }: { onuse: (c: LabelChoice) => void; showTemplate?: boolean } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);
  let read = $state<LabelRead | null>(null);
  let make = $state('');
  let model = $state('');
  let serial = $state('');
  let useTemplate = $state(true);
  let family = $state<FamilyHit | null>(null);
  let suggestion = $state<LibraryMatch | null>(null);
  let declined = $state(false);
  // AI label reading on Housewright hosting (D-211): offered only when the
  // household switched it on, and only after showing the one photo that
  // would be sent.
  let aiOn = $state(false);
  let photo = $state<Uint8Array | null>(null);
  let photoUrl = $state<string | null>(null);
  let askAi = $state(false);
  // Never in a preview build, which has no hosting (D-366).
  if (!PREVIEW) call('hosting_banner')
    .then((b) => (aiOn = b.extras.includes('ai_labels')))
    .catch(() => (aiOn = false));

  function show(r: LabelRead) {
    read = r;
    family = null;
    declined = false;
    suggestion = r.family.families.length ? r.family : null;
    make = r.brand ?? '';
    model = r.model ?? '';
    serial = r.serial ?? '';
  }

  async function readWithAi() {
    if (!photo) return;
    busy = true;
    error = null;
    try {
      show(await upload('read_label_ai', {}, photo.slice()));
      askAi = false;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  // Fixing the make or model asks the library again.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!read) return;
    const mk = make.trim();
    const md = model.trim();
    const tpl = useTemplate ? (read.template?.id ?? null) : null;
    clearTimeout(timer);
    if (family || declined || !mk) {
      suggestion = null;
      return;
    }
    timer = setTimeout(() => {
      call('library_match', { make: mk, model: md, template: tpl })
        .then((m) => (suggestion = m.families.length ? m : null))
        .catch(() => (suggestion = null));
    }, 250);
  });

  function useFamily(h: FamilyHit) {
    family = h;
    if (h.corrected_model) model = h.corrected_model;
  }

  async function pick(e: Event) {
    const input = e.target as HTMLInputElement;
    const f = input.files?.[0];
    input.value = '';
    if (!f) return;
    busy = true;
    error = null;
    read = null;
    askAi = false;
    try {
      const bytes = await readFile(f);
      // A copy: sending the bytes to the worker hands them over.
      photo = bytes.slice();
      if (photoUrl) URL.revokeObjectURL(photoUrl);
      photoUrl = URL.createObjectURL(f);
      show(await upload('read_label', {}, bytes));
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function use() {
    onuse({
      make: make.trim(),
      model: model.trim(),
      serial: serial.trim(),
      template: useTemplate ? (read?.template ?? null) : null,
      family,
    });
    read = null;
  }
</script>

<div class="reader card" data-testid="label-reader">
  {#if !read}
    <p class="small muted">
      Take a photo of the label with the model and serial numbers (often inside a door or on the
      back). It is read on this device; nothing is sent anywhere.
    </p>
    <label class="button" for="label-photo">{busy ? 'Reading the label…' : 'Photograph the label'}</label>
    <input id="label-photo" class="hidden" type="file" accept="image/*" capture="environment" onchange={pick} disabled={busy} />
    {#if busy}<p class="small muted" role="status">This can take a few seconds.</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if aiOn && photo && !busy}<p><button type="button" onclick={() => (askAi = true)}>Read it with AI instead</button></p>{/if}
  {:else}
    {#if read.ai_confidence}
      <p class="small" data-testid="ai-read">Read by AI ({read.ai_confidence === "high" ? "fairly sure" : read.ai_confidence === "medium" ? "not completely sure" : "unsure"}). Check every character before using it.</p>
    {/if}
    <p><strong>Check what was read.</strong> Fix anything that is wrong; labels are hard to read and 0 and O look alike.</p>
    <label for="lr-make">Make</label>
    <input id="lr-make" bind:value={make} placeholder="Not found" />
    <label for="lr-model">Model</label>
    <input id="lr-model" bind:value={model} placeholder="Not found" />
    {#if read.model_alternatives.length}
      <p class="row small">Or: {#each read.model_alternatives as m (m)}<button type="button" class="quiet" onclick={() => (model = m)}>{m}</button>{/each}</p>
    {/if}
    <label for="lr-serial">Serial</label>
    <input id="lr-serial" bind:value={serial} placeholder="Not found" />
    {#if read.serial_alternatives.length}
      <p class="row small">Or: {#each read.serial_alternatives as m (m)}<button type="button" class="quiet" onclick={() => (serial = m)}>{m}</button>{/each}</p>
    {/if}
    {#if family}
      <p class="small" data-testid="family-chosen">
        Linked to <strong>{family.name}</strong> from the appliance library.
        <button type="button" class="quiet" onclick={() => (family = null)}>Remove</button>
      </p>
    {:else if suggestion}
      <FamilySuggestion match={suggestion} onuse={useFamily} onnone={() => (declined = true)} heading="What the label looks like" />
    {/if}
    {#if showTemplate && read.template}
      <label class="check"><input type="checkbox" bind:checked={useTemplate} /> It looks like a {read.template.name.toLowerCase()}: use that</label>
    {/if}
    <details>
      <summary>Everything the phone read ({read.lines.length} lines)</summary>
      <pre class="small">{read.lines.join('\n') || 'No text found.'}</pre>
    </details>
    <div class="row">
      <button type="button" class="primary" onclick={use}>Use these</button>
      <button type="button" class="quiet" onclick={() => (read = null)}>Try another photo</button>
      {#if aiOn && photo && !read.ai_confidence}<button type="button" class="quiet" onclick={() => (askAi = true)}>Read it with AI instead</button>{/if}
    </div>
  {/if}
  {#if askAi && photoUrl}
    <div class="card ai" data-testid="ai-confirm">
      <img src={photoUrl} alt="The label, as it would be sent" />
      <p class="small">This one photo will be sent to Housewright hosting and read by Anthropic's Claude. Nothing else is sent. The photo and what is read are not kept, and not used to train AI. You check the result before anything is saved.</p>
      <p class="row">
        <button type="button" class="primary" onclick={readWithAi} disabled={busy}>{busy ? "Reading…" : "Send this photo"}</button>
        <button type="button" class="quiet" onclick={() => (askAi = false)}>Cancel</button>
      </p>
      {#if error && read}<p role="alert">{error}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .ai img {
    max-width: 100%;
    max-height: 14rem;
    border-radius: 8px;
  }
  .reader {
    margin: 0.5rem 0 1rem;
  }
  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
  }
  label.button {
    margin: 0.4rem 0;
  }
  pre {
    white-space: pre-wrap;
    background: var(--surface-2);
    padding: 0.5rem;
    border-radius: 8px;
  }
  .check {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }
  .check input {
    width: 1.4rem;
    min-height: 1.4rem;
  }
  summary {
    min-height: var(--tap);
    display: flex;
    align-items: center;
    cursor: pointer;
    color: var(--accent);
  }
</style>
