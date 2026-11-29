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
  `sync.<domain>`), and the app's build setting `VITE_HOSTING_URL`
  (D-220).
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
- [ ] After the full test on the sandbox (step 13): repeat in **live**
  and set `environment = "live"`.

Secrets: `paddle-api-key`, `paddle-webhook-secret`.

## 6. Postmark (e-mail, D-210)

- [ ] Account, a server for "Housewright hosting", a transactional
  message stream `outbound`.
- [ ] Verify the sending domain (DKIM, Return-Path DNS records).
- [ ] Server API token as `secrets/postmark-token`.

## 7. Twilio (texts, D-210)

- [ ] Account; A2P 10DLC brand (needs the EIN) and a campaign
  ("account notifications"), then a Messaging Service with a US number.
  Fills `{{TWILIO_ACCOUNT_SID}}`, `{{TWILIO_MESSAGING_SERVICE_SID}}`.
- [ ] Auth token as `secrets/twilio-auth-token`.
- [ ] Set a monthly spending limit in Twilio as a second guard (the
  server already caps texts per household, D-208).

## 8. Anthropic (AI label reading, D-211)

- [ ] An Anthropic API account for the business, with a spending limit.
- [ ] Decide Q-50 (zero data retention) and ask for it if wanted.
- [ ] An API key used only by this server, as `secrets/anthropic-api-key`.
  Fills `{{ANTHROPIC_RETENTION_TERMS}}` in the privacy policy.

## 9. Hetzner and Backblaze (D-202, D-219)

- [ ] Backblaze B2: a private bucket `{{B2_BUCKET}}` in a US region
  (`{{B2_REGION}}`), and an application key limited to that bucket
  (`{{B2_KEY_ID}}`, `{{B2_APPLICATION_KEY}}`) in `/etc/housewright/backup.env`.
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

## 10. The tenant page release key (D-216, Q-51)

- [ ] On an offline machine: `housewright-server release-key --out page-release.key`.
  It prints the public key. Keep the key file offline (and a backup).
- [ ] Put the public key in `TRUSTED_RELEASE_KEYS`
  (`crates/crypto/src/page.rs`) and release the apps.
- [ ] For each server release: `housewright-server page-release --sign-key page-release.key > page-release.json`,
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
  the Hetzner console).

## Every secret, in one list

| Secret | Where it lives | Made in step |
|---|---|---|
| Paddle API key | `/etc/housewright/secrets/paddle-api-key` | 5 |
| Paddle webhook secret | `/etc/housewright/secrets/paddle-webhook-secret` | 5 |
| Postmark server token | `/etc/housewright/secrets/postmark-token` | 6 |
| Twilio auth token | `/etc/housewright/secrets/twilio-auth-token` | 7 |
| Anthropic API key | `/etc/housewright/secrets/anthropic-api-key` | 8 |
| B2 application key | `/etc/housewright/backup.env` | 9 |
| restic repository password | `/etc/housewright/secrets/restic-password`, and offline | 9 |
| Tenant page release key | offline only | 10 |
| VAPID key | made by the server in `/var/lib/housewright/vapid-key`; in backups | 11 |
| SSH key | the owner's machine | 9 |
