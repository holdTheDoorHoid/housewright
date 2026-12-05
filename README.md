# Housewright

An open source home maintenance app for Android, iOS and the web.

Housewright reminds you when the furnace filter, smoke alarms, water heater and
gutters need attention. It keeps the manuals, warranties and receipts for the
things in your house in one place, and records who did what, when, at what cost,
and with which contractor. It prints a house manual you can keep in a binder, so
what you know about your home isn't lost if you move, sell, or aren't around to
explain it.

> **Status: early test version.** A preview is available to try (below); there
> is no store release yet. See the [roadmap](docs/ROADMAP.md).

## Try the preview

The preview is an **early test version**. It may change, and something may go
wrong, so:

- **Keep a backup file.** In the app: More, "Reminders, calendar and settings",
  "Make a full backup". Save it somewhere other than the phone or browser.
- **Don't rely on it alone for safety checks** such as smoke and carbon
  monoxide alarms: the suggested intervals have not been reviewed yet. Keep
  whatever you already do for those.
- **It works on one device, with no account.** Housewright hosting is not
  open yet, so the preview has no hosted sync. If you run your own sync server
  ([SELF-HOSTING.md](docs/SELF-HOSTING.md)), you can still point the preview
  at it.

### In a web browser

Open **https://housewright-preview.pages.dev** in a recent Chrome,
Edge, Firefox or Safari. Your data stays in that browser on that computer,
nowhere else, and clearing the browser's site data deletes it: keep a backup
file. In the web version, reminders arrive only while the page is open, and
Safari may delete a site's data after 7 days without a visit.

### On an Android phone

1. Open the [Releases page](https://github.com/holdTheDoorHoid/housewright/releases)
   on the phone and find the newest **Preview** (marked "Pre-release").
2. Download the `.apk` file listed there.
3. Open the downloaded file. Android asks once whether your browser may
   install apps: allow it for this install (Settings, "Install unknown
   apps"), then tap Install. You can turn the permission off again afterwards.

To check the download on a computer before installing it:

- Its **SHA-256** must match the one printed on the release page:
  `sha256sum housewright-*.apk` (Linux), `shasum -a 256 housewright-*.apk`
  (macOS) or `Get-FileHash housewright-*.apk` (Windows).
- It must be signed by the preview key, whose certificate fingerprint
  (SHA-256) is:

  ```
  84:71:44:AE:BA:2B:35:A4:4B:11:02:1D:2C:E6:5A:FF:3B:8B:12:18:E1:44:4F:69:4F:71:E8:8E:C9:0E:B3:D6
  ```

  Check it with `apksigner verify --print-certs housewright-*.apk` (from the
  Android SDK build tools).

**When the store version arrives** it is signed with a different key, so it
cannot replace the preview in place. Make a full backup first, remove the
preview, install the store version, and choose "I have a backup or export to
restore" when it starts.

### Report a problem

Every screen of the preview has a "Report a problem" link. It opens
[GitHub issues](https://github.com/holdTheDoorHoid/housewright/issues). Say
what you did, what you expected and what happened, and whether it was the web
or Android version. Never include your backup file, recovery key or codes.

## What it will do

- **Reminders that fit how houses work:** fixed dates, "90 days after last time",
  seasonal ("before first frost", by zip code), and usage-based ("after 300 hours
  of furnace runtime").
- **One tap to log a task**, from the notification or from a QR sticker on the
  appliance. Notes, photos and costs are optional.
- **An inventory** of appliances and systems, grouped by room and type, with
  manuals, warranties, custom fields and photos.
- **Templates** for common things (a washing machine) and specific models, with
  recommended maintenance plans, from an open community library.
- **A short questionnaire** that starts you on the few tasks that matter most and
  grows the plan from there.
- **Floor plans**, from simple room layouts up to measured plans.
- **Contractors**: your plumber, electrician and roofer, their job history and
  costs, licence and insurance dates.
- **A printable house binder**, with an emergency first page, a handover edition
  for buyers, and a separate sealed volume for codes and accounts.
- **Home Assistant**: tasks show up in Home Assistant, and sensors there can
  trigger tasks.
- **Several people and several houses**, with roles for household members,
  helpers, contractors and tenants.

## Your data

Housewright is **local-first**. It works on one device with no account and no
server. If you want your devices to sync, run your own server (free) or use the
hosted service (paid, planned; not in the preview). Hosted data is **end-to-end encrypted**: the
server stores only data it cannot read.

## Documents

- [Decision log](docs/DECISIONS.md): what we decided and why
- [Design principles](docs/DESIGN-PRINCIPLES.md): how we keep people using it
- [Architecture](docs/ARCHITECTURE.md)
- [Roadmap](docs/ROADMAP.md)
- [Home Assistant](integrations/home-assistant/README.md): the integration, the bridge and the add-on
- Research: [competitor survey](docs/research/competitor-survey.md),
  [human factors review](docs/research/human-factors-review.md)

## License

[AGPL-3.0](LICENSE). You may use, change and self-host Housewright freely. If you
run a modified version as a service for others, you must publish your changes.
