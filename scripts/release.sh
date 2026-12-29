#!/bin/bash
# Builds a signed and notarized Reviewer.dmg for a release, and the update installed copies
# download (README: "Releasing").
#
# Needs, once per Mac:
#   - a "Developer ID Application" certificate (with its private key) in the login keychain;
#   - a notarytool profile in the Keychain, by default `reviewer-notary`:
#       xcrun notarytool store-credentials reviewer-notary --apple-id <Apple ID> --team-id <Team ID>
#   - the update signing key in the Keychain, by default service `reviewer-updater` (made once,
#     ever, by scripts/updater-key.sh; on another Mac, put your copy back as it says).
# No secret lives in this repository or in the environment: notarytool reads the profile from
# the Keychain, and the update key goes from the Keychain to the one command that signs.
#
# Steps: check that the third-party licenses Settings lists match the dependencies, and that
# CHANGELOG.md has this version (its notes) -> fetch the Windows installer CI built from this
# commit (scripts/windows-setup.mjs) -> build Reviewer.app signed with the Developer ID
# (hardened runtime) -> notarize it and staple the ticket (so a first launch works offline) ->
# pack it as Reviewer.app.tar.gz, sign that and the Windows installer (as Reviewer-setup.exe) with
# the update key, and write latest.json (what the updater reads) and notes.md -> put the app in a
# disk image with a link to /Applications -> sign, notarize and staple the image -> check the app, the image and the update as Gatekeeper
# will. The results are in target/release-dmg/<version>/. Asset names are fixed: the page's
# macOS link is .../releases/latest/download/Reviewer.dmg, and the updater reads
# .../releases/latest/download/latest.json. The page's download buttons get the version.
#
# The Windows installer comes from CI, so push the release's commit to main first: the script waits
# for the run's Windows jobs and takes the installer only if they passed. macOS tests that failed
# there stop the release too; ones that never got a runner only bring a warning. WINDOWS_SETUP
# changes that:
#   WINDOWS_SETUP=<path>   use this *-setup.exe instead; that it was built from this commit is
#                          yours to check (one built for another version is refused either way);
#   WINDOWS_SETUP=none     a macOS-only release: Windows copies are offered no update until a
#                          release has one, and the page keeps the last Windows version.
#
# Usage: scripts/release.sh   (NOTARY_PROFILE=<name>, UPDATER_KEY=<service> to use others)
# Needs `gh`, logged in, for the Windows installer.
set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE="${NOTARY_PROFILE:-reviewer-notary}"
UPDATER_KEY="${UPDATER_KEY:-reviewer-updater}"
WINDOWS_SETUP="${WINDOWS_SETUP:-ci}"
VERSION=$(node -p "require('./src-tauri/tauri.conf.json').version")
OUT="target/release-dmg/$VERSION"
APP="target/release/bundle/macos/Reviewer.app"
LICENSES="src/generated/third-party-licenses.json"

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

# Submits a file for notarization and waits; fails with Apple's log unless it was accepted.
notarize() {
  local file="$1" result id status
  result=$(xcrun notarytool submit "$file" --keychain-profile "$PROFILE" --wait --output-format json)
  id=$(printf '%s' "$result" | sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p')
  status=$(printf '%s' "$result" | sed -n 's/.*"status" *: *"\([^"]*\)".*/\1/p')
  echo "Submission $id: $status"
  if [ "$status" != "Accepted" ]; then
    [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$PROFILE" || true
    die "notarization of $(basename "$file") was not accepted"
  fi
}

step "Checks"
[ -z "$(git status --porcelain)" ] || die "commit or stash your changes first: a release is built from a commit"
# Settings › About lists the licenses of the third-party code that ships; they must match the
# dependencies this release is built from.
node scripts/third-party-licenses.mjs || die "couldn't list the third-party licenses (see above)"
[ -z "$(git status --porcelain -- "$LICENSES")" ] ||
  die "the dependencies changed since $LICENSES was generated: review and commit the regenerated file, then run the release again"
IDENTITY=$(security find-identity -v -p codesigning |
  sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)
[ -n "$IDENTITY" ] || die "no \"Developer ID Application\" certificate in the keychain"
xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null ||
  die "the notarytool profile \"$PROFILE\" doesn't work (xcrun notarytool store-credentials …)"
# The update: a public key in tauri.conf.json, notes in CHANGELOG.md, the key in the Keychain.
case "$WINDOWS_SETUP" in
  ci | none) ;;
  *)
    [ -f "$WINDOWS_SETUP" ] || die "WINDOWS_SETUP=$WINDOWS_SETUP isn't a file (or ci, or none)"
    # The build starts by emptying $OUT.
    [ "$(cd "$(dirname "$WINDOWS_SETUP")" && pwd -P)" != "$(pwd -P)/$OUT" ] ||
      die "WINDOWS_SETUP=$WINDOWS_SETUP is in $OUT, which this release replaces: move it elsewhere first"
    ;;
esac
node scripts/updater-manifest.mjs --check || die "the update can't be made (see above)"
for account in private-key password; do
  security find-generic-password -s "$UPDATER_KEY" -a "$account" >/dev/null 2>&1 ||
    die "no update key ($UPDATER_KEY, $account) in the Keychain: scripts/updater-key.sh makes it, once ever; on another Mac, put your copy back"
done
echo "Version $VERSION, commit $(git rev-parse --short HEAD)"
echo "Signing as $IDENTITY"

step "The Windows installer"
if [ "$WINDOWS_SETUP" = none ]; then
  WINDOWS_SETUP=""
  echo "None: a macOS-only release. Windows copies are offered no update until a release has one."
else
  if [ "$WINDOWS_SETUP" = ci ]; then
    WINDOWS_SETUP=$(node scripts/windows-setup.mjs "target/release-dmg/windows-setup") ||
      die "no Windows installer for this commit (see above); WINDOWS_SETUP=none releases for macOS only"
  fi
  [ -f "$WINDOWS_SETUP" ] || die "no Windows installer at \"$WINDOWS_SETUP\""
  # Of this version.
  node scripts/updater-manifest.mjs --check "$WINDOWS_SETUP" || die "the update can't be made (see above)"
fi

step "Building Reviewer.app, signed"
rm -rf "$OUT" && mkdir -p "$OUT"
APPLE_SIGNING_IDENTITY="$IDENTITY" npm run tauri build -- --bundles app
codesign --verify --deep --strict --verbose=2 "$APP"
# Read into a variable: piping into `grep -q` would cut codesign off and fail under pipefail.
signature=$(codesign -dv "$APP" 2>&1)
[[ "$signature" == *"(runtime)"* ]] || die "the app isn't signed with the hardened runtime"

step "Notarizing Reviewer.app"
ditto -c -k --keepParent "$APP" "$OUT/Reviewer.zip"
notarize "$OUT/Reviewer.zip"
rm "$OUT/Reviewer.zip"
xcrun stapler staple "$APP"

step "Packing and signing the update"
# The stapled app, the same as in the disk image, as Reviewer.app at the archive's root (the
# updater drops the first path component), without macOS metadata files or extended attributes.
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -czf "$OUT/Reviewer.app.tar.gz" \
  -C "$(dirname "$APP")" Reviewer.app
# The key goes from the Keychain to this one command, and only through its environment.
TAURI_SIGNING_PRIVATE_KEY="$(security find-generic-password -s "$UPDATER_KEY" -a private-key -w)" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(security find-generic-password -s "$UPDATER_KEY" -a password -w)" \
  npx --no-install tauri signer sign --app-version "$VERSION" "$OUT/Reviewer.app.tar.gz" >/dev/null
if [ -n "$WINDOWS_SETUP" ]; then
  # The Windows installer the updater runs, signed with the same key, for this version.
  cp "$WINDOWS_SETUP" "$OUT/Reviewer-setup.exe"
  TAURI_SIGNING_PRIVATE_KEY="$(security find-generic-password -s "$UPDATER_KEY" -a private-key -w)" \
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(security find-generic-password -s "$UPDATER_KEY" -a password -w)" \
    npx --no-install tauri signer sign --app-version "$VERSION" "$OUT/Reviewer-setup.exe" >/dev/null
fi
# Checks the signature(s) as the app's updater will, then writes latest.json and notes.md.
node scripts/updater-manifest.mjs "$OUT"

step "Making Reviewer.dmg"
STAGING="$OUT/staging"
mkdir -p "$STAGING"
ditto "$APP" "$STAGING/Reviewer.app"
ln -s /Applications "$STAGING/Applications"
hdiutil create -volname "Reviewer" -srcfolder "$STAGING" -ov -format UDZO "$OUT/Reviewer.dmg" >/dev/null
rm -rf "$STAGING"
codesign --sign "$IDENTITY" --timestamp "$OUT/Reviewer.dmg"

step "Notarizing Reviewer.dmg"
notarize "$OUT/Reviewer.dmg"
xcrun stapler staple "$OUT/Reviewer.dmg"

step "Checking as Gatekeeper will"
spctl --assess --type execute --verbose=2 "$APP"
spctl --assess --type open --context context:primary-signature --verbose=2 "$OUT/Reviewer.dmg"
xcrun stapler validate "$APP"
xcrun stapler validate "$OUT/Reviewer.dmg"
# The update, unpacked as the updater will.
UNPACKED="$OUT/update-check"
rm -rf "$UNPACKED" && mkdir -p "$UNPACKED"
tar -xzf "$OUT/Reviewer.app.tar.gz" -C "$UNPACKED"
codesign --verify --deep --strict --verbose=2 "$UNPACKED/Reviewer.app"
spctl --assess --type execute --verbose=2 "$UNPACKED/Reviewer.app"
xcrun stapler validate "$UNPACKED/Reviewer.app"
rm -rf "$UNPACKED"

step "The page's download buttons say $VERSION, and its changelog has it"
if [ -n "$WINDOWS_SETUP" ]; then
  node scripts/page-downloads.mjs --windows docs/index.html
else
  node scripts/page-downloads.mjs docs/index.html
fi
node scripts/changelog-html.mjs CHANGELOG.md docs/index.html
git diff --quiet docs/index.html ||
  echo "docs/index.html changed: commit it, and push it once the release is out (its Windows buttons link to this version)."

step "Done"
ASSETS=("$OUT/Reviewer.dmg" "$OUT/Reviewer.app.tar.gz")
[ -z "$WINDOWS_SETUP" ] || ASSETS+=("$OUT/Reviewer-setup.exe")
ls -lh "${ASSETS[@]}" "$OUT/latest.json"
echo "Publish it (needs your go-ahead). Once it's published, installed copies offer the update"
echo "within hours; with --draft, it waits until you publish the draft on GitHub:"
echo "  gh release create v$VERSION ${ASSETS[*]} $OUT/latest.json \\"
echo "    --target $(git rev-parse HEAD) --title \"Reviewer $VERSION\" --notes-file $OUT/notes.md"
