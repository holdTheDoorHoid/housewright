<script lang="ts">
  import { iconMarkup } from '../lib/icons';

  // One of the binder's icons (D-371). Always decorative: it sits beside a
  // word that says the same thing, so screen readers skip it. It takes the
  // colour of the text around it (currentColor) and its size from `size`
  // in em, so it grows with the text size setting (D-324).
  let { name, size = 1.25 }: { name: string; size?: number } = $props();
</script>

<span class="icon" aria-hidden="true" data-icon={name} style:--icon-size={`${size}em`}>{@html iconMarkup(name)}</span>

<style>
  .icon {
    display: inline-block;
    flex: none;
    width: var(--icon-size);
    height: var(--icon-size);
    line-height: 0;
    color: inherit;
  }
  .icon :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
    stroke: currentColor;
  }
</style>
