# Housewright core and local data handling review (crates/core, api, binder, media, plan), main @ 2083c66

0 Critical, 0 High, 3 Medium, 7 Low, 2 Info. Release builds have overflow checks off (wraps); debug panics.

## CO-1 (Medium): one synced op from any member can stop the app starting on every device, or stop new devices joining; no command can repair it
Where:
- model.rs:258-268: household, member and property records can all be deleted.
- store.rs:1035-1044 and :803-808: reading a record gives nothing if deleted or no longer decodes.
- repo.rs:79-84 and api/lib.rs:706-719: status(), the app's first call, needs the household record.
- api/lib.rs:534 (me()) and repo.rs:206-213 need this device's own member record.
- repo.rs:131-133 and :185-190: any task's status needs its property and a valid time zone; the Today list stops at the first error.
- repo.rs:61-72: joining a device needs exactly one household record.
- store.rs:441-446: saving refuses a deleted record, so no command can repair one.
Attacks: (1) delete the household record; (2) set household name to a number (no longer decodes); (3) delete the owner's member record; (4) set a property's time_zone to nonsense or point a task at a nonexistent property (Today fails for everyone); (5) create a second household record (no new device can ever join). Version skew can trigger it by accident.
Fix:
- Make the household (and members) impossible to delete in apply_op (deterministic, so devices converge).
- Decode these single records leniently (defaults for unknown/wrong-typed fields).
- Skip and count tasks whose status cannot be computed instead of failing the whole list; fall back to UTC for a bad time zone.
- When joining, pick the household named by the roster / the oldest instead of requiring exactly one.
- Add a "repair" command.
Test: apply each of the five ops through apply_synced_ops; status, Today, item screens and joining still work.

## CO-2 (Medium): a member can make every later backup/export silently fail to restore
sync/client.rs:1335 batches parsed with serde_json nesting limit 128 (each value 3 levels deep); export.rs:80 export written with no depth limit (value 5 levels deep); export.rs:86, backup.rs:83, records.rs:1106 import parses with the 128 limit. A value nested 123-124 deep syncs and stores fine but every later export/backup fails to restore ("recursion limit exceeded"); can be hidden on a deleted throwaway record (deleted records are still exported). Confirmed with serde_json 1.0.154.
Fix: refuse values nested deeper than ~32 in apply_op and write_raw; "Make a full backup" re-parses its own output and says so loudly if that fails.
Test: sync a 124-deep value, write a backup, restore into a fresh store: restore succeeds or the op was refused.

## CO-3 (Medium/Low; same as TL-3): exponential backtracking in the model matcher
appliances/matching.rs:104-126 (fit tries every split per `*`, no memo); appliances/mod.rs:58-73 (pattern_problem limits neither `*` count nor length). Runs on item detail (library.rs:776-784), label reading (records.rs:1086), library_match. ~10x per star for a 40-char model.
Fix: collapse repeated `*`, memoise fit on (pattern pos, model pos, budget); pattern_problem rejects more than 3 `*` or more than 40 chars.
Test: 20 stars + X against a 40-char model finishes < 10 ms; strict library load refuses such a bundle.

## CO-4 (Low): CSV injection through the household currency
binder/src/insurance.rs:503-514 writes inv.currency into the Total line without cell(). Currency only validated by set_currency command (records.rs:166-178); a synced op skips that.
Fix: escape with cell(); Household::currency() returns USD unless the value is three uppercase letters.

## CO-5 (Low): zip bomb on restore
backup.rs:83-91 reads housewright-export.json without limit; backup.rs:95-116 fully inflates every blobs/* entry and holds all in memory before checking hashes.
Fix: read each entry through .take(limit) (export JSON ~512 MB, each blob 25 MB as records.rs:18); refuse entries whose declared size is too large; cap the total; store blobs one at a time.
Test: a 1 MB zip inflating to 1 GB is refused with low peak memory.

## CO-6 (Low): a failed import is not rolled back; imports skip the clock guard
export.rs:131-152 (household id and author saved first, ops applied, only then compared; mismatch errors after ops are in); no-history path :155-160 saves record by record. Every later import then says "import needs an empty database"; no erase command. Imports use apply_remote_ops (no clock guard): a crafted clock ffffffffffffffff.ffffffff pushes the device clock to max; next edit hits hlc.rs wall_ms + 1 (wraps to 0 in release; panics in debug). A merely future clock (year 2100) means sync can never be set up from that restore.
Fix: whole import in one transaction; refuse ops dated more than 5 minutes after the file's exported_at; clock bump saturates instead of wrapping.

## CO-7 (Low; with SY-3): attachment hashes from sync never validated
Attachment::validate runs only on local add (records.rs:106). Binder builds img/{sha256}.jpg (build.rs:55-61); api/binder.rs:528 self.blobs.get(sha)?; api/landlord.rs:1403 same for job links. A synced attachment with sha256 "x" and an image media type makes every binder, insurance PDF and "Extend link" fail for everyone.
Fix: skip bad or missing blobs instead of failing; refuse non-hash attachment records in apply_op.

## CO-8 (Low): other members' photos decoded with the household's own 512 MB budget
api/binder.rs:531 and api/landlord.rs:1406 call photo::decode (512 MB, 16384 px, 50 MP; media/photo.rs:57-121). A synced blob can be any bytes.
Fix: use the link budget (64 MB, 4096 px) for printing and link re-encoding, or fall back to the stored thumbnail.

## CO-9 (Low): super-linear algorithms on attacker-sized synced data
Room detection plan/faces.rs:25-70 (called from core/plan.rs:70) is walls x endpoints (10,000 synced walls = 200M cross products): cap walls considered or grid index. schedule.rs:964-971: a completion dated year 9999 on a daily fixed-interval task walks the full 200,000-step bound per evaluation: ignore completions dated after now + 1 day.

## CO-10 (Low): job-link photo and place checks block known cases instead of allowing known-safe ones
api/landlord.rs:1382-1399 shareable_photo checks the photo's own flag and its parent only when that is an item or fact; command accepts any attachment id (completion photos of a sensitive thing's task, inspection photos, floor-plan background, contractor attachments pass). place (:1222-1241) names the thing and room even when its location_note is sensitive (binder treats as private: redact.rs:131-162).
Fix: allow only photos of the task's own non-sensitive thing; treat a sensitive location_note like a sensitive thing.

## CO-11 (Info): sensitive values enforced unevenly at the command layer (attachment_file serves sensitive files to any role, records.rs:243-259; full_backup/export lib.rs:458-467 any role). D-98 accepts.

## CO-12 (Info): plan coordinates bounded when written (api/plan.rs:852, :899) but not when read (binder/plans.rs:76-169, plan/geom.rs). Fix: drop out-of-range points in Store::floor_plan; clamp opening offsets and widths.

## Solid
Typst escaping (typeset::lit complete; world refuses every file except main source and handed-in images), SQL, file paths (no zip slip), library bundle limits, domain allow-list, manual download redirects, link submission checks, QR, costs CSV, binder privacy (D-41), no release-build panics found, no regex.

## Not reviewed (coverage gap)
core: audit.rs, alerts.rs, profile.rs, supplies.rs, inventory.rs, onboard.rs, suggest.rs, priority.rs, reminders.rs, warranty.rs, facts.rs, contractors.rs, appliances/model.rs. binder: text.rs, doc.rs, bundle.rs, track.rs, inspection.rs. api: recalls.rs, supplies.rs, inventory.rs, alerts.rs, most of plan.rs, dto.rs. media: sheet.rs, ocr.rs. plan: units.rs, snap.rs, shapes.rs.
