#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

APP_NAME="Velocitty"
EXEC_NAME="velocitty"
BUNDLE_ID="com.carlosxfelipe.velocitty"
APP_BUNDLE="${APP_NAME}.app"
MIN_MACOS="11.0"
CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"

BUILD_DMG=true
UNIVERSAL=false
TARGET_TRIPLE=""

usage() {
	cat <<EOF
Usage: ./build_mac.sh [options]

Options:
  --universal         Build universal binary (arm64 + x86_64) via lipo
  --target <triple>   Build for a specific Rust target triple
  --no-dmg            Only create ${APP_BUNDLE}, skip .dmg packaging
  -h, --help          Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
	case "$1" in
		--universal)
			UNIVERSAL=true
			shift
			;;
		--target)
			if [[ $# -lt 2 ]]; then
				echo "❌ Error: --target requires a Rust target triple" >&2
				exit 1
			fi
			TARGET_TRIPLE="$2"
			shift 2
			;;
		--no-dmg)
			BUILD_DMG=false
			shift
			;;
		-h|--help)
			usage
			exit 0
			;;
		*)
			echo "❌ Error: unknown option '$1'" >&2
			usage >&2
			exit 1
			;;
	esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
	echo "❌ Error: build_mac.sh must be run on macOS" >&2
	exit 1
fi

read_version() {
	local v
	v="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
	if [[ -z "$v" ]]; then
		echo "❌ Error: failed to read package version from Cargo.toml" >&2
		exit 1
	fi
	echo "$v"
}

rasterize_svg() {
	local svg_path="$1"
	local out_path="$2"
	local size="$3"

	if command -v rsvg-convert >/dev/null 2>&1; then
		rsvg-convert -w "$size" -h "$size" "$svg_path" -o "$out_path"
		return 0
	fi

	if command -v resvg >/dev/null 2>&1; then
		resvg -w "$size" -h "$size" "$svg_path" "$out_path"
		return 0
	fi

	if command -v qlmanage >/dev/null 2>&1; then
		local tmp_ql
		tmp_ql="$(mktemp -d)"
		qlmanage -t -s "$size" -o "$tmp_ql" "$svg_path" >/dev/null 2>&1
		local rendered="$tmp_ql/$(basename "$svg_path").png"
		if [[ -f "$rendered" ]]; then
			mv "$rendered" "$out_path"
			rm -rf "$tmp_ql"
			return 0
		fi
		rm -rf "$tmp_ql"
	fi

	return 1
}

generate_icns() {
	local svg_src="$1"
	local icns_dst="$2"

	if [[ ! -f "$svg_src" ]]; then
		echo "⚠️  Warning: $svg_src not found, skipping app icon generation"
		return 0
	fi

	if ! command -v iconutil >/dev/null 2>&1; then
		echo "⚠️  Warning: iconutil not found, skipping app icon generation"
		return 0
	fi

	local tmp_dir iconset_dir
	tmp_dir="$(mktemp -d)"
	iconset_dir="${tmp_dir}/app.iconset"
	mkdir -p "$iconset_dir"

	local entries=(
		"icon_16x16.png:16"
		"icon_16x16@2x.png:32"
		"icon_32x32.png:32"
		"icon_32x32@2x.png:64"
		"icon_128x128.png:128"
		"icon_128x128@2x.png:256"
		"icon_256x256.png:256"
		"icon_256x256@2x.png:512"
		"icon_512x512.png:512"
		"icon_512x512@2x.png:1024"
	)

	echo "🎨 Generating app.icns from $svg_src..."
	for entry in "${entries[@]}"; do
		local name="${entry%%:*}"
		local size="${entry##*:}"
		if ! rasterize_svg "$svg_src" "${iconset_dir}/${name}" "$size"; then
			rm -rf "$tmp_dir"
			echo "❌ Error: failed to rasterize SVG (install librsvg/rsvg-convert or resvg)" >&2
			exit 1
		fi
	done

	iconutil -c icns "$iconset_dir" -o "$icns_dst"
	rm -rf "$tmp_dir"
}

VERSION="$(read_version)"
CONTENTS_DIR="${APP_BUNDLE}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"

echo "🍎 Building macOS Application Bundle: ${APP_BUNDLE} (v${VERSION})"

rm -rf "$APP_BUNDLE"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

BIN_DST="${MACOS_DIR}/${EXEC_NAME}"

if [[ "$UNIVERSAL" == true ]]; then
	echo "🦀 Compiling universal Rust release binary (aarch64 + x86_64)..."
	cargo build --release --target aarch64-apple-darwin
	cargo build --release --target x86_64-apple-darwin
	lipo -create \
		"target/aarch64-apple-darwin/release/${EXEC_NAME}" \
		"target/x86_64-apple-darwin/release/${EXEC_NAME}" \
		-output "$BIN_DST"
	ARCH="universal"
elif [[ -n "$TARGET_TRIPLE" ]]; then
	echo "🦀 Compiling Rust release binary for ${TARGET_TRIPLE}..."
	cargo build --release --target "$TARGET_TRIPLE"
	cp "target/${TARGET_TRIPLE}/release/${EXEC_NAME}" "$BIN_DST"
	case "$TARGET_TRIPLE" in
		aarch64-apple-darwin) ARCH="arm64" ;;
		x86_64-apple-darwin) ARCH="x86_64" ;;
		*) ARCH="$TARGET_TRIPLE" ;;
	esac
else
	echo "🦀 Compiling Rust release binary..."
	cargo build --release
	cp "target/release/${EXEC_NAME}" "$BIN_DST"
	ARCH="$(uname -m)"
fi

chmod +x "$BIN_DST"

generate_icns "data/velocitty.svg" "${RESOURCES_DIR}/app.icns"

echo "📝 Writing Info.plist and PkgInfo..."
cat > "${CONTENTS_DIR}/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>${EXEC_NAME}</string>
    <key>CFBundleIconFile</key>
    <string>app.icns</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>${MIN_MACOS}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

printf 'APPL????' > "${CONTENTS_DIR}/PkgInfo"

if command -v codesign >/dev/null 2>&1; then
	echo "🔏 Applying codesign (${CODESIGN_IDENTITY})..."
	codesign --force --deep --sign "$CODESIGN_IDENTITY" "$APP_BUNDLE"
fi

echo "✅ Successfully generated: ${APP_BUNDLE}"

if [[ "$BUILD_DMG" == true ]]; then
	DMG_NAME="${APP_NAME}-${VERSION}-darwin-${ARCH}.dmg"
	rm -f "$DMG_NAME" "${DMG_NAME}.sha256"

	STAGING_DIR="$(mktemp -d)"
	trap 'rm -rf "$STAGING_DIR"' EXIT

	ditto "$APP_BUNDLE" "${STAGING_DIR}/${APP_BUNDLE}"
	ln -s /Applications "${STAGING_DIR}/Applications"

	echo "💿 Creating release disk image: ${DMG_NAME}"
	hdiutil create -volname "$APP_NAME" -srcfolder "$STAGING_DIR" -ov -format UDZO "$DMG_NAME" >/dev/null

	shasum -a 256 "$DMG_NAME" > "${DMG_NAME}.sha256"

	echo "✅ Successfully packaged: ${DMG_NAME}"
	echo "🔑 SHA-256: $(cut -d ' ' -f 1 "${DMG_NAME}.sha256")"
fi
