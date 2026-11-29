# Housewright hosted service review (crates/server/src/hosted, deploy/hosted), main @ 2083c66

High 4 (HO-4 only if Paddle reuses customers by e-mail), Medium 3, Low 6, Info 3.

## HO-1 (High): four addresses can block every Paddle webhook; a lost subscription.created is never recovered
- crates/server/src/hosted/accounts.rs:828: s.limit("webhook", &ip.0)? runs before the signature check at :831.
- crates/server/src/limit.rs:77 "webhook" => (300.0, 300.0) per address; limit.rs:86-95 default shared bucket 600/min; limit.rs:130-135 only link and sign-in buckets skip the shared bucket.
- accounts.rs:863-898: a subscription event is matched by households.subscription or by checkouts via transaction id; anything else flagged+ignored. providers.rs:532: transaction id from data.transaction_id (Paddle includes it only on subscription.created).
Simulated: 4 attacker IPv4 at 10 junk req/s: 58 of 60 Paddle deliveries get 429. Customer billed monthly, household stays trial, read-only, deleted. No reconciliation, no alert.
Fix:
1. Check the signature first; rate-limit only failed requests in a separate per-address bucket (webhook-bad) with no shared ceiling (as link-bad).
2. Caddy: allow /v1/billing/webhook only from Paddle's published addresses (owner/go-live: document in GO-LIVE; cannot hard-code without checking the list).
3. Reconcile: for an unknown subscription with no transaction id, ask Paddle for the subscription and its transactions and match against checkouts; daily job in plans::tick for checkouts younger than 7 days whose household still has no subscription.
4. Log an ALERT whenever a webhook is refused or flagged; add to GO-LIVE monthly checks.
Test: 2400 unsigned POSTs from four forwarded addresses in one simulated minute; a correctly signed subscription.created from a fifth address returns 200 and activates the plan. A subscription.updated for a subscription whose created was lost (fake billing provider returns its transaction): household becomes active.

## HO-2 (High, likely): stalled archive downloads pin blocking threads; ~512 stop the server
archive.rs:84-93 (write_archive in spawn_blocking writing through SyncIoBridge into a 256 KiB duplex), :141-150, :335 (whole space streamed); lib.rs:570-620 (no timeout layer, no max_blocking_threads: default 512); Caddyfile no timeouts; limit.rs:80 tickets 5 per address + shared bucket.
Attack: one free trial with ~20 MB stored; ~520 tickets from ~100 /64s; open each download, never read. Every spawn_blocking then waits forever.
Fix: global limit on concurrent archive streams (e.g. 4) and one per space, 503 beyond; replace SyncIoBridge with chunks over an mpsc channel using send_timeout so a stalled client aborts the stream; Caddy timeouts write 30m idle 2m; check get_blob in handlers.rs for the same pattern.
Test: 20 raw-socket downloads that never read: the fifth gets 503, a sign-in start still answers within about a second.

## HO-3 (High): one trial household can starve every customer's reminders; no cap on e-mail/push volume
extras.rs:775-793 (send_due: one query for the whole service ordered by due time, max 500/min, sent one by one); extras.rs:627-688 (put_reminders: 400 per PUT per destination, due times up to 6 h in the past, no rate limit, allowed on trial); extras.rs:59-60 (5 destinations per device, 30 per household); extras.rs:366 (push destinations verified without code); extras.rs:400 (daily counters only for destinations with an address); :780-783 real reminders waiting >6 h are marked sent without sending.
Fix: fair scheduling per household first (ROW_NUMBER() OVER (PARTITION BY household ORDER BY due_ms) <= 5), then by due time; refuse due times more than a few minutes in the past at PUT; rate-limit PUTs per destination; daily send caps per destination and per household + service-wide e-mail/push ceiling that logs an ALERT.
Test: household A queues 5 x 400 back-dated pushes; household B queues one e-mail due now; after one tick B's reminder has been sent.

## HO-4 (High if Paddle reuses customers by e-mail; server side confirmed): Paddle customer confusion
providers.rs:661-664 (customer_id sent to Paddle only once known; verified e-mail deliberately not sent: `let _ = p.email;`); providers.rs:533 + accounts.rs:919-932 (customer = COALESCE(?3, customer): event's customer wins); accounts.rs:713-729 + providers.rs:696-710 (portal returns urls.general.overview = the customer's whole Paddle account).
Attack: attacker opens checkout from a trial, types victim's e-mail in Paddle's form, pays $5, presses Manage billing: victim's Paddle overview (invoices, name/address, card last four, cancel subscription).
Fix: at first checkout create the Paddle customer on the server with the account's verified e-mail, store it, always pass customer_id on POST /transactions; never overwrite a customer the household already has (flag a conflicting event); return subscription-scoped portal URLs (cancel, update payment method) rather than general.overview.
Test (fake provider): household B's own checkout produces an event naming household A's customer: B does not store it; B's portal call does not use it. Sandbox check before go-live.

## HO-5 (Medium): unlimited free trials fill the disk
accounts.rs:69-85 (normal_email keeps plus-tags/dots); :574-582 (one trial per account); :803-809 (account deletion removes households row; signing in again = new trial); plans.rs:97-106, config.rs:76-78 (trials 2 GB); no free-disk check anywhere. GO-LIVE suggests a 40 GB disk.
Fix: free-disk watermark refusing trial writes first, then paid, with ALERT; service-wide cap on total trial storage and daily cap on new trials; one trial per canonical mailbox (HO-6), remembered as a keyed hash across delete/re-create; consider smaller trial quota (owner decision: D-nn says 2 GB trial; do not change the number, only add the guards).
Test: fake free-space source below watermark: trial upload refused, paid accepted. a+1@x.org gets no second trial after a@x.org used one.

## HO-6 (Medium): mailbox and recipient caps count the exact address text
accounts.rs:113 (mailbox = hash(&email)), :142-147 (mail:, mailh:, maild: keys); extras.rs:402-420 (rcpt:, rcptall:). normal_email only trims+lowercases; allows +, dots, parentheses, non-ASCII.
Fix: mailbox_key for every per-mailbox counter and trial uniqueness: strip +tag from local part; remove dots for gmail.com/googlemail.com and map googlemail.com to gmail.com; IDN domains to punycode. normal_email accepts only a strict ASCII address form (no comments/quoting).
Test: 40 sign-ins for victim+N@gmail.com from different /48s in one hour: at most 10 e-mails in the outbox for that mailbox.

## HO-7 (Medium): service-wide sign-in mail ceiling can be used up by one /48; any website can make visitors start sign-ins
accounts.rs:137-173 (svc:signin_mail, daily_signin_mail = 50,000); limit.rs:71 (per-address sign-in limit, no shared ceiling, IPv6 per /64); lib.rs:462-468 (CORS any origin); accounts.rs:57-59 (body parsed as JSON whatever its content type: no preflight).
Fix: daily share of sign-in mail per /48 and /24 (e.g. 200); require content-type: application/json and restrict CORS on sign-in routes to the app's own origins [check which origins the app uses: tauri://localhost, http://tauri.localhost, https://tauri.localhost, the web app origin]; Postmark bounce handling (owner/go-live); Q-55 (owner).
Test: 2000 /64s in one /48 each start 25 sign-ins to distinct addresses; a sign-in from another network is still mailed.

## HO-8 (Low): shared archive/destination/labels rate limits used up before validation
limit.rs:78-80, 86-95, 136-141; archive.rs:76 (download spends the bucket before looking at the ticket), archive.rs:51, extras.rs:323, extras.rs:710.
Fix: spend a bucket only on bad tickets (archive-bad); authenticated buckets cap per household rather than service-wide.
Test: 2000 bad-ticket requests from 20 addresses, then a valid ticket from another address returns 200.

## HO-9 (Low): deletion tick can purge a household that paid seconds earlier
plans.rs:297-300 picks, :334-343 sends warnings then deletes; plans.rs:396-416 sets state='deleted' without checking current state, leaves subscription set.
Fix: claim deletion atomically first (UPDATE .. SET state='deleting' WHERE state='read_only' AND delete_at_ms <= ?), continue only if a row changed; webhook refuses to apply to deleting; clear subscription on deletion.

## HO-10 (Low): checkout/portal/blocks/cancel/resume have no rate limit; checkouts table never pruned
accounts.rs:631-772, :670-673. Fix: per-account daily caps (10 checkouts/day, 30 portal sessions/hour); reuse an open checkout for the same household+plan under an hour old; prune old checkouts rows.

## HO-11 (Low): unlimited sign-in code guesses per mailbox; attempt counter can be raced
accounts.rs:177-182 (40-bit code), :430-469 (attempt count read/compare/increment under separate locks), :137-173 (sign-ins created even when no mail may be sent).
Fix: count wrong codes per mailbox per day (e.g. 50) and refuse past that; atomic attempt check (UPDATE .. WHERE attempts < 5).

## HO-12 (Low): privacy promises not kept
docs/legal/privacy-policy.md:49 + SECURITY.md say IP addresses are not stored; accounts.rs:112, 191-203 signins.source (SHA-256 of IPv4 / IPv6 /64) stored next to plaintext e-mail; accounts.rs:140-146 counters keyed by hashed mailbox and hashed network; copied into backups (~13 months). privacy-policy.md:69-71 "one-way hash" is plain SHA-256 (mod.rs:180-182).
Fix: HMAC with a server key not in the backups; leave signins and counters out of snapshots (or blank them); expire limiter keys after an hour; reword the policy.

## HO-13 (Low): top-ups survive refunds/chargebacks; mixed top-up purchase credited to one kind
providers.rs:539-558, accounts.rs:952-981. Fix: handle adjustment.* events (subtract and flag); refuse transactions with more than one item.

## HO-14 (Info): a known subscription whose items changed ignores every later status incl. cancellation (accounts.rs:886-898). Fix: for a known subscription always apply status changes; flag only the period/blocks parts.

## HO-15 (Info): test mode allowed in production
config.rs:369-379, main.rs:172-185, providers.rs:189-229 (fake outbox unbounded, holds sign-in tokens), providers.rs:615-618 (any env value other than exactly "live" means sandbox). Fix: refuse fake providers unless public_url is local or explicit test_mode = true; cap the fake outbox; accept only "sandbox" or "live".

## HO-16 (Info): deployment hardening
cloud-init.yaml:40 enables nftables before the repository ruleset is copied (write /etc/nftables.conf from write_files). nftables.conf:17 `ip saddr $admin` breaks with an IPv6 admin address (add ip6 rule; nft -c -f check in GO-LIVE). Caddy timeouts + webhook allow-list. housewright-hosted.service: SystemCallFilter=@system-service, ProtectClock, ProtectHostname, ProtectKernelLogs, RestrictSUIDSGID, RestrictRealtime, ProtectProc=invisible, ProcSubset=pid, PrivateIPC, LimitNOFILE. housewright-backup.service runs as root unsandboxed; cleanup to ExecStopPost=, ProtectSystem=strict + ReadWritePaths. unattended-upgrades reboot window.

## Solid
Webhook HMAC verification, sign-in secrets/single use/no enumeration/no Host poisoning, sessions, claim binding, extras isolation, outbound HTTP (fixed hosts, push allow-list, no redirects, TLS, caps), Web Push RFC 8291/8292, AI label reading server side, archive ticket + import path checks, config secrets, Caddy XFF replacement.
