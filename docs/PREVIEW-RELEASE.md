# Publishing a preview

The public preview (D-366): the web app on Cloudflare Pages and an Android
package signed with the separate preview key, on a GitHub pre-release. It is
local-only (no hosting); see the README's "Try the preview" for what testers
are told. Nothing here needs a store or a hosting account; the web part
needs a free Cloudflare account and one Cloudflare token in a protected
GitHub environment.

## Once, before the first preview

1. Cloudflare (free account): Workers & Pages › Create › Pages › **Direct
   Upload**, project name `housewright-preview` (that gives
   https://housewright-preview.pages.dev; if the name is taken, use another
   and change `--project-name` and the addresses in
   `.github/workflows/preview-web.yml` and the README). Upload any small
   placeholder folder to create it.
2. Cloudflare › My Profile › API Tokens › Create Token › Custom token:
   permission **Account › Cloudflare Pages › Edit**, for your account only,
   with an expiry date you will remember. Copy the token and your Account ID
   (on the Workers & Pages overview).
3. GitHub › the repository › Settings › Environments › New environment
   `preview-web`: Required reviewers: yourself; Deployment branches and
   tags: **Selected**, add `main` only. In that environment (not as
   repository secrets) add the secrets `CLOUDFLARE_API_TOKEN` and
   `CLOUDFLARE_ACCOUNT_ID`.
4. On the computer that signs: the preview keystore is
   `~/.housewright-preview/preview.keystore` (alias `housewright-preview`,
   password in `~/.housewright-preview/keystore-password.txt`). Keep a copy
   on a USB stick somewhere else. Never put either file, or the password, in
   the repository, in GitHub secrets, in an issue or in a chat. If the key is
   lost, the next preview needs a new key and every tester must reinstall.

## Each preview (N = 1, 2, 3, …)

### 1. Set the version

In `app/src-tauri/tauri.preview.conf.json` set `"version":
"0.1.0-preview.N"` and `"versionCode": N`, by a pull request merged to
`main`. (The store build later uses the normal version and a larger code.)

### 2. Publish the web app

Actions › **Preview web app** › Run workflow › branch `main`. It tests,
builds with `HW_PREVIEW=1`, checks the page says it is a preview, adds the
response headers, and waits for your approval of the `preview-web`
environment before it deploys. Open https://housewright-preview.pages.dev and check that
the "Preview" notice is at the top and that Sync and devices offers only
your own server.

### 3. Build the Android package (on your computer, from `main`)

```sh
git switch main && git pull
cd app
npm ci
export NDK_HOME="$ANDROID_HOME/ndk/30.0.16248370"
export HW_ANDROID_KEYSTORE="$HOME/.housewright-preview/preview.keystore"
export HW_ANDROID_KEY_ALIAS=housewright-preview
export HW_ANDROID_KEYSTORE_PASSWORD="$(cat "$HOME/.housewright-preview/keystore-password.txt")"
npx tauri android build --apk --config src-tauri/tauri.preview.conf.json
unset HW_ANDROID_KEYSTORE_PASSWORD
cp src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk \
   ~/housewright-0.1.0-preview.N.apk
```

The `--config` file sets the preview version and builds the interface with
`HW_PREVIEW=1`. Without the three `HW_ANDROID_*` variables the package
comes out unsigned (`…-release-unsigned.apk`); with only some of them the
build stops with an error.

Check it before publishing (build tools from the Android SDK):

```sh
apksigner verify --print-certs ~/housewright-0.1.0-preview.N.apk
#   Signer #1 certificate SHA-256 digest must be
#   847144aeba2b35a44b11021d2ce65aff3b8b1218e1444f694f71e88ec90eb3d6
apkanalyzer manifest print ~/housewright-0.1.0-preview.N.apk | grep -E 'debuggable|taskAffinity|versionName'
#   no android:debuggable; taskAffinity=""; versionName="0.1.0-preview.N"
sha256sum ~/housewright-0.1.0-preview.N.apk
```

Install it on a phone once (`adb install`), and check the notice shows and
Sync and devices has no hosting.

### 4. Tag and release

Tag the commit on `main` the package was built from. Use `preview-N`,
**never `v…`**: a `v*` tag starts the server image release job.

```sh
git tag preview-N
git push origin preview-N
gh release create preview-N --prerelease \
  --title "Preview N (0.1.0-preview.N)" \
  --notes "An early test version: keep a backup file, and don't rely on it alone for safety checks such as smoke alarms. Install steps: see the README, Try the preview.

Web: https://housewright-preview.pages.dev
APK SHA-256: <paste from sha256sum>
Signing certificate SHA-256: 84:71:44:AE:BA:2B:35:A4:4B:11:02:1D:2C:E6:5A:FF:3B:8B:12:18:E1:44:4F:69:4F:71:E8:8E:C9:0E:B3:D6
Report problems: https://github.com/holdTheDoorHoid/housewright/issues" \
  ~/housewright-0.1.0-preview.N.apk
```

`--prerelease` keeps it off "Latest". Then delete the local copies of the
package if you like; the keystore stays where it is.

## Before the full launch

The preview is not the launch. Before it: the web app gets its final
address (GO-LIVE, "Web app headers"); the Android app
is signed by Play App Signing with an upload key, not the preview key; and
testers are told to back up, remove the preview and restore into the store
version.
