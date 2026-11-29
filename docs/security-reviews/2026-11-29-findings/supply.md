# Housewright review: Home Assistant bridge, tools, CI and supply chain (main @ 2083c66)

High 2, Medium 8, Low 8, Info 2.

## PART 1: bridge + HA integration

### BR-1 Medium: bridge token and server registration token printed to the add-on log
integrations/home-assistant/addon/housewright/run.sh:38-42 (echo "  token: ${token}"), run.sh:27-30 + crates/server/src/main.rs:215 (registration token); README.md:56 tells people to read it from the log. Bridge listens 0.0.0.0:8788 on the hassio network (run.sh:43).
Fix: do not print either token. Supervisor discovery: discovery: [housewright] + hassio_api: true in config.yaml, run.sh POSTs {host, port, token} to http://supervisor/discovery, async_step_hassio in the config flow. Registration token only in /data/server/registration-token.
Test: test_files.py asserts run.sh never echoes a token; config-flow test for discovery.

### BR-2 Medium: unbounded, permanent writes that sync to every phone
services.py:41-52 (add_meter_reading never sets throttle; report_event accepts any string); crates/bridge/src/lib.rs:579-590 (throttle only if caller asks), :634-647 (each new event name creates a Meter; dedupe per meter), :754-808 (200 devices per call, unlimited calls).
Fix (in the bridge): floor on readings regardless of throttle (e.g. 1 per 5 min and 100/day per meter); cap meters per item (16); refuse event names no task on the item or its template follows; daily import budget and global hourly write budget persisted in store meta, with a status warning when one trips.
Test: 1000 readings in a loop store at most the budget; 100 distinct event names create at most the cap.

### BR-3 Low: sensitive thing's existence and id leak through device matching
crates/bridge/src/lib.rs:717-726: existing() searches v.items incl. sensitive; used by match_devices (:743 returns existing_item id) and import_devices (:770-775 "already recorded"). Fix: existing() considers only sensitivity == Normal. Test in crates/bridge/tests/api.rs.

### BR-4 Low: token and folder permissions
main.rs:147-149 (stored_token before Bridge::open: folder created with umask), http.rs:55 (create_dir_all no mode), http.rs:65-70 (token written with umask then chmod, error ignored), main.rs:77, main.rs:39 (--token visible in ps), http.rs:57-61 (existing token file mode unchecked).
Fix: DirBuilder mode 0700; OpenOptions create_new mode 0600; warn on group/world-readable existing token; warn on --token.

### BR-5 Low (same as SV-5): XFF trusted while the port is published directly
addon run.sh:22-26 (plain HTTP always adds --behind-proxy), config.yaml:20-21 (publishes 8787), crates/server/deploy/Dockerfile (HW_BEHIND_PROXY=true with 0.0.0.0), handlers.rs:43-50.
Fix: behind_proxy an add-on option default off, or --trusted-proxy <CIDR>.

### BR-6 Low: completions can be back-dated without limit
crates/bridge/src/lib.rs:493-498 refuses only future times; :1016-1025 parse_at is dead code. Fix: refuse `at` older than 7 days (or remove `at` from CompleteIn; the Python client never sends it). Test: at 30 days back answers 400.

### BR-7 Info: axum::serve without connection cap/header timeout (main.rs:173); panicking handler's message in 500 body (http.rs:111); diagnostics do not redact status.warnings or sync.last_error (diagnostics.py:42).

## PART 2: CLI, library tools, update channel

### TL-1 High: library updates are unsigned (Q-24)
crates/core/src/appliances/bundle.rs:129-205 (SHA-256 and size come from the same place as the bundle); crates/api/src/library.rs:463-520; library repo .github/workflows/publish.yml.
A well-formed malicious bundle can: (1) redirect links and "Save the official manual" downloads to the attacker's host (brand domains come from the bundle, check.rs:178-196; allow-list built from them, library.rs:931-937, :1032-1040): attacker PDF stored as attachment and E2E-synced to every household device; (2) replace support phone numbers (Maker.svelte:149-150); (3) rewrite safety guidance (task overrides steps/why/intervals, model.rs:258-260) copied into household data, persists after reset; (4) freeze updates (TL-2); (5) hang the matcher (TL-3). Cannot: run code, read household data.
Signing design:
- Separate Ed25519 library key (never the tenant-page key). Compile in TRUSTED_LIBRARY_KEYS with two entries (primary + offline backup).
- Sign transcript("housewright/v1/library-release", u32be(library_format), version, commit, published, bundle, sha256, u64be(size), not_after). Add sig and key fields to latest.json, verify_strict, as in page.rs.
- App: verify the manifest before downloading the bundle; refuse unsigned/unknown-key; refuse past not_after; refuse a version dated more than 7 days after the device clock; existing SHA-256+size check then binds the bundle.
- Release: CI builds unsigned latest.json + bundle as an artifact; owner reviews `library-sync diff` (domains, phones, steps, patterns changed); signs offline with `library-sync sign --key`; pushes signed files.
- Defence surviving key compromise: existing brands' domains and phone numbers only from the shipped snapshot (changes wait for an app release).
Owner: the key and the offline signing step.

### TL-2 Medium: version freeze
bundle.rs:215-227 (up to six u32 parts, no upper bound/date check, strict is_newer); library.rs:391, :469, :505. Version 4294967295 blocks all future updates until reset.
Fix: require YYYY.MM.DD.N with a valid date at most 7 days after the device clock and the app's build date; when a stored update fails these rules at load, fall back to the shipped library.

### TL-3 Medium: model patterns with many `*` make matching exponential
crates/core/src/appliances/mod.rs:58-73 (any number of *, no length cap); matching.rs:103-145 (fit recurses over every split, no memoisation); called for every family of the matched brand (matching.rs:233). 12 stars vs 18 chars = 51.9M calls (simulated).
Fix: at most 2 `*` and 40 chars per pattern; cap the model at 40 chars before matching; memoise fit on (pattern idx, model idx, budget); mirror in libcheck.
Test: 30-star pattern refused; 20 stars vs 30 chars finishes < 50 ms.

### TL-4 Low: library-sync follows symlinks (tools/library-sync/src/main.rs:85-104), fetch --tag trusts a mutable tag (:211-266), publish.yml:89-90 cargo run without --locked. Fix: refuse symlinks (symlink_metadata); --expect-commit; --locked.

### TL-5 Low: `hw export` writes sensitive data with umask perms and overwrites (crates/cli/src/main.rs:717-722). Fix: create_new (or --force), mode 0600.

## PART 3: CI and supply chain

### CI-1 High (owner): no branch protection, rulesets or required checks on either repo
/branches/main/protection 404; /rulesets []; same for library repo main and published. allowed_actions: all, sha_pinning_required: false. Dependabot security updates disabled; no dependabot.yml or CODEOWNERS.
Fix (owner): rulesets on main for both repos (require PR, required status checks, block force-push/deletion); library `published` writable by the Actions bot only; tag ruleset for v*; require SHA pinning; Dependabot alerts+updates (cargo, npm, actions, gradle); 2FA/passkey; fine-grained repo-scoped tokens for agents.

### CI-2 Medium: Actions pinned to mutable tags; dtolnay/rust-toolchain@stable is a branch
ci.yml (checkout@v4, rust-cache@v2, setup-node@v4, setup-java@v4, setup-python@v5, upload-artifact@v4, setup-android@v3, install-action@v2, cargo-deny-action@v2, dtolnay/rust-toolchain@stable). Library publish.yml:61,68,75,77 and check.yml.
Fix: pin every action to a full SHA with the version in a comment; Dependabot bumps; exact tool versions for install-action; pin toolchain 1.92.0. Test: grep -E 'uses: [^@]+@[^0-9a-f]' returns nothing.

### CI-3 Medium: library publish job compiles ~200 crates without --locked while holding a contents:write token (library repo publish.yml :28-29, :59-64, :77-80, :82-92, :94-125)
Fix: split: job A read-only, persist-credentials: false, --locked, builds bundle, uploads artifact + SHA-256; job B write token, no build/cache/third-party actions, re-checks SHA and commits.

### CI-4 Medium: cargo-deny never reads app/src-tauri/Cargo.lock (727 packages); no npm audit step; nothing gates merges
ci.yml:33-40. Fix: add cargo deny --manifest-path app/src-tauri/Cargo.toml check advisories licenses sources (graph targets android + ios), triage findings; npm audit --omit=dev --audit-level=high.

### CI-5 Medium (design, owner): planned App Store signing uses repository-level secrets, unprotected v* tags, mutable actions (docs/IOS-RELEASE.md:108-113, :144-190); no Android upload-key plan in GO-LIVE.md.
Fix: environment secrets with owner as required reviewer, protected tags only; least-role API key; Play App Signing; pinned actions, no caches, exact tool versions, artifact SHA-256, provenance attestations.

### CI-6 Low: no rust-toolchain.toml; docker images by tag; gradle-wrapper.properties has no distributionSha256Sum, no wrapper validation, no verification-metadata.xml; requirements-dev.txt unpinned.

### CI-7 Info: OCR model hashes match README but no test checks them (add to crates/media/tests/ocr.rs).

### CI-8 Low: add-on image: config.yaml:16-17 names a ghcr image no workflow builds; Dockerfile:10 COPY . . with no .dockerignore; runs as root.

## Clean
Full-history secret scan; TRUSTED_RELEASE_KEYS empty, only test seed [7u8;32] in cfg(test); no pull_request_target or script injection; npm audit 0; all crates from crates.io; workflow permissions contents: read.
