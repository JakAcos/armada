#!/bin/sh
# Builds the Rust core for iOS, its Swift bindings and xcframework, the Xcode project, and the app.
#
#   native/ios/build.sh                 Simulator app (Release) in native/ios/build/
#   native/ios/build.sh device          Device build as well (needs a signing team in Xcode)
#   CONFIGURATION=Debug native/ios/build.sh
#
# Needs Xcode, rustup with aarch64-apple-ios and aarch64-apple-ios-sim, and python3.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
CORE="$HERE/../core"
GENERATED="$HERE/Generated"
TARGET_DIR="${CARGO_TARGET_DIR:-$CORE/target}"
CONFIGURATION="${CONFIGURATION:-Release}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
export PATH="$HOME/.cargo/bin:$PATH"
export IPHONEOS_DEPLOYMENT_TARGET=18.0

echo "==> Rust core"
cd "$CORE"
cargo build --release --lib --target aarch64-apple-ios-sim
cargo build --release --lib --target aarch64-apple-ios

echo "==> Swift bindings"
rm -rf "$GENERATED"
mkdir -p "$GENERATED/include"
cargo run --release --quiet --features bindgen --bin uniffi-bindgen -- generate \
  --library "$TARGET_DIR/aarch64-apple-ios-sim/release/libarmada_core.a" \
  --language swift --out-dir "$GENERATED/bindings"
mv "$GENERATED/bindings/armada_core.swift" "$GENERATED/armada_core.swift"
mv "$GENERATED/bindings/armada_coreFFI.h" "$GENERATED/include/"
mv "$GENERATED/bindings/armada_coreFFI.modulemap" "$GENERATED/include/module.modulemap"
rm -rf "$GENERATED/bindings"

echo "==> xcframework"
xcodebuild -create-xcframework \
  -library "$TARGET_DIR/aarch64-apple-ios/release/libarmada_core.a" -headers "$GENERATED/include" \
  -library "$TARGET_DIR/aarch64-apple-ios-sim/release/libarmada_core.a" -headers "$GENERATED/include" \
  -output "$GENERATED/ArmadaCore.xcframework" >/dev/null

echo "==> Xcode project"
python3 "$HERE/gen_project.py"

echo "==> App ($CONFIGURATION, Simulator)"
cd "$HERE"
# "Sign to Run Locally" (identity "-") needs no Apple account but still gives the app the
# entitlements the Simulator's Keychain checks; an unsigned build cannot save its credential.
xcodebuild -quiet -project Armada.xcodeproj -target Armada -configuration "$CONFIGURATION" \
  -sdk iphonesimulator ARCHS=arm64 ONLY_ACTIVE_ARCH=NO CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  SYMROOT="$HERE/build" OBJROOT="$HERE/build/obj"
echo "Built $HERE/build/$CONFIGURATION-iphonesimulator/Armada.app"

if [ "${1:-}" = "device" ]; then
  echo "==> App ($CONFIGURATION, device)"
  xcodebuild -quiet -project Armada.xcodeproj -target Armada -configuration "$CONFIGURATION" \
    -sdk iphoneos -allowProvisioningUpdates SYMROOT="$HERE/build" OBJROOT="$HERE/build/obj"
fi
