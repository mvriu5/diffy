#!/bin/bash
set -euo pipefail
app=Diffy.app
pkg=Diffy-macOS-ARM64.pkg
zip=Diffy-macOS.zip
test "$(uname -m)" = arm64
plutil -lint "$app/Contents/Info.plist"
lipo "$app/Contents/MacOS/diffy" -verify_arch arm64
# By default the installer updates any copy of the app it finds, wherever it is,
# instead of installing to /Applications.
component() {
  local root="$RUNNER_TEMP/pkgroot" plist="$RUNNER_TEMP/components.plist"
  mkdir "$root"
  ditto "$app" "$root/$app"
  pkgbuild --analyze --root "$root" "$plist"
  plutil -replace 0.BundleIsRelocatable -bool NO "$plist"
  pkgbuild --root "$root" --component-plist "$plist" --install-location /Applications \
    --identifier "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")" \
    --version "$DIFFY_VERSION" "$RUNNER_TEMP/Diffy.pkg"
}
if [[ "$GITHUB_REF_TYPE" == tag ]]; then
  : "${MAC_CERTIFICATES_P12:?Developer ID certificates required}" "${MAC_CERTIFICATES_PASSWORD:?Password required}"
  : "${APPLE_TEAM_ID:?Team required}" "${APPLE_ID:?Account required}" "${APPLE_APP_PASSWORD:?App password required}"
  keychain="$RUNNER_TEMP/diffy.keychain-db"
  p12="$RUNNER_TEMP/diffy.p12"
  trap 'rm -f "$p12"; security delete-keychain "$keychain" || true' EXIT
  password=$(openssl rand -hex 32)
  security create-keychain -p "$password" "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"
  printf '%s' "$MAC_CERTIFICATES_P12" | base64 -D > "$p12"
  security import "$p12" -k "$keychain" -P "$MAC_CERTIFICATES_PASSWORD" -T /usr/bin/codesign -T /usr/bin/productbuild
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
  identity() {
    security find-identity -v "$keychain" | awk -v kind="Developer ID $1:" -v team="($APPLE_TEAM_ID)" 'index($0,kind) && index($0,team) {print $2}'
  }
  application=$(identity Application)
  installer=$(identity Installer)
  [[ "$application" =~ ^[0-9A-Fa-f]{40}$ && "$installer" =~ ^[0-9A-Fa-f]{40}$ ]]
  notarize() {
    xcrun notarytool submit "$1" --apple-id "$APPLE_ID" --password "$APPLE_APP_PASSWORD" --team-id "$APPLE_TEAM_ID" --wait --timeout 30m
    xcrun stapler staple "$2"
    xcrun stapler validate "$2"
  }
  codesign --force --options runtime --timestamp --sign "$application" "$app"
  ditto -c -k --keepParent "$app" "$RUNNER_TEMP/notarize.zip"
  notarize "$RUNNER_TEMP/notarize.zip" "$app"
  spctl --assess --type execute --verbose "$app"
  component
  productbuild --sign "$installer" --timestamp --package "$RUNNER_TEMP/Diffy.pkg" "$pkg"
  notarize "$pkg" "$pkg"
  pkgutil --check-signature "$pkg"
  spctl --assess --type install --verbose "$pkg"
else
  codesign --force --sign - "$app"
  component
  productbuild --package "$RUNNER_TEMP/Diffy.pkg" "$pkg"
fi
codesign --verify --strict --verbose "$app"
ditto -c -k --keepParent "$app" "$zip"
ditto -x -k "$zip" "$RUNNER_TEMP/portable"
codesign --verify --strict "$RUNNER_TEMP/portable/$app"
sudo installer -pkg "$pkg" -target /
codesign --verify --strict --verbose "/Applications/$app"
cmp "$app/Contents/MacOS/diffy" "/Applications/$app/Contents/MacOS/diffy"
test -f "/Applications/$app/Contents/Resources/Diffy.icns"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "/Applications/$app/Contents/Info.plist")" = "$DIFFY_VERSION"
