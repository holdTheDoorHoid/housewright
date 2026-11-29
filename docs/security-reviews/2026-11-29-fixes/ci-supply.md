# Build pipeline and supply-chain fixes (2026-11-29)

Branch `sec/ci-supply`, from main 2083c66. Findings CI-2, CI-4, CI-6, CI-7,
TL-4 and TL-5 of the 2026-11-29 review. CI-1, CI-5 are the owner's (checklist
below); CI-3 and CI-8 are open.

**What has and has not been proven.** The Rust changes were built and tested
on a developer machine. The workflow file was only checked as valid YAML and
for unpinned actions. Nothing in `.github/` has run on GitHub yet: the first CI
run is the real test, and the new `deny-app` job may fail on that first run
(see "Expect a red job").

## What changed and why

### Actions pinned to commit SHAs (CI-2)

A tag such as `@v4` can be moved by whoever controls that action's repository
(or whoever steals their login), and the next CI run then runs their code with
our repository's token. A 40-character commit cannot be moved. Each `uses:` in
`.github/workflows/ci.yml` is now a full commit with the version in a comment.
Dependabot (below) proposes bumps.

| Action | Was | Now (commit) | Version |
|---|---|---|---|
| actions/checkout | @v4 | 11d5960a326750d5838078e36cf38b85af677262 | v4.4.0 |
| Swatinem/rust-cache | @v2 | d1527c8f67ef9af357290475d4af4b0fab8f12e0 | v2.9.3 |
| actions/setup-node | @v4 | 49933ea5288caeca8642d1e84afbd3f7d6820020 | v4.4.0 |
| actions/setup-java | @v4 | cf277c60eb25467037889841efdb72551f06f6c3 | v4.9.1 |
| actions/setup-python | @v5 | a26af69be951a213d495a4c3e4e4022e16d87065 | v5.6.0 |
| actions/upload-artifact | @v4 | ea165f8d65b6e75b540449e92b4886f43607fa02 | v4.6.2 |
| android-actions/setup-android | @v3 | 9fc6c4e9069bf8d3d10b2204b1fb8f6ef7065407 | v3.2.2 |
| taiki-e/install-action | @v2 | 073e1fd0bc889c9aee68dbaaa927cde1b5653a83 | v2.90.11 |
| EmbarkStudios/cargo-deny-action | @v2 | bb119f768ea239e765aeaef5769558d4f21213aa | v2.1.5 |
| dtolnay/rust-toolchain | @stable (a branch) | 683b588c487a69d01f6c6ddf40f036ff682cc2c8 | v1 |
| gradle/actions/wrapper-validation | (new) | 8da46b539cd8fe6ab27ca75128919a18d757604c | v6.4.1 |

Each commit was confirmed to exist in its action's repository. The cargo-deny
action's v2 was already resolving to this same commit in the latest CI run, so
that one changes nothing (it bundles cargo-deny 0.22.2).

Newer major versions exist for several actions (checkout v7, setup-node v7,
and so on). They were left alone on purpose: a major upgrade is a behaviour
change, not a security pin. Dependabot will offer them one at a time.

Tools and toolchain:

- Rust is pinned to `1.99.1` (the version on the development machine) in all
  five places that install it. Until now CI used "stable", which was 1.100.1
  in the last run, so **CI will now build with an older compiler than it did
  yesterday**; if clippy on 1.100 would have flagged something 1.99.1 does not,
  that appears when the pin is next raised. Raise it deliberately, in one
  commit, in both places (the workflow and, by habit, the development
  machines). No `rust-toolchain.toml` was added, as asked.
- wasm-pack `0.15.1` and tauri-cli `2.12.6` (workflow `install-action`
  inputs; the iOS job's `cargo install` now says `=2.12.6`). Source: the
  versions the latest CI run (id 46253513398, on 2083c66) printed for wasm-pack
  and the iOS `tauri-cli` install. The Android job has never run, so its
  tauri-cli version is taken from the iOS job.
- cargo-deny `0.22.2`: fixed by the pinned action commit above (read from that
  run's log).

### Wider dependency checks (CI-4)

- New job `deny-app`: `cargo-deny` over `app/src-tauri/Cargo.toml`, the
  desktop/mobile app's own lockfile (727 packages the old job never read),
  checking advisories, licences and sources for Linux, Android and iOS.
- New step in the `web` job: `npm audit --omit=dev --audit-level=high`.

**Expect a red job.** cargo-deny is not installed on the machine that wrote
this, so `deny-app` has never run and nobody knows which advisories or
licences the app lockfile trips. It is written to fail visibly (no
`continue-on-error`), and it uses the same `deny.toml` as the existing job.
After the first run, go through each finding: update the dependency if
possible; otherwise add an entry to `deny.toml` with a reason, as the two
existing entries do. No ignore entries were invented. Do not make `deny-app` a
required check until it has gone green once. The `--target` flags in its
`arguments` are also untested.

### Gradle and Python tools (CI-6, partly)

- `gradle-wrapper.properties` now has `distributionSha256Sum` for
  gradle-9.6.1-bin.zip, fetched from `https://services.gradle.org/distributions/gradle-9.6.1-bin.zip.sha256`
  (`9c0f7faeeb306cb14e4279a3e084ca6b596894089a0638e68a07c945a32c9e14`). Gradle
  now refuses a download that does not match.
- The (manual) Android job runs `gradle/actions/wrapper-validation` first,
  which checks the committed `gradle-wrapper.jar` against Gradle's list of
  official releases.
- `requirements-dev.txt`: `ruff==0.17.6`, `mypy==2.4.1`
  (`pytest-homeassistant-custom-component` was already exact), from the same CI
  run's log. Those tools' own dependencies are still unpinned.

### Dependabot and CODEOWNERS

`.github/dependabot.yml` covers cargo (`/` and `/app/src-tauri`), npm (`/app`),
github-actions, gradle (`/app/src-tauri/gen/android`) and pip
(`/integrations/home-assistant`), weekly, with minor and patch updates grouped
into one pull request per ecosystem. `.github/CODEOWNERS` names the owner for
every path. **Correction, made after the branch was merged on 2026-11-29:**
this note first said both files do nothing until the owner turns the matching
GitHub features on. That was wrong. Dependabot's version updates start as
soon as `dependabot.yml` is on `main`: within minutes of the merge it had
opened seven pull requests, each a major version of one tool or package.
`CODEOWNERS` likewise takes effect at once: the owner is asked to review
every pull request. What does wait for the owner's settings (checklist
below): Dependabot alerts and security updates, and making a code owner's
review a requirement. The Dependabot page in the repository ("Insights",
"Dependency graph", "Dependabot") shows the last run of each update and any
problem reading the file.

**What the first run showed, and what was changed the same day.** Eleven pull
requests in a few minutes, every one a major version on its own: five GitHub
Actions (checkout 4 to 7, setup-node 4 to 7, upload-artifact 4 to 7,
setup-java 4 to 6, setup-android 3 to 4), TypeScript 6 to 7, `@types/node` 24
to 26, and four crates (`jni` 0.21 to 0.22 and `base64` 0.22 to 0.23 in the
app shell, `base64` and `tower-http` 0.6 to 0.7 in the workspace). Each ran
the whole of CI twice, once for the push and once for the pull request, and
the queue grew to about 25 runs with `main`'s own run behind them. None of
the eleven was a security fix. So: major versions are now left out of the
file (they are chosen and tested by a person, and several of these, the
Android ones, CI cannot test at all); at most three pull requests are open
per ecosystem; and CI runs once per pull request instead of twice (`push`
now means `main` only).

### Library tool (TL-4)

`library-sync` now refuses any symbolic link in the library files it reads
(files, directories, and `LICENSE`), so a link cannot make it copy some other
file from the machine into `library/`. `library-sync fetch --tag T
--expect-commit <40-character hash>` stops, before writing anything, if the
downloaded archive is a different commit from the one you reviewed (a tag can
be moved afterwards). A short hash is rejected. Five unit tests.

Not done: `--locked` on the library repository's `publish.yml` (that file is in
the other repository; it belongs to CI-3).

### `hw export` (TL-5)

The export file is created readable by its owner only (0600), an existing file
is not replaced unless `--force` is given, a symbolic link at the target is
never followed (not even with `--force`), and after exporting it prints
"This file contains sensitive values (codes, account details) in plain text;
keep it private." Two unit tests (permissions and overwrite; symlink and
dangling symlink). Windows gets no mode bits (there is no 0600 there), only the
overwrite and symlink rules.

### OCR model hashes (CI-7)

`crates/media/tests/ocr_model_hashes.rs` hashes the two files in `models/ocr/`
and compares size and SHA-256 with the README table. It does not load the
models. It carries its own small SHA-256 (checked against three standard test
vectors), because the media crate has no hash dependency and adding one was
outside this task's files.

## Checklist for the owner (settings only you can change)

Do these on `github.com/holdTheDoorHoid/housewright` first, then repeat the
ones marked "both" on `housewright-library`. Menu names change now and then;
if a label is not exactly as written, look for the nearest one.

1. **Passkey or two-step login on your account.** Click your picture (top
   right), "Settings", "Password and authentication". Add a passkey (the
   phone or laptop unlock you already use) or an authenticator app, and save
   the recovery codes somewhere offline. This protects everything else below:
   anyone who gets into your account can switch the rules off. (both)
2. **Protect `main`.** Repository "Settings", left menu "Rules", "Rulesets",
   "New ruleset", "New branch ruleset". Name it `protect-main`. Set
   Enforcement status to "Active". Under "Target branches" choose "Add target",
   "Include default branch". Under "Branch rules" tick:
   - "Restrict deletions" and "Block force pushes";
   - "Require a pull request before merging" (set required approvals to 0 while
     you are the only maintainer, otherwise you cannot merge your own work);
   - "Require status checks to pass": "Add checks" and pick `check`, `deny`,
     `web`, `home-assistant` and `ios`. The names appear in the list only after
     they have run once. Leave `deny-app` out until it has gone green once.
     `android` is manual-only, so never require it.

   Do not tick "Require review from Code Owners" while you are the only
   maintainer: GitHub does not let you approve your own pull request, so it
   would lock you out. Turn it on when a second maintainer exists, and the
   CODEOWNERS file starts working. Click "Create". (both)
3. **Protect release tags.** Same place: "Rules", "Rulesets", "New ruleset",
   "New tag ruleset". Name `protect-release-tags`, Active, "Add target",
   "Include by pattern", `v*`. Tick "Restrict deletions", "Restrict updates"
   (a published tag can then never be moved) and "Block force pushes". Click
   "Create". If you want to create tags yourself, leave "Restrict creations"
   off. (both)
4. **Require pinned actions.** "Settings", "Actions", "General". Under
   "Actions permissions" there is a box named "Require actions to be pinned to
   a full-length commit SHA"; tick it and save. After that, any workflow that
   uses `@v4` style references stops running, which is why the workflow was
   pinned first. Merge this branch before ticking it. (both; the library
   repository's workflows are not pinned yet, see "Still open")
5. **Dependabot.** "Settings", "Advanced Security" (older name: "Code security
   and analysis"). Turn on "Dependency graph", "Dependabot alerts", "Dependabot
   security updates" and "Dependabot version updates" (the last one reads
   `.github/dependabot.yml` after it is merged). Also turn on "Secret
   scanning" and "Push protection" here; they cost nothing for a public
   repository. (both)
6. **Who can run workflows.** In "Settings", "Actions", "General", under "Fork
   pull request workflows from outside collaborators" choose "Require approval
   for all outside collaborators", and under "Workflow permissions" keep "Read
   repository contents and packages permissions". (both)
7. **`housewright-library`, branch `published`.** Every installed app reads
   this branch, so whoever can write to it can change what households see.
   Make a second branch ruleset there named `protect-published`, target the
   branch `published`, tick "Restrict deletions", "Block force pushes" and
   "Restrict updates", and under "Bypass list" add only the GitHub Actions
   app (so the publish workflow can write and you cannot do it by accident
   from your laptop). Also apply item 2 to its `main`.
8. **Tokens for agents and scripts.** "Settings" (your account), "Developer
   settings", "Personal access tokens", "Fine-grained tokens": create one per
   task, for one repository, with the shortest expiry that works, and delete
   it afterwards. Avoid "classic" tokens, which reach everything you own.

### Design for release signing (before the first store release)

Not built; this is what to set up so a stolen workflow cannot sign releases.

- Store signing keys and store API keys as **environment secrets**, not
  repository secrets. "Settings", "Environments", "New environment", name it
  `release`. Under "Deployment protection rules" tick "Required reviewers" and
  add yourself; under "Deployment branches and tags" choose "Selected branches
  and tags" and add the tag pattern `v*` (with the tag ruleset above, only a
  tag nobody can move may release). Put the secrets in that environment. A job
  can read them only by naming `environment: release`, and then waits for your
  approval click. If "Prevent self-review" is on, turn it off while you are the
  only maintainer.
- Android: use **Play App Signing**. Google keeps the real app signing key;
  CI only holds an *upload key* that Google can reset if it leaks. Keep that
  upload key in the `release` environment only.
- iOS: an App Store Connect API key with the lowest role that can upload
  builds, also in `release`; no certificates stored when automatic signing
  with that key will do.
- The release job: pinned actions only, no cache restore, exact tool versions,
  publish the SHA-256 of each artifact, and add build provenance attestations.
- Needs the owner to confirm before this is written into `docs/GO-LIVE.md` and
  `docs/IOS-RELEASE.md` (proposed text below).

## Still open

- **CI-1, CI-5**: the checklist and design above; nothing done on GitHub.
- **CI-3** (library repository): the publish job compiles about 200 crates
  without `--locked` while holding a write token, and its actions are tag-pinned.
  The fix is two jobs: one read-only that builds the bundle and uploads it as
  an artifact with its SHA-256, and one write job that only checks the hash
  and commits. Belongs in that repository. The library tool's `--locked`
  (part of TL-4) goes in with it.
- **CI-8** (Home Assistant add-on image): the add-on names an image no
  workflow builds, the Dockerfile copies the whole directory (`COPY . .`, no
  `.dockerignore`) and runs as root. Not touched.
- **CI-6 remainder**: Docker base images are still by tag, not digest;
  Gradle dependency verification (`verification-metadata.xml`) does not exist;
  Python tools' transitive dependencies are unpinned.
- **TL-1 to TL-3** are not in this branch (core crates).
- The `--target` flags and the whole `deny-app` job, the new `npm audit` step
  and the wrapper-validation step have not run.

## Verification performed

- `python3 -c "import yaml,sys; yaml.safe_load(open(sys.argv[1]))" .github/workflows/ci.yml` and the same for `dependabot.yml`: both parse.
- `grep -nE 'uses: [^@]+@[^0-9a-f]' .github/workflows/*.yml`: no output; every `uses:` line also matches `@<40 hex> #`.
- With `CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`:
  `cargo test -p housewright-cli` (2 new unit tests plus the session test),
  `cargo test -p housewright-library-sync` (5 tests), `cargo test -p
  housewright-media --test ocr_model_hashes` (2 tests) all pass;
  `cargo clippy` on those three packages with `--all-targets -- -D warnings` and
  `cargo fmt --all --check` are clean. Built with rustc 1.99.1.

## Proposed text for shared docs (not applied)

For `docs/SECURITY.md`:

> **Build pipeline.** Every GitHub Action in CI is pinned to a full commit
> SHA with its version in a comment, and Rust and the build tools are pinned to
> exact versions; Dependabot proposes updates weekly. `main` and `v*` tags are
> protected by rulesets, and releases are signed only by a job that waits for
> the owner's approval in the `release` environment. `hw export` writes
> private (0600) files and never overwrites without `--force`.

For `docs/DECISIONS.md` (as *Proposed*):

> **D-xxx (Proposed).** CI actions are pinned by commit SHA; the Rust
> toolchain is pinned in the workflow and raised deliberately, not by "stable".
> Release signing material lives only in the `release` environment with the
> owner as required reviewer; Android uses Play App Signing.

For `docs/GO-LIVE.md` and `docs/IOS-RELEASE.md`: replace "repository secrets"
with "secrets of the `release` environment (owner approval required)", and add
that releases are made only from protected `v*` tags.
