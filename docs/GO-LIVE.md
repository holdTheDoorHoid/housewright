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
  events `subscription.*` and `transaction.completed`. Save its secret
  as `secrets/paddle-webhook-secret`.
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
  confirmation e-mails service-wide (`[limits] daily_code_mail`) and per
  recipient (D-224).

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
  `/usr/local/bin/`.
- [ ] `systemctl enable --now housewright-hosted caddy housewright-backup.timer`
- [ ] `curl https://{{HOSTING_DOMAIN}}/v1/health` shows `"hosting"` with the
  seller's name and prices. `journalctl -u housewright-hosted` shows no
  "TEST MODE" lines.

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
| SSH key | the owner's machine | 9 |
