#!/bin/sh
# Sign the iOS build for a development iPhone, install it, and launch it.
#
#   TARGET=aarch64-apple-ios PROFILE=release packaging/ios/bundle.sh
#   IOS_SIGN_IDENTITY=<codesign identity or SHA-1> \
#   IOS_PROFILE=<path to a development .mobileprovision covering com.lonje.froxel> \
#   IOS_DEVICE=<device id from `xcrun devicectl list devices`> \
#   tools/ios_device.sh
#
# `security find-identity -v -p codesigning` lists the identities. The phone
# must be unlocked. Release builds for the App Store are signed by
# release.yml, not by this script (docs/releasing.md).
set -eu

: "${IOS_SIGN_IDENTITY:?set IOS_SIGN_IDENTITY}"
: "${IOS_PROFILE:?set IOS_PROFILE}"
: "${IOS_DEVICE:?set IOS_DEVICE}"

root=$(cd "$(dirname "$0")/.." && pwd)
app=${IOS_APP:-$root/target/aarch64-apple-ios/release/Froxel.app}
bundle=com.lonje.froxel
[ -d "$app" ] || { echo "no $app: run packaging/ios/bundle.sh first" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
security cms -D -i "$IOS_PROFILE" > "$work/profile.plist"
team=$(plutil -extract TeamIdentifier.0 raw "$work/profile.plist")
cat > "$work/entitlements.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>application-identifier</key><string>$team.$bundle</string>
<key>com.apple.developer.team-identifier</key><string>$team</string>
<key>get-task-allow</key><true/>
</dict></plist>
EOF

cp "$IOS_PROFILE" "$app/embedded.mobileprovision"
if [ -d "$app/Frameworks" ]; then
  for framework in "$app"/Frameworks/*; do
    codesign --force --sign "$IOS_SIGN_IDENTITY" "$framework"
  done
fi
codesign --force --sign "$IOS_SIGN_IDENTITY" --entitlements "$work/entitlements.plist" "$app"
codesign --verify --verbose=1 "$app"

xcrun devicectl device install app --device "$IOS_DEVICE" "$app"
xcrun devicectl device process launch --terminate-existing --device "$IOS_DEVICE" "$bundle"
