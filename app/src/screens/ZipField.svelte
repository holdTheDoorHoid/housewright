<script lang="ts">
  // The ZIP code input with its climate lookup (D-64), shared by the home
  // questions and Home details (D-368).
  import { call, type ClimateInfo } from '../lib/api';
  import { errorText } from '../lib/actions';
  import { climateText, zipLooksRight, ZIP_SHAPE_NOTE, ZIP_UNKNOWN_NOTE } from '../lib/climate';

  let {
    value = $bindable(''),
    climate = $bindable(null),
    id = 'zip',
  }: { value?: string; climate?: ClimateInfo | null; id?: string } = $props();

  let note = $state<string | null>(null);

  async function lookup() {
    note = null;
    climate = null;
    const z = (value ?? '').trim();
    if (!z) return;
    if (!zipLooksRight(z)) {
      note = ZIP_SHAPE_NOTE;
      return;
    }
    try {
      climate = await call('climate_lookup', { zip: z });
      if (!climate) note = ZIP_UNKNOWN_NOTE;
    } catch (e) {
      note = errorText(e);
    }
  }
</script>

<label for={id}>ZIP code</label>
<input
  {id}
  inputmode="numeric"
  autocomplete="postal-code"
  maxlength="10"
  value={value ?? ''}
  oninput={(e) => (value = (e.target as HTMLInputElement).value)}
  onchange={lookup}
  onblur={lookup}
/>
{#if climate}<p class="small" data-testid="climate">{climateText(climate)}</p>{/if}
{#if note}<p class="small muted">{note}</p>{/if}
