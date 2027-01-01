#!/usr/bin/env bash
# 将 release 二进制打包为 .app、.dmg 与 .zip。
# 用法：packaging/macos/bundle.sh <二进制路径> <版本号> <输出目录>
set -euo pipefail

BINARY="${1:?需要二进制路径}"
VERSION="${2:-0.1.0}"
OUTPUT_DIR="${3:-dist}"
APP_NAME="rust-obsidian"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ARCH="$(uname -m)"

mkdir -p "$OUTPUT_DIR"
APP_DIR="$OUTPUT_DIR/$APP_NAME.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
cp "$BINARY" "$APP_DIR/Contents/MacOS/$APP_NAME"
chmod +x "$APP_DIR/Contents/MacOS/$APP_NAME"
sed "s/__VERSION__/$VERSION/g" "$SCRIPT_DIR/Info.plist" > "$APP_DIR/Contents/Info.plist"

if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_DIR"
fi

ZIP_NAME="$APP_NAME-$VERSION-macos-$ARCH.zip"
ditto -c -k --keepParent "$APP_DIR" "$OUTPUT_DIR/$ZIP_NAME"

DMG_NAME="$APP_NAME-$VERSION-macos-$ARCH.dmg"
STAGE_DIR="$(mktemp -d)"
cp -R "$APP_DIR" "$STAGE_DIR/"
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE_DIR" -ov -format UDZO "$OUTPUT_DIR/$DMG_NAME"
rm -rf "$STAGE_DIR"

echo "已生成："
ls -lh "$OUTPUT_DIR/$DMG_NAME" "$OUTPUT_DIR/$ZIP_NAME"
