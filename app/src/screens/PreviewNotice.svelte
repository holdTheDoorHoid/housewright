<script lang="ts">
  // The preview notice (D-366, Owner): small, calm and on every screen of a
  // preview build. Plain words (P9: a warning comes with something to do):
  // keep a backup file, don't lean on it alone for safety checks, and where
  // to report a problem.
  import { currentBackend } from '../lib/api';
  import { openExternal } from '../lib/links';
  import { REPORT_PROBLEM_URL } from '../lib/preview';

  // Two things only the web version has (review of PR #54).
  const web = currentBackend()?.kind === 'wasm';

  function report(e: MouseEvent) {
    // Inside the Android app the WebView does not open links itself.
    if (currentBackend()?.kind !== 'tauri') return;
    e.preventDefault();
    void openExternal(REPORT_PROBLEM_URL).catch(() => {});
  }
</script>

<aside class="preview small" aria-label="Preview version" data-testid="preview-notice">
  <p>
    <strong>Preview:</strong> an early test version, and it may change. Keep a backup file (Settings, “Make a full
    backup”). Don’t rely on it alone for safety checks such as smoke alarms: the suggested intervals are not yet
    reviewed.
    {#if web}In this web version, reminders arrive only while the page is open, and Safari may delete its data after
      7 days without a visit.{/if}
    <a href={REPORT_PROBLEM_URL} target="_blank" rel="noopener noreferrer" onclick={report}>Report a problem</a>
  </p>
</aside>

<style>
  .preview {
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 0.4rem 0.7rem;
    margin: 0 0 1rem;
    line-height: 1.4;
  }
  .preview p {
    margin: 0;
  }
</style>
