# Housewright web/UI security review (main @ 2083c66)

No Critical or High. 1 Medium, 3 Low, 3 Info.

## WE-1 (Medium): synced attachment MIME type is trusted; web app opens it as a same-origin blob: page

Where:
- app/src/screens/Attachments.svelte:70-76: for any type not starting with image/, calls openFile('attachment_file', {id}, a.name, a.media_type).
- app/src/lib/files.ts:47-59: new Blob([bytes], {type: mime}), then window.open(url, '_blank') with no noopener. If popup blocked, downloads under a.name.
- app/src/lib/files.ts:18-26: the full-size view also uses the stored type.
- crates/api/src/records.rs:45-58: attachment_out copies the record's media_type.
- Only the local attach command (records.rs:282-336) derives the type by sniffing bytes.
- Synced or restored records are checked only by Attachment::validate (crates/core/src/model.rs:946-957), which checks the two hashes only.
- attachment_file (records.rs:243-258) returns the blob for the hash the attacker chose.

Attack: a member device (stolen/infected phone, limited member, compromised HA bridge) writes an Attachment with media_type text/html (or image/svg+xml, text/xml, application/xhtml+xml), name "Furnace receipt.pdf", uploads an HTML blob. Victim taps the tile in the web app. A blob:https://<app-origin>/ page opens with window.opener pointing at the live app. Tested in headless Chrome: without CSP, inline script ran in the app's origin (OPFS database + keys reachable). With the exact WEB_CSP from vite.config.ts Chrome copied the CSP into the blob page and blocked script. Still possible with CSP: attacker-styled page under the app's origin (phishing; style 'unsafe-inline'), meta refresh redirect, framing the app. Firefox/Safari untested.

Variants: SVG via "Open image in new tab"; Android RemindersPlugin.kt:125-138 sends ACTION_VIEW with the attacker's MIME (application/vnd.android.package-archive -> package installer, person must still approve); iOS Quick Look, lower.

Fix:
1. Attachment::validate: allow only the types the app produces (image/jpeg, application/pdf) (check what attach really produces first).
2. attachment_file: sniff bytes, return the sniffed type.
3. files.ts: allow-list type (jpeg/png/webp/pdf as given; anything else application/octet-stream and download only, never opened).
4. Open with noopener (window.open then returns null; popup-blocked check must change).

Tests: Rust: synced op with media_type text/html refused, also via restored backup. Vitest: openFile never makes a text/*, *xml*, image/svg+xml Blob and never opens one. Playwright: seed an HTML attachment, tap, assert no same-origin text/html page opens.

## WE-2 (Low): web app and link page on the same origin is documented as dangerous but not enforced
docs/SELF-HOSTING.md:169-171 only. No code compares location.origin with the server's origin (Sync.svelte, JoinHousehold.svelte, Hosting.svelte accept any address). Fix: refuse to set up sync / stop syncing when new URL(server).origin === location.origin (web build); name the web app's own domain in GO-LIVE. Test: unit test of origin comparison (default ports, trailing slash) + Playwright refusal.

## WE-3 (Low): no anti-framing for the web app
app/vite.config.ts:41-65 uses a meta CSP (frame-ancestors ignored). No XFO/COOP; no header set documented for dist-web. Fix: document + deploy headers (CSP frame-ancestors 'none', XFO DENY, COOP same-origin, nosniff, Referrer-Policy no-referrer); in main.ts if top !== self show "open in its own tab" and do not connect(). Test: Playwright cross-origin iframe, expect no worker start.

## WE-4 (Low): a WebAssembly trap leaves the worker stuck
app/src/lib/api/worker.ts:79 and :100: call_upload and call not in a try; RuntimeError escapes onmessage, WasmBackend promise (wasm.ts:261-273) never settles. web/src/wasm.rs:21-23,102-107,135,149: thread_local RefCell API; trap during borrow_mut leaves it borrowed. Fix: try/catch every run() branch; on RuntimeError post error + {type:'failed'}; UI says "stopped, reload". Test: Vitest fake worker that throws.

## WE-5 (Info): responses buffered whole before size checks
app/src/lib/recalls.ts:31 (res.text()), library.ts:33,40, api/worker.ts:30-48 (sync XHR arraybuffer no cap). Fix: Content-Length check, capped reader, abort XHR in onprogress past a limit.

## WE-6 (Info): CSP hardening (app/vite.config.ts:41-52)
Drop blob: from worker-src; drop 'unsafe-inline' from style-src (only Questions.svelte:128 needs it; use style:width); add frame-src 'none'. Trusted Types feasible (policy for QR SVG).

## WE-7 (Info): webHref accepts http:// that safeHref refuses (app/src/lib/links.ts:27-30, Contractor.svelte:124). UX bug. Use safeHref in webHref.

## Checked and solid
All five {@html} are QR SVGs built from integers only (crates/media/src/qr.rs:38-52). safeHref correct. No innerHTML/eval/document.write. Router fragment-only. Hosting URLs checked twice; session token stays in core DB. Service worker caches nothing. npm audit 0 vulnerabilities; lockfile all registry + integrity. Tauri CSP script-src 'self'; capabilities core:default + reminders:default. WASM RNG = crypto.getRandomValues.
