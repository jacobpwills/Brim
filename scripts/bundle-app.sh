#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Brim.app"
DIST_DIR="$ROOT_DIR/dist"
APP_DIR="$DIST_DIR/$APP_NAME"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

echo "Building release binary..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"

rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$ROOT_DIR/target/release/brim" "$MACOS_DIR/brim"
chmod +x "$MACOS_DIR/brim"

# Generate crisp vector macOS AppIcon.icns matching the in-app Brim logo.
ICON_TMP="$(mktemp -d)"
trap 'rm -rf "$ICON_TMP"' EXIT
ICONSET_DIR="$ICON_TMP/AppIcon.iconset"
mkdir -p "$ICONSET_DIR"

if command -v swift >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    swift - "$ICON_TMP/icon_1024.png" <<'SWIFT'
import AppKit

let outPath = CommandLine.arguments[1]
let size: CGFloat = 1024
let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(size),
    pixelsHigh: Int(size),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .calibratedRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
)!

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

let margin: CGFloat = 88
let box = NSRect(x: margin, y: margin, width: size - margin * 2, height: size - margin * 2)
let radius = box.width * 0.225
let squircle = NSBezierPath(roundedRect: box, xRadius: radius, yRadius: radius)

let top = NSColor(srgbRed: 0.16, green: 0.18, blue: 0.25, alpha: 1.0)
let bot = NSColor(srgbRed: 0.08, green: 0.09, blue: 0.13, alpha: 1.0)
NSGradient(starting: top, ending: bot)?.draw(in: squircle, angle: 270)

NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.18).setStroke()
squircle.lineWidth = 6
squircle.stroke()

let padX = box.minX + box.width * 0.20
let barW = box.width * 0.60
let barH = box.height * 0.12
let barR = barH * 0.5

// Bottom bar (blue)
let b1 = NSRect(x: padX, y: box.minY + box.height * 0.22, width: barW, height: barH)
NSColor(srgbRed: 0.32, green: 0.66, blue: 1.0, alpha: 1.0).setFill()
NSBezierPath(roundedRect: b1, xRadius: barR, yRadius: barR).fill()

// Middle bar (cyan-teal)
let b2 = NSRect(x: padX, y: box.minY + box.height * 0.44, width: barW * 0.78, height: barH)
NSColor(srgbRed: 0.35, green: 0.88, blue: 0.80, alpha: 0.96).setFill()
NSBezierPath(roundedRect: b2, xRadius: barR, yRadius: barR).fill()

// Top headroom bar (translucent) + glowing green indicator dot
let b3 = NSRect(x: padX, y: box.minY + box.height * 0.66, width: barW * 0.55, height: barH)
NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.28).setFill()
NSBezierPath(roundedRect: b3, xRadius: barR, yRadius: barR).fill()

let dotD = box.height * 0.155
let dotX = box.maxX - box.width * 0.20 - dotD
let dotY = box.minY + box.height * 0.66 - (dotD - barH) * 0.5
NSColor(srgbRed: 0.19, green: 0.84, blue: 0.36, alpha: 0.28).setFill()
NSBezierPath(ovalIn: NSRect(x: dotX - 18, y: dotY - 18, width: dotD + 36, height: dotD + 36)).fill()
NSColor(srgbRed: 0.19, green: 0.84, blue: 0.36, alpha: 1.0).setFill()
NSBezierPath(ovalIn: NSRect(x: dotX, y: dotY, width: dotD, height: dotD)).fill()

NSGraphicsContext.restoreGraphicsState()

let png = rep.representation(using: .png, properties: [:])!
try png.write(to: URL(fileURLWithPath: outPath))
SWIFT

    for sz in 16 32 128 256 512; do
        sips -z "$sz" "$sz" "$ICON_TMP/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
        sz2=$((sz * 2))
        sips -z "$sz2" "$sz2" "$ICON_TMP/icon_1024.png" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns"
fi

cat > "$CONTENTS_DIR/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>brim</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.brim.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Brim</string>
    <key>CFBundleDisplayName</key>
    <string>Brim</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_DIR" >/dev/null 2>&1 || true
fi

echo "Created $APP_DIR"

if [[ "${1:-}" == "--install" ]]; then
    rm -rf "/Applications/$APP_NAME"
    cp -R "$APP_DIR" "/Applications/$APP_NAME"
    echo "Installed to /Applications/$APP_NAME"
fi
