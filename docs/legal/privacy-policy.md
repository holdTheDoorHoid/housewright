# Housewright hosting: privacy policy

**DRAFT. NEEDS LEGAL REVIEW. NOT IN EFFECT.** Written by the project, not
by a lawyer, to be checked by one before Housewright hosting opens
(docs/GO-LIVE.md). Placeholders in double braces are filled in at go-live.

Last changed: {{EFFECTIVE_DATE}}

Housewright hosting is run by {{SELLER_NAME}} ("we"), {{SELLER_ADDRESS}}.
Contact: {{SUPPORT_EMAIL}}.

## The short version

- Your home's records (tasks, things, photos, documents, notes, costs,
  contractors, floor plans) are **end-to-end encrypted** on your devices
  before they reach our server. We store them but **cannot read them**,
  and we could not hand them to anyone in readable form, because we do not
  have the keys. Someone who broke into our server would find only
  encrypted records too; while in control of it they could tamper with
  what it sends (for example the page tenants use to report problems),
  which is why the app checks that page before making links. The details,
  including what this protects against and what it does not, are in our
  published security document.
- We know **who pays**: the e-mail address you sign in with, and the
  billing records our payment provider sends us.
- If you switch on an **extra** (e-mail, push or text reminders, or AI
  label reading), the app shows you exactly what that extra shares
  before you switch it on, and we receive only that. Switching it off
  deletes it.
- We do not sell data, show ads, or use your data to train AI.

## What we can and cannot see

### What we cannot read

Everything your household stores in Housewright. It is encrypted with
keys that exist only on your devices and on your printed recovery key.
This includes the names of tasks and things, photos, documents, notes,
addresses, codes and anything you type.

### What we can see

| What | Why | How long |
|---|---|---|
| Your sign-in e-mail address | To sign you in (by a link, no password), and to send you messages about your plan | Until you delete your account |
| Your plan: trial, paid, ended; dates; extra storage bought | To provide the service | Until you delete your account |
| Billing references from our payment provider (a customer and subscription number), never your card | To match payments to your household | Until you delete your account; the payment provider keeps its own records (below) |
| How much encrypted data your household stores, how many devices it has, and when they connect | To enforce storage limits and run the service | While the household is hosted |
| The internet address a request comes from | To limit abuse (rate limits) | Held in memory for minutes. For limits that must last a day (how many sign-in e-mails one network or address has caused), we keep a keyed hash of the address (or of its network: the first three parts of an IPv4 address, the first three groups of an IPv6 one), with a sign-in request for up to an hour and in counters for two days. The key is kept apart from the databases and the backups, so the stored hash cannot be turned back into the address by trying addresses. These records are not in backups. |
| Counts of texts sent and labels read each month | To count your included allowance | 13 months |

We cannot see which device belongs to whom, what changed, or when you
completed which task: we see only that an encrypted change arrived.

### What extras receive, only if you switch them on

| Extra | What we receive | How long |
|---|---|---|
| E-mail reminders | The address to send to; each reminder's due time; the task's title only if you choose to include it | Until it is sent (then a week), or until you switch the extra off |
| Push reminders (web browser) | Your browser's push address; each reminder's due time; the title only if you choose it ("contentless" mode sends only "You have something due") | The same |
| Text reminders (paid plans) | Your phone number; each reminder's due time; the title only if you choose it | The same |
| AI label reading (paid plans) | The one photo you choose, only when you tap "Read with AI", after the app shows it to you | Not stored by us. Sent to Anthropic (below) to read and then discarded by us. |

Switching an extra off deletes what **we** hold for it at once. The
services that deliver messages for us keep their own records of messages
they sent (the recipient and the text, which includes a task title if you
chose titles) for their own periods: Postmark about
{{POSTMARK_RETENTION_DAYS}} days (we set the shortest it offers), Twilio
about {{TWILIO_RETENTION_DAYS}} days. We also keep, for a day or two, counts
of codes sent to each address or number, and of sign-in e-mails and wrong
codes per mailbox, as a keyed hash (not the address itself). To allow one free
trial per mailbox, we keep a keyed hash of each mailbox that has had a trial,
also after the account is deleted.

## Who else processes data for us

- **{{PAYMENT_PROVIDER}} (Paddle)**, our merchant of record: it sells the
  plan to you, takes your payment and handles sales tax and VAT. It
  collects your name, e-mail, card details and address under its own
  privacy policy. We never see your card.
- **{{EMAIL_PROVIDER}} (Postmark)**: sends sign-in links, plan messages
  and e-mail reminders.
- **{{SMS_PROVIDER}} (Twilio)**: sends text reminders and confirmation
  codes, if you switch texts on.
- **Your browser's push service** (for example Google's, Mozilla's or
  Apple's): delivers push reminders, if you switch push on. A
  contentless push carries no text at all.
- **Anthropic** (the Claude API): reads a label photo you send with AI
  label reading. Under Anthropic's commercial terms, data sent through
  its API is not used to train its models. {{ANTHROPIC_RETENTION_TERMS}}
- **Hetzner Online** (servers, in the United States) and **Backblaze**
  (B2, encrypted backups of the server, in the United States).

## Backups

The server is backed up every day to Backblaze B2. Backups are encrypted
again by us, on top of the end-to-end encryption of your household's
data. Backups include our account records (e-mail addresses and plan
details). A second copy is kept in a separate account the server cannot
reach, so that a break-in cannot destroy the backups. A deleted household
and account disappear from the working backups within about 120 days, and
from that second copy within about 13 months of being deleted.

## When you stop paying

Your devices keep working and keep everything. The server keeps your
encrypted copy read-only for 60 days and sends you two e-mails, then
deletes it. You can download it at any time until then.

## Your choices and rights

- **Download everything**: in the app, Settings, Sync. The app also
  exports your records in readable form at any time.
- **Delete your account**: in the app, Settings, Sync. This deletes your
  account, your household's encrypted copy and anything shared with an
  extra, at once, and cancels your plan.
- **Ask us** what we hold about you, to correct it or delete it:
  {{SUPPORT_EMAIL}}. {{JURISDICTION_SPECIFIC_RIGHTS}}

## Children

Housewright hosting is not directed to children under 13 and we do not
knowingly collect their data.

## Changes

We will e-mail you before any change that affects what we collect.
