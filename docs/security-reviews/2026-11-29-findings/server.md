# Housewright sync server core review (crates/server/src except hosted/, crates/server/page, crates/recalls), main @ 2083c66

3 High, 1 Medium, 3 Low, 2 Info.

## SV-1 (High): a full scan per batch under the global lock
Where:
- handlers.rs:646 calls usage(&tx, space) inside the per-batch loop, in the transaction, holding the global Mutex<Connection> taken at handlers.rs:548.
- handlers.rs:865-879: usage_of runs SUM(length(data)) over batches. data is TEXT (lib.rs:192); for TEXT SQLite length() counts characters, loading every row's content.
- handlers.rs:981 and 995: put_blob runs the same scan, then writes the 26 MB file, still under the lock.
- lib.rs:364-378: authenticate hashes the whole body (up to 26 MB) while holding the lock.
Amplifiers: handlers that call s.db() directly on tokio worker threads (park the runtime while the lock is held): get_roster (312), get_keys (507), list_devices (1099), get_blob (1033), every invitation handler, recovery (1399), recall_feed via authenticate; the minute timer's purge_nonces and links::purge (lib.rs:577-578).
Measured: SUM(length(data)) on 210 MB TEXT rows = 141 ms vs 0.1 ms with octet_length (about 0.7 s/GB).
Attack: Eve (trial account on hosting, or any member device self-hosted) fills her household to ~1.9 GB, then sends one POST /v1/s/{space}/ops with ~5000 minimal valid chained batches (fits 4 MB): 5000 scans of 1.9 GB = ~1.8 h with the lock held; every household's server frozen, incl. /v1/health and /l/.
Fix:
1. Keep a running bytes_used counter per space updated in the same transaction as every insert/replace/purge (or a size column, or octet_length; bundled SQLite has it).
2. Compute usage once per push, not per batch.
3. Cap batches per push (e.g. 64) [check what the client sends per push first so honest clients are not broken].
4. Move body hashing and the blob file write outside the lock: reserve quota, write the file, commit the row.
5. Move every s.db() call into spawn_blocking (or async mutex).
Test: seed 200 MB of batches; pushing 2000 tiny batches finishes in <1 s. During a 26 MB upload + a large push, /v1/health and /l/ still answer within 100 ms.

## SV-2 (High, hosted): household creation does its work before the claim check and before any rate limit
handlers.rs:187-254. Hosted mode: no limit at line 189; then JSON parse (4 MB), verify_genesis (signatures), authenticate(.., Some(&founder)) (lib.rs:335-418: lock, hash body, verify, INSERT OR IGNORE INTO nonces at lib.rs:396 = committed write); only then plans::claim. On failure spends create-bad (line 246); once create-bad is empty the request still does steps 1-3 before 429. Phase 11 M5 fix incomplete.
Attack: unauthenticated loop with a self-made key pair, a ~2 KB genesis, fresh nonce, junk claim: a few hundred req/s saturate the lock for every hosted household; nonces table grows; purge_nonces scans (no index on expires_ms).
Fix: hash the claim and look up households WHERE claim_hash=? AND space IS NULL first, before parsing further or authenticating; on a miss spend create-bad and return; once empty return 429 before doing anything. Insert nonces only after authorisation has passed. Index nonces(expires_ms).
Test: hosted test mode: 1000 creates with a wrong claim from one address: at most 5 nonce rows inserted.

## SV-3 (High): no timeouts, no connection limits, bodies buffered before authentication
- lib.rs:600-623 axum_server::bind / bind_rustls with defaults; axum-server 0.9.2 default builder sets header_read_timeout(None), first_request_timeout None. Router (lib.rs:460-547) has no TimeoutLayer / RequestBodyTimeoutLayer / concurrency limit.
- Every signed handler takes body: Bytes buffered up to 4 MB (26 MB on /v1/s/{space}/blobs/{name}, GET included) before any check; neither space nor device header needs to exist.
- deploy/hosted/Caddyfile only max_size 30MB, no servers { timeouts { read_body / read_header } }.
- housewright-hosted.service and crates/server/deploy/housewright-server.service set no LimitNOFILE (soft 1024). On EMFILE the accept loop sleeps 50 ms and retries: up but answering nobody.
Attack: ~1100 stalled PUTs (fd exhaustion) or ~80 connections each sending 26 MB then stalling (OOM on 2 GB).
Fix:
1. RequestBodyTimeoutLayer (~60 s) + handler TimeoutLayer; hyper header read timeout via http_builder().http1().header_read_timeout(Some(10s)); first_request_timeout.
2. Concurrency limit on body routes; per-address connection cap in Caddy.
3. Check signature headers before reading the body (device exists, belongs to {space}, time in window); body hash checked afterwards.
4. Caddy read_body 60s, read_header 10s. Both systemd units LimitNOFILE=65536.
Test: 200 stalled connections; a real signed request still succeeds <1 s; stalled ones closed after the timeout. A 26 MB PUT from an unknown device refused before its body is read.

## SV-4 (Medium): junk drains the server-wide pairing and recovery buckets
limit.rs:86-95 global buckets pair 300/min, recovery 100/min, create 20/h. handlers.rs:1229, 1245, 1272, 1294: limit("pair") before load_invitation. handlers.rs:1388: limit("recovery") before authenticate. handlers.rs:190: limit("create") before token check (self-hosted). limit.rs:112-118: at 10,000 keys the older half is dropped (attacker cycling >5000 /64s resets own buckets).
Attack: GET /v1/invitations/0000000000 from 10 /64s at 30/min each keeps global pair empty: every real pairing gets 429. /v1/recovery with no headers from 4 /64s blocks restores.
Fix (as D-189 did for links): look the invitation up first; unknown ids spend a separate per-address + global pair-bad bucket; existing ids spend per-invitation + per-address buckets, no global ceiling. Recovery: authenticate first, spend recovery-bad only on failure. Self-hosted create: compare the token first, spend create only on a wrong token.
Test: like junk_requests_cannot_block_link_holders: 600 junk requests from 600 /64s, then a real pairing and a real recovery from a fresh address complete.

## SV-5 (Low): client-address derivation can be spoofed
handlers.rs:37-58: headers.get("x-forwarded-for") reads only the first header line (HAProxy appends a new line: forged line wins). client_key (limit.rs:19-31) keeps non-IP strings as-is (60 KB junk header = 60 KB key, 10,000 keys per bucket). HA add-on publishes 8787/tcp and with SSL off runs --listen 0.0.0.0:8787 --behind-proxy (run.sh:15-25, config.yaml); Dockerfile same defaults.
Fix: trust XFF only from a loopback or configured proxy peer; get_all, last value of the last line, parsed as IpAddr, fall back to socket address; add-on: bind to add-on network when SSL off or drop --behind-proxy; document Cloudflare.
Test: unit tests for ClientIp (two header lines, non-IP value, non-loopback peer).

## SV-6 (Low): API/blob/error responses carry no nosniff, contrary to SECURITY.md
Only links::page (links.rs:677-699) and hosted pages set X-Content-Type-Options. Global response layer server_time (lib.rs:447-457) does not. Fix: add nosniff, X-Frame-Options: DENY, CSP default-src 'none' in server_time for every non-page response. Test: every route incl. errors and 404 carries nosniff.

## SV-7 (Low): wildcard CORS + --open-registration lets any website a LAN user visits fill a LAN server
lib.rs:462-481 allows any origin, any header, POST/PUT/DELETE. Fix: never answer preflights for /v1/spaces (or allow only a configured app origin). [The web app on another origin needs CORS for sync routes; keep those.] Test: preflight to /v1/spaces from Origin https://evil.example gets no ACAO.

## SV-8 (Info): an oversized recall (>1 MB JSON) stalls every device's recall feed
recalls.rs:406-411 breaks out of the page loop with more=true even when the page is empty (pull_ops guards with bytes > 0 at handlers.rs:731). Fix: `!recalls.is_empty() &&` in the break condition; refuse to store a recall whose JSON is over PAGE_BYTES/2.

## SV-9 (Info): request signatures not bound to the server origin (crypto/src/request.rs:37-48); practical effect nil. Optional protocol v2.

## Defence in depth noted
handlers.rs:463 `UPDATE devices SET revoked=1 WHERE id=?1` not scoped by space: add AND space=?2.
Tenant page shares origin with hosted HTML pages (/a/, /a/test-checkout, /legal/*).

## Solid
Signed requests, cross-household access checks on every route, roles, SQL (bound params), panics (mutex poisoning handled), blob paths, links gate order, tenant page JS (textContent only), recall fetcher, startup defaults, logging.
