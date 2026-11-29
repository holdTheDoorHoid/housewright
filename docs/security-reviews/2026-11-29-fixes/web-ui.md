# Web UI security fixes (branch `sec/web-ui`, from main 2083c66)

Findings WE-1 (TypeScript side only), WE-2 to WE-7. Nothing here was run in a
browser. Unit tests and the type check were run; Playwright specs are written
but not run.

## WE-1 attachment types are not trusted (TypeScript side)

Changed (`app/src/lib/files.ts`, `Attachments.svelte`, `JobLink.svelte`):
- One allow-list: `image/jpeg`, `image/png`, `image/webp`, `application/pdf`,
  exactly as given. Anything else, including a type with extra parameters or
  different case, becomes `application/octet-stream`.
- `openFile` only opens an allow-listed type. Everything else is downloaded
  with a cleaned file name (no slashes, control characters or markup).
- `attachmentUrl` refuses to make an image source from anything but jpeg, png
  or webp (thumbnails are always jpeg). The full-size viewer and the Job link
  photo grid use the same test (`isShowableImage`), so an SVG attachment is no
  longer shown as an image; it is downloaded instead.
- The new tab is opened first, while the tap still counts, and its `opener` is
  set to null before it goes anywhere. A blocked tab still returns `null`, so
  the download fallback still works. (A plain `noopener` open would hide that.)
- Android/iOS: only an allow-listed type goes to `view_file`; anything else
  goes to `share_file` with `application/octet-stream`.

People will notice: a synced file with an unusual type now downloads instead of
opening. Ordinary photos and PDFs behave as before.

Left undone (not mine): Rust fixes 1 and 2 (validate/sniff the type at
`Attachment::validate` and `attachment_file`), and the Kotlin
`RemindersPlugin` side. `saveFile` still passes the caller's own constant types
(csv, zip), which are only ever downloaded. Playwright for this finding needs a
synced record with an HTML type, which the Rust side must seed; the unit tests
in `app/src/lib/files.test.ts` cover it.

## WE-2 sync server on the app's own origin

`app/src/lib/origin.ts`: `isSameOrigin` compares `new URL(...).origin` (default
ports, trailing slash, path, case, spaces). On the web build only, Sync setup,
Move server, Join, Restore and the Hosting sign-in refuse with: "That address is
this app's own website. Use a different address for the sync server, so the two
stay apart." Not done: stopping a sync that was already set up on the own
origin (the refusal covers new setups and moves). Name the web app's domain in
GO-LIVE (shared doc, not edited here).

## WE-3 framing

`main.ts`: if `window.top !== window.self` (or top is unreadable) the page shows
"Open Housewright in its own tab" with a link, and the app, worker and database
are never started. A meta CSP cannot forbid framing, so the host must send the
headers below.

## WE-4 WebAssembly trap

`app/src/lib/api/worker-guard.ts`: every worker call runs inside try/catch. A
failure answers that call with an error. A WebAssembly `RuntimeError` also
posts one `{type:'stopped'}`; from then on every call is answered "stopped"
without touching the (possibly half-borrowed) core. `wasm.ts` rejects all
waiting calls and `App.svelte` shows "Housewright stopped" with a Reload
button: "Housewright stopped. Reload this page to carry on. Anything already
saved is kept." Also fixed: a throw inside the label-reading success handler
used to escape as an unhandled rejection and hang.

## WE-5 size caps

`app/src/lib/limited.ts`: `Content-Length` check, then a reader that stops at
the limit. Caps match the core: recall page 2 MiB (`feed.rs MAX_PAGE_BYTES`),
library file 2 MiB (`bundle.rs MAX_COMPRESSED`), library manifest 4096 bytes
(`MAX_MANIFEST`). Sync answers: 64 MiB (`native.rs`). Partly: the worker's
synchronous XHR cannot be read in pieces or aborted, so the 64 MiB limit is
checked as soon as the answer arrives (before it is copied or given to the
core), not while it downloads.

## WE-6 CSP (`app/vite.config.ts`)

- `worker-src 'self'`: the worker is `new Worker(new URL('./worker.ts',
  import.meta.url))`, a file of this origin, so `blob:` is not needed.
- `frame-src 'none'` added.
- The one inline style (`Questions.svelte` progress bar) now uses `style:width`.
  `'unsafe-inline'` is dropped from `style-src`. Basis, from reading the code
  and Svelte's source, not from a browser: no other `style=` attribute, no
  `<style>` in `index.html`, no Svelte transitions or animations, no
  `css: 'injected'`, the QR SVGs carry no style, Svelte sets styles through the
  style object (allowed). If a browser run shows a violation, the revert is the
  single `style-src` line. A Playwright check for violations is in
  `app/tests/web-security.spec.ts` (not run). A unit test fails if a screen
  gains a `style=` attribute.
- Trusted Types: not attempted. A policy for the five `{@html}` QR SVGs would
  be the only change needed.

## WE-7

`webHref` returns the link only if `safeHref` accepts it. A contractor website
typed as plain `http://` (not this computer) no longer shows a Website button;
opening it was already refused, so this removes a button that did nothing.

## Hosting headers for the web build (set at the host, for every response)

```
Content-Security-Policy: frame-ancestors 'none'
X-Frame-Options: DENY
Cross-Origin-Opener-Policy: same-origin
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
```
The meta CSP in the page already carries the rest of the policy; `frame-ancestors`
only works as a header. Serve the web app on its own origin, never the same one
as a sync server or link page (WE-2).
