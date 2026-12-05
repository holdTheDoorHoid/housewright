# Going live with Housewright hosting

Everything for hosting is built and tested in test mode (Phase 11), with
fake providers: nothing has been bought, no account exists, no key or
secret is anywhere in the repository. This is the owner's list of what
to create, decide and provide, **in this order**. Each step says why it
comes where it does.

Placeholders in double braces (`{{SELLER_NAME}}`) appear in
`deploy/hosted/`, `docs/legal/` and the app; each step names the ones it
fills.

## 1. Decisions first (no accounts yet)

These change what the later accounts are set up with.

- [ ] Open questions Q-44 to Q-54 in `docs/DECISIONS.md`, at least:
  Q-44 (label-reading model), Q-45 (storage block price), Q-46
  (allowances and top-ups), Q-47 (refund policy), Q-48 (backup retention).
- [ ] The questions the 2026-11-29 security review added, Q-62 to Q-76,
  in particular Q-62 (protect the GitHub branches and tags), Q-63 and Q-64
  (library signing), Q-65 (store signing keys), Q-66 (how Paddle matches
  customers), Q-73 (trial size) and Q-74 (bounced e-mail). Step 13b below
  has the checks they lead to.
- [ ] The trademark check (Q-01): the name goes on the business, the
  domain, the payment pages and the app stores.

## 2. The business (D-203)

Paddle, Twilio's US texting registration and the app stores all need the
legal entity, so it comes before any of them.

- [ ] Form (or choose) the business. Fills `{{SELLER_NAME}}`,
  `{{SELLER_ADDRESS}}`.
- [ ] A business bank account (for Paddle's payouts).
- [ ] An EIN (US tax id), needed by Paddle and Twilio's 10DLC brand
  registration.

## 3. The domain and mail addresses

- [ ] Register the domain. Fills `{{HOSTING_DOMAIN}}` (for example
  `sync.<domain>`), and **one** build setting for every app build:
  `HW_HOSTING_URL=https://<that address>` (the web interface also reads it
  as `VITE_HOSTING_URL`; D-220). Set it in the environment of
  `npm run wasm`, `npm run build:web` and `cargo tauri android build`. If
  both names are set they must be the same address: `crates/api/build.rs`
  and `app/vite.config.ts` stop the build otherwise (review pass 2, P4).
- [ ] Mailboxes for `{{SUPPORT_EMAIL}}` and a sending address
  `{{FROM_EMAIL}}` (for example `hello@` and `no-reply@`).

## 4. Legal review (before taking any money)

- [ ] Have a lawyer review `docs/legal/privacy-policy.md` and
  `docs/legal/terms-of-service.md` (both marked DRAFT). They are written
  to match what the code does (`docs/SECURITY.md`, "Hosting: what the
  operator sees"); keep them matching. Fills `{{EFFECTIVE_DATE}}`,
  `{{REFUND_POLICY}}`, `{{LIABILITY_CLAUSE_FOR_LEGAL_REVIEW}}`,
  `{{GOVERNING_LAW_AND_DISPUTES}}`, `{{JURISDICTION_SPECIFIC_RIGHTS}}`,
  `{{BACKUP_RETENTION_DAYS}}`, `{{ANTHROPIC_RETENTION_TERMS}}`.
- [ ] Check the trial, cancellation and renewal wording against US
  automatic-renewal laws (the app already makes cancelling one tap and
  one confirmation, D-218).
- [ ] Texting: consent wording and STOP handling for Twilio (A2P 10DLC).

## 5. Paddle (D-195)

- [ ] Create a Paddle account for the business; complete verification
  (Paddle reviews the website, terms and privacy policy: step 4 first).
- [ ] In the **sandbox** first: create the products and prices:
  monthly plan $5, yearly plan $50, storage block monthly $2 and yearly
  $20 (D-207), texts top-up $3, labels top-up $2 (one-time). Fill the six
  `{{PADDLE_PRICE_*}}` ids in `hosted.toml`.
- [ ] Set a **default payment link** (Checkout settings): the server's
  checkout addresses come from it.
- [ ] Create a webhook destination: `https://{{HOSTING_DOMAIN}}/v1/billing/webhook`,
  events `subscription.*`, `transaction.completed` and `adjustment.*` (the
  last one tells the server about refunds and chargebacks, so a refunded
  top-up gives its credit back, HO-13). Save its secret as
  `secrets/paddle-webhook-secret`.
- [ ] Create an API key (sandbox) as `secrets/paddle-api-key`.
- [ ] Turn on the customer portal (cancel, update card, invoices).
- [ ] Do **not** configure Paddle trials on the plan prices: hosting's trial
  needs no card, and the server never treats a Paddle `trialing`
  subscription as paid (D-223).
- [ ] The default payment link: if it is on the seller's own domain (not a
  `paddle.com` / `paddle.io` host), build the apps with
  `HW_OPEN_HOSTS=<that host>` so the app will open it (D-226; the app
  opens only the hosting server and Paddle's own checkout and portal
  hosts).
- [ ] Client-side Paddle.js is not used: checkouts are created by the
  server, which records each one's transaction id; subscription and top-up
  events are honoured only for those ids (D-223).
- [ ] Sandbox checks added by the security review (do them in the sandbox,
  with the real server running against it; the calls behind them were written
  from Paddle's documentation and have **never** run against Paddle):
  - Webhooks still succeed while junk is sent to the webhook address (send a
    few bad requests; Paddle's own deliveries must still return 200).
  - Turn off the `subscription.created` delivery for one test subscription:
    it must still become active when the next event arrives, and the daily
    check (once a UTC day) must find it too. The log shows an `ALERT` line for
    each recovery.
  - Open a checkout from the app: the e-mail field is the account's and cannot
    be changed to another person's. Then "Manage billing": the link must show
    only that subscription's payment-method page, not a list of everything the
    customer has. (Past invoices may not be listed there; Paddle e-mails
    receipts and support can resend them.) This answers Q-66: if Paddle shows
    anything else, stop and tell the developer.
  - Refund a top-up in the sandbox: an `adjustment` event must reach the
    server and take the units back.
  - A subscription changed to other items still stops when cancelled.
- [ ] After the full test on the sandbox (step 13): repeat in **live**
  and set `environment = "live"`.

Secrets: `paddle-api-key`, `paddle-webhook-secret`.

## 6. Postmark (e-mail, D-210)

- [ ] Account, a server for "Housewright hosting", a transactional
  message stream `outbound`.
- [ ] Verify the sending domain (DKIM, Return-Path DNS records).
- [ ] Server API token as `secrets/postmark-token`.
- [ ] Set the message stream's **content retention to the shortest
  Postmark allows**, and say in the privacy policy how long Postmark keeps
  message bodies (titles) and recipients (review L6).
- [ ] Postmark's sending limits and bounce alerts: the server caps
  confirmation e-mails service-wide (`[limits] daily_code_mail`), per
  recipient (D-224), per mailbox and, since the security review, per network
  (200 sign-in e-mails a UTC day for each IPv6 /48 or IPv4 /24,
  `signin_mail_per_network_day`). Set up Postmark's bounce and complaint
  handling too (Q-74); the server does not do it for you.

## 7. Twilio (texts, D-210)

- [ ] Account; A2P 10DLC brand (needs the EIN) and a campaign
  ("account notifications"), then a Messaging Service with a US number.
  Fills `{{TWILIO_ACCOUNT_SID}}`, `{{TWILIO_MESSAGING_SERVICE_SID}}`.
- [ ] Auth token as `secrets/twilio-auth-token`.
- [ ] **Messaging geo-permissions: United States only** (Console,
  Messaging, Settings, Geo permissions; untick everything else, including
  Canada and the Caribbean). The server already accepts only area codes of
  the 50 states and DC (D-222); this is the second lock.
- [ ] **SMS pumping protection** on (Twilio's fraud guard for artificial
  traffic) and a **monthly spending limit with an alert** at about what
  `[limits] daily_texts` allows (default 2,000 a day). The server never
  sends past its own ceilings (D-222); the provider's limit is the brake
  if anything goes wrong.

## 8. Anthropic (AI label reading, D-211)

- [ ] An Anthropic API account for the business, with a **monthly spend
  limit and an alert** (Console, Limits). The server's own ceiling is
  `[limits] daily_labels` (default 1,000 a day, D-222); set the provider
  limit at or below what that would cost.
- [ ] **Choose the model (Q-44).** It is a setting, `[claude] model` in
  `hosted.toml`; the build uses `claude-opus-5-5`. Cost per label photo
  (about 1,500 input and 300 output tokens):

  | Model | Input / output per million tokens | Per photo | 30 photos (a household's month) | 1,000 (the daily ceiling) |
  |---|---|---|---|---|
  | `claude-opus-5-5` | $4 / $20 | about $0.012 | about $0.36 | about $12 |
  | `claude-haiku-5-5` | $0.10 / $0.50 | about $0.0003 | about $0.01 | about $0.30 |

  Prices from Anthropic's published list as of 2026-11; check them again.
- [ ] Decide Q-50 (zero data retention) and ask for it if wanted.
- [ ] An API key used only by this server, as `secrets/anthropic-api-key`.
  Fills `{{ANTHROPIC_RETENTION_TERMS}}` in the privacy policy.

## 9. Hetzner and Backblaze (D-202, D-219)

- [ ] **Backups, and a copy the server can never reach** (D-230, D-232;
  review L5, pass 2 P5, pass 3 Q2, pass 4 R2 and R3). Two Backblaze
  accounts:
  - **Account 1, the working bucket** `{{B2_BUCKET}}` (US region
    `{{B2_REGION}}`), with a lifecycle rule "delete hidden versions after
    1 day" (so pruning frees space).
  - **The server's key** (`{{B2_KEY_ID}}`, `{{B2_APPLICATION_KEY}}`, in
    `/etc/housewright/backup.env`): restricted to that one bucket, with
    exactly these capabilities and no others:
    `listBuckets`, `listFiles`, `readFiles`, `writeFiles`, `deleteFiles`.
    It must **not** have `writeBuckets`, `writeBucketReplications`,
    `writeBucketRetentions`, `writeBucketEncryption`,
    `writeFileRetentions`, `writeFileLegalHolds`, `bypassGovernance` or any
    key-management right, so it cannot change or switch off replication,
    lifecycle or retention. restic needs `deleteFiles` for its lock files,
    and the server prunes this bucket itself. Someone who takes over the
    server can destroy or overwrite *this* bucket; that is expected, and
    is why account 2 exists.
  - **Account 2, the owner's copy**: a separate Backblaze account, signed
    up with a different e-mail address, its own password and two-factor
    login, which only the owner uses. One bucket `{{B2_COPY_BUCKET}}`
    with **Object Lock on, default retention 30 days (compliance)**, and a
    lifecycle rule **"delete hidden versions 270 days after they are
    hidden"** (never "delete current versions"). The owner keeps one
    account 2 key offline for restores, with `listBuckets`, `listFiles`,
    `readFiles` and `deleteFiles` (needed to unhide). **No account 2 key
    ever goes on the server.**
  - **Cross-account replication** from account 1's bucket into account 2's
    bucket, set up once in the Backblaze web console (Replication rules;
    the replication's own account 2 key stays inside Backblaze). Every file
    restic writes is copied across within minutes. Deleting a file version
    in account 1 does not delete anything in account 2. When restic prunes,
    account 1 *hides* the pack (an S3 delete); the hide is copied across, so
    account 2 then hides it too, and its lifecycle deletes it 270 days
    later. So account 2 follows the working repository, about 9 months
    behind, without anyone running anything (this is what bounds the
    privacy policy's retention, R3).
  - **Alternatives** (if replication is not available, or fails a
    rehearsal below): (a) the owner's own computer runs `restic copy` from
    account 1 into account 2 every week (`restic -r <copy repo> copy
    --from-repo <working repo>`), or (b) `rest-server --append-only` on a
    second machine the server cannot log into, as the server's only backup
    target. Record which in D-230.
  - **Rehearsals required before go-live** (none was possible during the
    build; each must pass, and the results go in D-230). Do them on a test
    repository with the real keys and buckets, after at least one month of
    daily backups (or with a repository whose oldest files are back-dated
    past 30 days). The owner's computer needs `restic` and `rclone`
    (installed from their official packages; no code of ours).
    1. **A normal backup.** `systemctl start housewright-backup`;
       `journalctl -u housewright-backup` shows the snapshot saved, the
       prune finished and no lock error. Wait until account 2 shows the same
       files (replication status in the console).
    2. **Retention on a replicated file.** In account 2's console, open a
       replicated pack under `data/`: its file info must show Object Lock
       "compliance, retain until <its upload + 30 days>". If it shows no
       retention, replication does not apply the default: stop and use an
       alternative.
    3. **A deletion attack.** With the **server's** key, permanently
       delete file versions in account 1: the repository `config`,
       everything under `keys/`, and a pack uploaded more than 30 days
       earlier (`b2 delete-file-version`, or the console signed in as that
       key). Confirm account 1's repository no longer opens. Confirm in
       account 2 nothing was removed.
    4. **An overwrite attack.** With the server's key, upload garbage new
       versions of `config`, every file in `keys/` and a few packs into
       account 1. Wait for replication. In account 2 those garbage files are
       now the *current* versions, locked for 30 days: a plain `restic -r
       s3:...{{B2_COPY_BUCKET}} snapshots` fails. Restore **from a point in
       time before the attack** instead, on the owner's computer with the
       account 2 key:
       ```sh
       rclone copy --b2-version-at "<time before the attack, e.g. 2027-01-15T00:00:00Z>" \
         b2copy:{{B2_COPY_BUCKET}} /restore-repo
       restic -r /restore-repo snapshots
       restic -r /restore-repo restore latest --target /restore
       ```
       (`b2copy:` is an rclone remote for account 2 made with `rclone
       config`; check the flag name against `rclone help backend b2` for
       the installed version.) Bring `/restore` up on a scratch server as in
       step 12. This must work.
    5. **A hide attack, then unhide.** With the server's key, hide every
       file in account 1 (an S3 `DeleteObject` without a version id, or
       `b2 hide-file`). Wait for replication: account 2 shows them hidden,
       and `restic ... snapshots` against account 2 sees an empty
       repository. Unhide in account 2 with the owner's key: delete the hide
       markers (console: "show versions", delete the hide marker; or
       `b2 delete-file-version` on each marker), or simply restore with the
       point-in-time `rclone copy` of step 4. Then `restic snapshots` and a
       restore must work.
    6. **The server key's limits.** Signed in with the server's key, try to
       edit or delete the replication rule, the lifecycle rules and the
       bucket's Object Lock settings in account 1. All must be refused.
  - **A staleness alert** (R2): the owner must hear if replication stops.
    No code and no machine of ours: in account 2's bucket settings, add an
    **Event Notification** for "object created" that sends to a webhook
    URL from a dead-man's-switch service (for example Healthchecks.io's
    free tier: one "check" with period 1 day and grace 1 day, alerting by
    e-mail). Every replicated file pings it; if nothing arrives for 2 days,
    the service e-mails the owner. Rehearse it once: pause the backup timer
    for 3 days on a test bucket and confirm the e-mail arrives. If B2 event
    notifications are not available on the account, fall back to a monthly
    calendar reminder to look at account 2's newest file date.
- [ ] A restic repository password (long, random) as
  `secrets/restic-password`, **and a copy kept offline**: without it the
  backups cannot be read.
- [ ] Hetzner Cloud: a project, an SSH key, a server (CX22 or larger,
  Debian 13, location Ashburn or Hillsboro) created with
  `deploy/hosted/cloud-init.yaml` (fill `{{OWNER_SSH_PUBLIC_KEY}}`), and a
  Hetzner volume for `/var/lib/housewright` if more than the disk is
  needed. Point the domain's A/AAAA records at it.
- [ ] Copy in: `nftables.conf` (fill `{{ADMIN_IP}}`) to
  `/etc/nftables.conf`, `Caddyfile` to `/etc/caddy/Caddyfile`,
  `housewright-hosted.service`, `housewright-backup.service` and
  `.timer` to `/etc/systemd/system/`, `hosted.example.toml` as
  `/etc/housewright/hosted.toml`, the secrets into
  `/etc/housewright/secrets/` (root, 0600).
- [ ] **Check the server files before relying on them.** None of them could be
  run while they were written (no Caddy, nftables, systemd or cloud-init on the
  build machine). On the new server: `caddy validate --config /etc/caddy/Caddyfile`;
  `nft -c -f /etc/nftables.conf` (it must print nothing); `systemd-analyze verify
  housewright-hosted.service housewright-backup.service`; then run **one real
  backup** (`systemctl start housewright-backup`, then `journalctl -u
  housewright-backup`: no error; the backup unit now has strict file
  protections, so this is the proof it can still write what it needs). After
  the first boot, `nft list ruleset` must show the Housewright rules (the
  ruleset is installed only if `nft -c` accepted it). Your admin address in
  `{{ADMIN_IP}}` may be IPv6; with none, the file uses `::1`.
- [ ] Optional: in the `Caddyfile`, fill in Paddle's published webhook
  addresses where the commented allow-list is (look them up on Paddle's site
  when you do; they are not written into the file).
- [ ] If the web app is served from its own address (not only the phone
  apps), add that address as `--app-origin` in
  `housewright-hosted.service` (a commented line shows where); otherwise
  browsers cannot start a sign-in from it (Q-76).
- [ ] **Keep an offline copy of `/var/lib/housewright/hash-key`** next to the
  restic password. The server makes it at first start (32 random bytes). It
  scrambles the internet addresses, mailboxes and phone numbers the service
  counts, and it is deliberately **not** in backups. If it is lost on a
  restore, counters reset and the memory of who has had a free trial is lost.

### Pruning backups, and how long a copy lives

The server prunes the working bucket after each backup (7 daily, 4
weekly, 3 monthly copies); account 1's lifecycle removes the hidden
versions a day later. Account 2 follows by replication and deletes what
was hidden there 270 days later. So a deleted household's ciphertext (and
an account's e-mail address in the database snapshots) is gone from the
working bucket within about 4 months, and from the owner's copy within
about 13 months, which the privacy draft states (Q-48). If rehearsal 5
shows hide markers are **not** replicated, the lifecycle never fires:
then the owner replaces account 2's bucket once a year instead (see
"Recurring tasks").

## 10. The tenant page release key (D-216, Q-51)

- [ ] On an offline machine: `housewright-server release-key --out page-release.key`.
  It prints the public key. Keep the key file offline (and a backup).
- [ ] Put the public key in `TRUSTED_RELEASE_KEYS`
  (`crates/crypto/src/page.rs`) and release the apps.
- [ ] Every change to `crates/server/page/` raises `PAGE_RELEASE` (and
  `PAGE_RELEASE_DIGEST`) in `crates/crypto/src/page.rs`; a test fails until
  it does. Release numbers only go up: apps refuse a signed release older
  than their own or than the newest they have accepted (D-216, review N5).
- [ ] For each server release: `housewright-server page-release --sign-key page-release.key --release <N> > page-release.json`,
  publish `page-release.json` beside the release (and in the repository
  under `docs/page-releases/`), copy it to `/etc/housewright/page-release.json`
  and set `page_release_file` in `hosted.toml`. The server refuses to
  start if the file is for a different page than it serves.
- Anyone can check a release: `sha256sum crates/server/page/*` gives the
  file hashes in the manifest.

Until this key exists, the app accepts only the page it was built with:
the server and the apps must then be released together whenever the
page changes.

## 11. Build and start

- [ ] `cargo build --release --locked -p housewright-server`, copy to
  `/usr/local/bin/`. The first start after an update counts each household's
  storage once (one moment on a large server).
- [ ] `systemctl enable --now housewright-hosted caddy housewright-backup.timer`
- [ ] `curl https://{{HOSTING_DOMAIN}}/v1/health` shows `"hosting"` with the
  seller's name and prices. `journalctl -u housewright-hosted` shows no
  "TEST MODE" lines.

## 11b. The public server image for self-hosters (D-315)

Independent of hosting: the first `v*` tag publishes the image.

- [ ] **Before the first tag, required:** GitHub › Settings › Environments ›
  New environment `release` › Required reviewers: yourself; Deployment
  branches and tags: **Selected**, add the tag rule `v*`. Without this,
  GitHub would create `release` unprotected on first use, and anyone who can
  push a tag could publish an image (D-302; security review of PR #33, A1).
  The workflow also refuses a tag whose commit is not on `main`.
- [ ] Recommended: Settings › Rules › Rulesets › New tag ruleset for `v*`:
  only you may create, update or delete these tags.
- [ ] Push the first tag (`git tag v1.0.0 && git push origin v1.0.0`) and
  watch the "Server image" workflow.
- [ ] GitHub › your profile › Packages › `housewright-server` › Package
  settings › Change visibility › **Public**. New packages start private, and
  nobody can pull it until this is done (once only).
- [ ] From another machine: `docker pull
  ghcr.io/holdthedoorhoid/housewright-server:1.0.0` and the `gh attestation
  verify` line in SELF-HOSTING.md both succeed.

## 12. The restore drill (before opening, then every quarter)

The drill is tested in code (`crates/sync/tests/hosted.rs`,
`a_backup_snapshot_restores_to_a_working_server`: a snapshot taken while
the server runs, plus `blobs/`, brought up on another machine, serves the
same households, accounts and files). The restic part needs the real
bucket, so do it by hand:

```sh
systemctl start housewright-backup        # one backup now
restic snapshots                          # (with backup.env loaded)
# On a scratch server:
restic restore latest --target /restore
install -d -o housewright -m 0700 /var/lib/housewright
cp /restore/var/backups/housewright/snapshot/* /var/lib/housewright/
cp -a /restore/var/lib/housewright/blobs /var/lib/housewright/
chown -R housewright: /var/lib/housewright
systemctl start housewright-hosted
curl -s localhost:8787/v1/health
```

Check that a test household syncs against the restored server, that its
account signs in, and that a photo opens. Keep `vapid-key` from the
snapshot: a new one would stop every browser's push reminders.

## 13. A full test on the Paddle sandbox

- [ ] Sign up from the web app and from Android with real addresses
  (yours), start the trial, add a device, pay with Paddle's test card,
  buy a top-up, add storage, cancel, resume, let a sandbox subscription
  lapse (set the trial to one day in a copy of the settings), download
  everything, delete the account.
- [ ] E-mail, text and push reminders arrive; contentless push shows only
  "You have something due".
- [ ] AI label reading on a few real labels.

## 13b. Security checks before opening (added 2026-11-29)

Everything here comes from the full security review
(`docs/security-reviews/2026-11-29-full-review.md`). Do it after step 13 and
before step 14. Items marked "owner" need your own account or decision; the
rest are checks.

- [ ] **GitHub protection (owner, CI-1; Q-62).** On
  `github.com/holdTheDoorHoid/housewright`, and the same on
  `housewright-library` where it says "both": a passkey or two-step login on
  your account first; a ruleset protecting `main` (needs a pull request and the
  checks `check`, `deny`, `web`, `home-assistant` and `ios` to pass; leave
  `deny-app` out until it has been green once, and never require `android`;
  do not tick "require review from Code Owners" while you are the only
  maintainer, or GitHub will lock you out); a tag ruleset for `v*` that
  restricts deletions and updates; "Require actions to be pinned to a
  full-length commit SHA" (merge the pinned workflow first); Dependabot alerts,
  security updates and version updates, secret scanning and push protection;
  "Require approval for all outside collaborators"; and tokens only
  fine-grained, one per task, one repository, with an expiry. The exact menu
  names are in `docs/security-reviews/2026-11-29-fixes/ci-supply.md` (menus
  change; look for the nearest label). On `housewright-library`, branch
  `published` must be writable only by the GitHub Actions app.
- [ ] **First CI run on the pinned workflow.** The new `deny-app` job (it
  checks the app's own 727 packages) has never run and may be red. Go through
  each finding: update the dependency, or add an entry with a reason to
  `deny.toml`. Make it a required check only after it has gone green once.
  Check that the new `npm audit` step and the Gradle wrapper check also pass.
- [ ] **Library signing key (owner, TL-1; Q-63, Q-64).** Until this is done the
  app accepts no library update at all (it keeps the library that came with
  it), so this can wait, but then "Check now" says updates are not available.
  Steps, on a computer you trust, with a USB stick: (1) from the Housewright
  folder run `cargo run -p housewright-library-sync -- keygen --out
  /media/USB/housewright-library-main.key` and again with
  `housewright-library-spare.key`; each prints a line like `"3f1c...e9",`. (2)
  Copy both files to a second USB stick kept somewhere else (a drawer at work,
  a safe). Never put them in GitHub, CI, e-mail or a cloud drive. (3) Paste the
  two printed lines into `TRUSTED_LIBRARY_KEYS` in
  `crates/crypto/src/library.rs` (main first) and ship an app release. Then,
  for each library release (every few weeks): download the artifact the
  library repository's workflow built; read what changed with
  `cargo run -p housewright-library-sync -- diff --old library --new
  ~/Downloads/release` (read the first section, domains, phone numbers and
  brands, carefully; the second should say "(no changes)"); plug in the stick
  and run `... sign --key /media/USB/housewright-library-main.key --dir
  ~/Downloads/release`; unplug it; run `... verify --dir ~/Downloads/release`;
  upload both files to the `published` branch. A signed release stays valid 90
  days (never more than 180): to keep one current, sign the same folder again
  and upload `latest.json`. If a key is lost, sign with the spare and make a new
  spare in the next app release. If a key may be stolen, sign the next release
  with the spare and ship an app release that removes the stolen key's line.
  This needs the library repository's publishing job changed first (owner's
  go-ahead: Q-64): it must build the files and keep them as a download, and
  must hold no signing key.
- [ ] **Store signing keys (owner, CI-5, SH-11; Q-65).** Before the first store
  release, in GitHub: "Settings", "Environments", "New environment", name it
  `release`; tick "Required reviewers" and add yourself; under "Deployment
  branches and tags" choose "Selected branches and tags" and add `v*`. Put the
  store signing and store API keys in that environment only, not in repository
  secrets. Android: use Play App Signing (Google keeps the real key; CI holds
  only an upload key). iOS: see `docs/IOS-RELEASE.md`. Releases are made only
  from protected `v*` tags.
- [ ] **Release builds (SH-11, SH-12).** Android: a release `signingConfig` in
  `gen/android/app/build.gradle.kts` reading a keystore kept outside the
  repository. (Done for the preview, D-366: it reads `HW_ANDROID_KEYSTORE`,
  `HW_ANDROID_KEYSTORE_PASSWORD` and `HW_ANDROID_KEY_ALIAS`, and builds
  unsigned without them. For the store build use the Play upload key, not
  the preview key.) On the finished release package, `apkanalyzer manifest print`
  must show no `android:debuggable`, `allowBackup` as you decided (Q-57 and the
  Android twin of it), and `taskAffinity=""`; `chrome://inspect` must not list
  the app's WebView. iOS: see `docs/IOS-RELEASE.md`. On both, a smoke test:
  open a binder PDF, share a backup, open a contractor's website, and take a
  screenshot on the recovery-key screen (on Android it must be refused). Also
  check, on a real phone, the lock-screen setting (Settings, "Hide reminder
  details on the lock screen"): on Android with it on, a reminder must show
  nothing on a locked phone (Q-68).
- [ ] **Device keys on real phones (SH-1; D-304 to D-309; Q-57, Q-77).** None
  of this has run on a phone. On a real Android phone and a real iPhone with
  sync on: restore from a backup, and transfer to a new phone. The new phone
  must show all records, have sync off, say once that the copy came from a
  backup, and be able to join again after Housewright is removed and installed
  again. Launch before the first unlock after a restart (a reminder's Done):
  nothing may be lost or reset, and sync must resume after unlock. On Android,
  check with `adb shell run-as` or a rooted test phone that `no_backup/` holds
  only the wrapped key, and that a backup made with `bmgr` or `adb backup`
  lacks it. The Gradle build must accept the two backup rule files.
- [ ] **Web app headers (WE-3).** If you host the web app, its host must send,
  on every response: `Content-Security-Policy: frame-ancestors 'none'`,
  `X-Frame-Options: DENY`, `Cross-Origin-Opener-Policy: same-origin`,
  `X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer`. Serve it
  on its own address, never the sync server's. Then open the web app in a
  browser with the developer console open and look for content-policy
  complaints (the policy was tightened by reading the code, not by a browser
  run).
  *Preview exception (D-366, Owner, 2026-12-04):* the public preview is on
  GitHub Pages (`https://holdthedoorhoid.github.io/housewright/`), which
  cannot send these headers. The app's own frame guard stands in for
  `frame-ancestors`/`X-Frame-Options`; the other three are simply missing,
  and the origin is shared with the account's other Pages sites. Accepted
  for the preview only: before the full launch, move the web app to its own
  address with these headers (Q-76) and take the preview down or redirect it.
- [ ] **Sync server flags.** For a self-hosted server and for hosting: check
  `LimitNOFILE=65536` is in the service file; if a proxy is on another machine
  or container, `--trusted-proxy` names it (otherwise every limit sees only
  the proxy); `--max-bodies` and `--max-uploads` are left at 64 and 8 unless you
  have a reason. Test that `https://{{HOSTING_DOMAIN}}/v1/health` still answers
  while a large upload is running.
- [ ] **Monthly (add to Recurring tasks):** `journalctl -u housewright-hosted |
  grep ALERT`. The alerts are: a webhook refused, billing needing a look, a
  payment recovered from Paddle, a reminder ceiling reached, a round of
  reminders over 500, trials paused, a nearly full disk.
- [ ] **Home Assistant add-on (BR-1; Q-67).** When it is built: confirm in a
  real Home Assistant that the add-on starts, that `housewright/bridge-token`
  and `housewright/registration-token` appear in Home Assistant's configuration
  folder, that the log shows neither token, and that adding the integration
  with an empty token box works.

## 14. Open the doors

- [ ] Switch Paddle to live (step 5), restart.
- [ ] App store listings name the business as publisher (D-203).
- [ ] Monitoring: an uptime check on `/v1/health`, and an e-mail alert
  if `housewright-backup.service` fails (`OnFailure=` to a mail unit, or
  the Hetzner console), and the account 2 staleness alert from step 9.

### Recurring tasks (put them in a calendar)

- **Monthly:** glance at account 2's newest file date and the
  Healthchecks.io dashboard; read the server's `ALERT` log lines
  (`journalctl -u housewright-hosted | grep ALERT`) and the
  `billing_flags` table.
- **Every three months:** the restore drill of step 12, from account 2
  (rehearsal 4's point-in-time method).
- **Yearly, only if hide markers are not replicated (step 9, rehearsal
  5):** make a fresh account 2 bucket with the same settings, point
  replication at it, and delete the old bucket once the new one has a
  month of history and has passed a restore. Otherwise nothing yearly is
  needed: the lifecycle rule bounds what account 2 keeps.

## Every secret, in one list

| Secret | Where it lives | Made in step |
|---|---|---|
| Paddle API key | `/etc/housewright/secrets/paddle-api-key` | 5 |
| Paddle webhook secret | `/etc/housewright/secrets/paddle-webhook-secret` | 5 |
| Postmark server token | `/etc/housewright/secrets/postmark-token` | 6 |
| Twilio auth token | `/etc/housewright/secrets/twilio-auth-token` | 7 |
| Anthropic API key | `/etc/housewright/secrets/anthropic-api-key` | 8 |
| B2 application key | `/etc/housewright/backup.env` | 9 |
| restic repository password | `/etc/housewright/secrets/restic-password`, **and offline** (needed to restore and to prune) | 9 |
| Backblaze account 2 login (with two-factor) and its restore key | the owner only, never the server | 9 |
| Healthchecks.io (or similar) login for the staleness alert | the owner | 9 |
| Tenant page release key | offline only | 10 |
| VAPID key | made by the server in `/var/lib/housewright/vapid-key`; in backups | 11 |
| Hash key (scrambles addresses and mailboxes) | made by the server in `/var/lib/housewright/hash-key`; **not** in backups; keep an offline copy | 9 |
| Library signing keys (main and spare) | two USB sticks, offline; the public lines go in `crates/crypto/src/library.rs` | 13b |
| Store signing and API keys | the `release` environment on GitHub only | 13b |
| SSH key | the owner's machine | 9 |
