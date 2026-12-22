#!/usr/bin/env bash
set -euo pipefail
umask 022

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

APP_NAME="Velocitty"
EXEC_NAME="velocitty"
MAINTAINER="Carlos Felipe Araújo <carlosxfelipe@gmail.com>"
DIST_DIR="${ROOT_DIR}/dist"
APPSTREAM_ID="com.carlosxfelipe.velocitty"

BUILD_DEB=true
BUILD_RPM=true
BUILD_TAR=true
BUILD_APPIMAGE=true
LOCAL_INSTALL=false
TARGET_TRIPLE=""

CLEANUP_DIRS=()
cleanup() {
	for d in ${CLEANUP_DIRS[@]+"${CLEANUP_DIRS[@]}"}; do
		rm -rf "$d"
	done
}
trap cleanup EXIT

usage() {
	cat <<EOF
Usage: ./build_linux.sh [options]

Options:
  --target <triple>   Build for a specific Rust target triple
  --no-deb            Skip .deb package creation
  --no-rpm            Skip .rpm package creation
  --no-tar            Skip .tar.gz archive creation
  --no-appimage       Skip .AppImage package creation
  --install           Install into ~/.local (bin, desktop entry, icon)
  -h, --help          Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
	case "$1" in
	--target)
		if [[ $# -lt 2 ]]; then
			echo "❌ Error: --target requires a Rust target triple" >&2
			exit 1
		fi
		TARGET_TRIPLE="$2"
		shift 2
		;;
	--no-deb)
		BUILD_DEB=false
		shift
		;;
	--no-rpm)
		BUILD_RPM=false
		shift
		;;
	--no-tar)
		BUILD_TAR=false
		shift
		;;
	--no-appimage)
		BUILD_APPIMAGE=false
		shift
		;;
	--install)
		LOCAL_INSTALL=true
		shift
		;;
	-h | --help)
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

if [[ "$(uname -s)" != "Linux" ]]; then
	echo "❌ Error: build_linux.sh must be run on Linux" >&2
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

map_arch() {
	local raw="$1"
	case "$raw" in
	x86_64 | amd64)
		ARCH="x86_64"
		DEB_ARCH="amd64"
		RPM_ARCH="x86_64"
		APPIMAGE_ARCH="x86_64"
		;;
	aarch64 | arm64)
		ARCH="aarch64"
		DEB_ARCH="arm64"
		RPM_ARCH="aarch64"
		APPIMAGE_ARCH="aarch64"
		;;
	armv7l | armhf)
		ARCH="armv7"
		DEB_ARCH="armhf"
		RPM_ARCH="armv7hl"
		APPIMAGE_ARCH="armhf"
		;;
	i686 | i386)
		ARCH="i686"
		DEB_ARCH="i386"
		RPM_ARCH="i686"
		APPIMAGE_ARCH="i686"
		;;
	*)
		ARCH="$raw"
		DEB_ARCH="$raw"
		RPM_ARCH="$raw"
		APPIMAGE_ARCH="$raw"
		;;
	esac
}

ensure_appimagetool() {
	local arch="$1"
	if command -v appimagetool >/dev/null 2>&1; then
		command -v appimagetool
		return 0
	fi

	local cache_base="${XDG_CACHE_HOME:-${HOME}/.cache}"
	local tools_dir="${cache_base}/velocitty/tools"
	local tool_name="appimagetool-${arch}.AppImage"
	local tool_path="${tools_dir}/${tool_name}"

	if [[ -s "$tool_path" ]]; then
		chmod 0755 "$tool_path"
		echo "$tool_path"
		return 0
	fi

	local url="https://github.com/AppImage/appimagetool/releases/download/continuous/${tool_name}"
	local tmp_path="${tool_path}.tmp.$$"
	mkdir -p "$tools_dir"

	echo "⬇️  Downloading appimagetool for ${arch}..." >&2
	if command -v curl >/dev/null 2>&1; then
		if ! curl -fsSL "$url" -o "$tmp_path"; then
			rm -f "$tmp_path"
			return 1
		fi
	elif command -v wget >/dev/null 2>&1; then
		if ! wget -qO "$tmp_path" "$url"; then
			rm -f "$tmp_path"
			return 1
		fi
	else
		echo "⚠️  Warning: neither curl nor wget found to download appimagetool" >&2
		return 1
	fi

	if [[ ! -s "$tmp_path" ]]; then
		rm -f "$tmp_path"
		return 1
	fi

	chmod 0755 "$tmp_path"
	mv -f "$tmp_path" "$tool_path"
	echo "$tool_path"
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

	if command -v inkscape >/dev/null 2>&1; then
		inkscape "$svg_path" --export-type=png --export-filename="$out_path" -w "$size" -h "$size" >/dev/null 2>&1
		return 0
	fi

	if command -v magick >/dev/null 2>&1; then
		magick -background none "$svg_path" -resize "${size}x${size}" "$out_path"
		return 0
	fi

	if command -v convert >/dev/null 2>&1; then
		convert -background none "$svg_path" -resize "${size}x${size}" "$out_path"
		return 0
	fi

	if command -v python3 >/dev/null 2>&1; then
		if python3 - "$svg_path" "$out_path" "$size" <<'PY' 2>/dev/null; then
import sys
svg_path, out_path, size = sys.argv[1], sys.argv[2], int(sys.argv[3])
try:
    import cairo, gi
    gi.require_version("Rsvg", "2.0")
    from gi.repository import Rsvg
    handle = Rsvg.Handle.new_from_file(svg_path)
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    ctx = cairo.Context(surface)
    viewport = Rsvg.Rectangle()
    viewport.x = 0.0
    viewport.y = 0.0
    viewport.width = float(size)
    viewport.height = float(size)
    handle.render_document(ctx, viewport)
    surface.write_to_png(out_path)
    sys.exit(0)
except Exception:
    pass
try:
    import cairosvg
    cairosvg.svg2png(url=svg_path, write_to=out_path, output_width=size, output_height=size)
    sys.exit(0)
except Exception:
    sys.exit(1)
PY
			return 0
		fi
	fi

	return 1
}

write_desktop_entry() {
	local dst="$1"
	cat >"$dst" <<'EOF'
[Desktop Entry]
Name=Velocitty
Comment=Fast, intuitive terminal emulator in Rust & GPUI
Exec=velocitty
Icon=velocitty
Terminal=false
Type=Application
Categories=System;TerminalEmulator;
Keywords=terminal;shell;prompt;command;pty;
StartupWMClass=velocitty
EOF
	if command -v desktop-file-validate >/dev/null 2>&1; then
		desktop-file-validate "$dst"
	fi
}

VERSION="$(read_version)"

if [[ -n "$TARGET_TRIPLE" ]]; then
	echo "🦀 Compiling Rust release binary for ${TARGET_TRIPLE}..."
	cargo build --release --target "$TARGET_TRIPLE"
	BIN_SRC="target/${TARGET_TRIPLE}/release/${EXEC_NAME}"
	map_arch "${TARGET_TRIPLE%%-*}"
else
	echo "🦀 Compiling Rust release binary..."
	cargo build --release
	BIN_SRC="target/release/${EXEC_NAME}"
	map_arch "$(uname -m)"
fi

if [[ ! -f "$BIN_SRC" ]]; then
	echo "❌ Error: compiled binary not found at $BIN_SRC" >&2
	exit 1
fi

BUNDLE_NAME="${APP_NAME}-${VERSION}-linux-${ARCH}"
BUNDLE_DIR="${DIST_DIR}/${BUNDLE_NAME}"
mkdir -p "$DIST_DIR"
rm -rf "$BUNDLE_DIR"
mkdir -p \
	"${BUNDLE_DIR}/bin" \
	"${BUNDLE_DIR}/share/applications" \
	"${BUNDLE_DIR}/share/icons/hicolor/scalable/apps"

echo "🐧 Staging Linux package: ${BUNDLE_NAME} (v${VERSION})"
cp "$BIN_SRC" "${BUNDLE_DIR}/bin/${EXEC_NAME}"
chmod 755 "${BUNDLE_DIR}/bin/${EXEC_NAME}"

if command -v strip >/dev/null 2>&1 && [[ -z "$TARGET_TRIPLE" ]]; then
	strip --strip-unneeded "${BUNDLE_DIR}/bin/${EXEC_NAME}" 2>/dev/null || true
fi

write_desktop_entry "${BUNDLE_DIR}/share/applications/${EXEC_NAME}.desktop"

if [[ -f "data/${APPSTREAM_ID}.appdata.xml" ]]; then
	mkdir -p "${BUNDLE_DIR}/share/metainfo"
	cp "data/${APPSTREAM_ID}.appdata.xml" "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml"
	if command -v appstreamcli >/dev/null 2>&1; then
		appstreamcli validate --no-net --pedantic "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml" >/dev/null
	fi
fi

if [[ -f "data/velocitty.svg" ]]; then
	cp "data/velocitty.svg" "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg"
	for size in 128 256; do
		icon_dir="${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps"
		mkdir -p "$icon_dir"
		if ! rasterize_svg "data/velocitty.svg" "${icon_dir}/${EXEC_NAME}.png" "$size"; then
			rmdir "$icon_dir" 2>/dev/null || true
			rmdir "$(dirname "$icon_dir")" 2>/dev/null || true
		fi
	done
fi

if [[ -f "LICENSES/GPL-3.0-or-later.txt" ]]; then
	cp "LICENSES/GPL-3.0-or-later.txt" "${BUNDLE_DIR}/LICENSE"
fi

cat >"${BUNDLE_DIR}/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
umask 022

PREFIX="${PREFIX:-$HOME/.local}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

install -Dm755 "${SCRIPT_DIR}/bin/velocitty" "${PREFIX}/bin/velocitty"
install -Dm644 "${SCRIPT_DIR}/share/applications/velocitty.desktop" "${PREFIX}/share/applications/velocitty.desktop"
if [[ -f "${SCRIPT_DIR}/share/metainfo/com.carlosxfelipe.velocitty.appdata.xml" ]]; then
	install -Dm644 "${SCRIPT_DIR}/share/metainfo/com.carlosxfelipe.velocitty.appdata.xml" "${PREFIX}/share/metainfo/com.carlosxfelipe.velocitty.appdata.xml"
fi
install -Dm644 "${SCRIPT_DIR}/share/icons/hicolor/scalable/apps/velocitty.svg" "${PREFIX}/share/icons/hicolor/scalable/apps/velocitty.svg"

for size in 128 256; do
	png="${SCRIPT_DIR}/share/icons/hicolor/${size}x${size}/apps/velocitty.png"
	if [[ -f "$png" ]]; then
		install -Dm644 "$png" "${PREFIX}/share/icons/hicolor/${size}x${size}/apps/velocitty.png"
	fi
done

if command -v update-desktop-database >/dev/null 2>&1; then
	update-desktop-database "${PREFIX}/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
	gtk-update-icon-cache -f -t "${PREFIX}/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "✅ Installed Velocitty to ${PREFIX}"
EOF
chmod 755 "${BUNDLE_DIR}/install.sh"

cat >"${BUNDLE_DIR}/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
umask 022

PREFIX="${PREFIX:-$HOME/.local}"

rm -f "${PREFIX}/bin/velocitty"
rm -f "${PREFIX}/share/applications/velocitty.desktop"
rm -f "${PREFIX}/share/metainfo/com.carlosxfelipe.velocitty.appdata.xml"
rm -f "${PREFIX}/share/icons/hicolor/scalable/apps/velocitty.svg"
rm -f "${PREFIX}/share/icons/hicolor/128x128/apps/velocitty.png"
rm -f "${PREFIX}/share/icons/hicolor/256x256/apps/velocitty.png"

if command -v update-desktop-database >/dev/null 2>&1; then
	update-desktop-database "${PREFIX}/share/applications" >/dev/null 2>&1 || true
fi

echo "✅ Uninstalled Velocitty from ${PREFIX}"
EOF
chmod 755 "${BUNDLE_DIR}/uninstall.sh"

echo "✅ Successfully staged: dist/${BUNDLE_NAME}"

if [[ "$BUILD_TAR" == true ]]; then
	TAR_NAME="${BUNDLE_NAME}.tar.gz"
	rm -f "${DIST_DIR}/${TAR_NAME}"
	echo "📦 Creating tarball: dist/${TAR_NAME}"
	tar -C "$DIST_DIR" -czf "${DIST_DIR}/${TAR_NAME}" "$BUNDLE_NAME"
	echo "✅ Successfully packaged: dist/${TAR_NAME}"
fi

if [[ "$BUILD_DEB" == true ]]; then
	if command -v dpkg-deb >/dev/null 2>&1; then
		DEB_NAME="${EXEC_NAME}_${VERSION}_${DEB_ARCH}.deb"
		DEB_STAGING="$(mktemp -d)"
		CLEANUP_DIRS+=("$DEB_STAGING")

		mkdir -p "${DEB_STAGING}/DEBIAN" "${DEB_STAGING}/usr"
		chmod 0755 "$DEB_STAGING" "${DEB_STAGING}/DEBIAN" "${DEB_STAGING}/usr"
		cp -a "${BUNDLE_DIR}/bin" "${DEB_STAGING}/usr/"
		cp -a "${BUNDLE_DIR}/share" "${DEB_STAGING}/usr/"

		INSTALLED_KB="$(du -sk "${DEB_STAGING}/usr" | awk '{print $1}')"
		cat >"${DEB_STAGING}/DEBIAN/control" <<EOF
Package: ${EXEC_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: ${MAINTAINER}
Depends: libc6, libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0
Recommends: libwayland-client0, libvulkan1
Provides: x-terminal-emulator
Description: Fast, intuitive terminal emulator in Rust & GPUI
 Inspired by Linux Mint's Velocitty, rewritten from scratch in Rust
 using GPUI, alacritty_terminal, and portable-pty.
EOF

		chmod 0644 "${DEB_STAGING}/DEBIAN/control"

		echo "📦 Creating Debian package: dist/${DEB_NAME}"
		dpkg-deb --build --root-owner-group "$DEB_STAGING" "${DIST_DIR}/${DEB_NAME}" >/dev/null
		echo "✅ Successfully packaged: dist/${DEB_NAME}"
	else
		echo "⚠️  Warning: dpkg-deb not found, skipping .deb package"
	fi
fi

if [[ "$BUILD_RPM" == true ]]; then
	if command -v rpmbuild >/dev/null 2>&1; then
		RPM_NAME="${EXEC_NAME}-${VERSION}-1.${RPM_ARCH}.rpm"
		RPM_TOPDIR="$(mktemp -d)"
		CLEANUP_DIRS+=("$RPM_TOPDIR")
		mkdir -p \
			"${RPM_TOPDIR}/BUILD" \
			"${RPM_TOPDIR}/BUILDROOT" \
			"${RPM_TOPDIR}/RPMS" \
			"${RPM_TOPDIR}/SOURCES" \
			"${RPM_TOPDIR}/SPECS" \
			"${RPM_TOPDIR}/SRPMS" \
			"${RPM_TOPDIR}/tmp" \
			"${RPM_TOPDIR}/rpmdb"

		RPM_SPEC="${RPM_TOPDIR}/SPECS/${EXEC_NAME}.spec"
		if [[ -n "$TARGET_TRIPLE" ]]; then
			RPM_AUTOREQ="no"
			RPM_REQUIRES="Requires: glibc, libgcc, libxcb, libxkbcommon, libxkbcommon-x11"
		else
			RPM_AUTOREQ="yes"
			RPM_REQUIRES="# Shared library requirements detected automatically by RPM"
		fi

		{
			cat <<EOF
%global debug_package %{nil}
%define _build_id_links none

Name:           ${EXEC_NAME}
Version:        ${VERSION}
Release:        1
Summary:        Fast, intuitive terminal emulator in Rust & GPUI
License:        GPL-3.0-or-later
URL:            https://github.com/carlosxfelipe/velocitty
BuildArch:      ${RPM_ARCH}
AutoReq:        ${RPM_AUTOREQ}
${RPM_REQUIRES}
Recommends:     libwayland-client, vulkan-loader

%description
Fast, intuitive terminal emulator inspired by Linux Mint's Velocitty,
rewritten from scratch in Rust using GPUI, alacritty_terminal, and portable-pty.

%install
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/scalable/apps
install -m 0755 "${BUNDLE_DIR}/bin/${EXEC_NAME}" "%{buildroot}/usr/bin/${EXEC_NAME}"
install -m 0644 "${BUNDLE_DIR}/share/applications/${EXEC_NAME}.desktop" "%{buildroot}/usr/share/applications/${EXEC_NAME}.desktop"
install -m 0644 "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg" "%{buildroot}/usr/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg"
EOF
			if [[ -f "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml" ]]; then
				echo "mkdir -p %{buildroot}/usr/share/metainfo"
				echo "install -m 0644 \"${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml\" \"%{buildroot}/usr/share/metainfo/${APPSTREAM_ID}.appdata.xml\""
			fi
			for size in 128 256; do
				if [[ -f "${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png" ]]; then
					echo "mkdir -p %{buildroot}/usr/share/icons/hicolor/${size}x${size}/apps"
					echo "install -m 0644 \"${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png\" \"%{buildroot}/usr/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png\""
				fi
			done
			if [[ -f "${BUNDLE_DIR}/LICENSE" ]]; then
				echo "mkdir -p %{buildroot}/usr/share/licenses/%{name}"
				echo "install -m 0644 \"${BUNDLE_DIR}/LICENSE\" \"%{buildroot}/usr/share/licenses/%{name}/LICENSE\""
			fi

			cat <<EOF

%files
%attr(0755, root, root) /usr/bin/${EXEC_NAME}
%attr(0644, root, root) /usr/share/applications/${EXEC_NAME}.desktop
%attr(0644, root, root) /usr/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg
EOF
			if [[ -f "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml" ]]; then
				echo "%attr(0644, root, root) /usr/share/metainfo/${APPSTREAM_ID}.appdata.xml"
			fi
			for size in 128 256; do
				if [[ -f "${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png" ]]; then
					echo "%attr(0644, root, root) /usr/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png"
				fi
			done
			if [[ -f "${BUNDLE_DIR}/LICENSE" ]]; then
				echo "%dir /usr/share/licenses/%{name}"
				echo "%attr(0644, root, root) /usr/share/licenses/%{name}/LICENSE"
			fi
		} >"$RPM_SPEC"

		echo "📦 Creating Fedora/RPM package: dist/${RPM_NAME}"
		rpmbuild -bb \
			--define "_topdir ${RPM_TOPDIR}" \
			--define "_tmppath ${RPM_TOPDIR}/tmp" \
			--define "_dbpath ${RPM_TOPDIR}/rpmdb" \
			--define "_buildrootdir ${RPM_TOPDIR}/BUILDROOT" \
			--target "${RPM_ARCH}" \
			"$RPM_SPEC" >/dev/null

		BUILT_RPM="$(find "${RPM_TOPDIR}/RPMS" -name "*.rpm" -type f | head -n 1)"
		if [[ -z "$BUILT_RPM" || ! -f "$BUILT_RPM" ]]; then
			echo "❌ Error: failed to locate built .rpm package" >&2
			exit 1
		fi
		cp "$BUILT_RPM" "${DIST_DIR}/${RPM_NAME}"
		echo "✅ Successfully packaged: dist/${RPM_NAME}"
	else
		echo "⚠️  Warning: rpmbuild not found, skipping .rpm package"
	fi
fi

if [[ "$BUILD_APPIMAGE" == true ]]; then
	if [[ -z "$APPIMAGE_ARCH" ]] || ! [[ "$APPIMAGE_ARCH" =~ ^(x86_64|aarch64|armhf|i686)$ ]]; then
		echo "⚠️  Warning: unsupported architecture '${ARCH}' for AppImage, skipping AppImage"
	elif APPIMAGETOOL_BIN="$(ensure_appimagetool "$APPIMAGE_ARCH")"; then
		APPIMAGE_NAME="${APP_NAME}-${VERSION}-linux-${APPIMAGE_ARCH}.AppImage"
		APPDIR_PARENT="$(mktemp -d)"
		CLEANUP_DIRS+=("$APPDIR_PARENT")
		APPDIR="${APPDIR_PARENT}/${APP_NAME}.AppDir"

		mkdir -p \
			"${APPDIR}/usr/bin" \
			"${APPDIR}/usr/share/applications" \
			"${APPDIR}/usr/share/icons/hicolor/scalable/apps"

		cp "${BUNDLE_DIR}/bin/${EXEC_NAME}" "${APPDIR}/usr/bin/${EXEC_NAME}"
		chmod 0755 "${APPDIR}/usr/bin/${EXEC_NAME}"

		cp "${BUNDLE_DIR}/share/applications/${EXEC_NAME}.desktop" "${APPDIR}/${EXEC_NAME}.desktop"
		cp "${BUNDLE_DIR}/share/applications/${EXEC_NAME}.desktop" "${APPDIR}/usr/share/applications/${EXEC_NAME}.desktop"

		if [[ -f "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml" ]]; then
			mkdir -p "${APPDIR}/usr/share/metainfo"
			cp "${BUNDLE_DIR}/share/metainfo/${APPSTREAM_ID}.appdata.xml" "${APPDIR}/usr/share/metainfo/${APPSTREAM_ID}.appdata.xml"
		fi

		if [[ -f "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg" ]]; then
			cp "${BUNDLE_DIR}/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg" "${APPDIR}/usr/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg"
		fi
		for size in 128 256; do
			png_src="${BUNDLE_DIR}/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png"
			if [[ -f "$png_src" ]]; then
				mkdir -p "${APPDIR}/usr/share/icons/hicolor/${size}x${size}/apps"
				cp "$png_src" "${APPDIR}/usr/share/icons/hicolor/${size}x${size}/apps/${EXEC_NAME}.png"
			fi
		done
		if [[ -f "${APPDIR}/usr/share/icons/hicolor/256x256/apps/${EXEC_NAME}.png" ]]; then
			cp "${APPDIR}/usr/share/icons/hicolor/256x256/apps/${EXEC_NAME}.png" "${APPDIR}/${EXEC_NAME}.png"
			cp "${APPDIR}/usr/share/icons/hicolor/256x256/apps/${EXEC_NAME}.png" "${APPDIR}/.DirIcon"
		else
			echo "⚠️  Warning: 256x256 PNG icon missing; AppImage .DirIcon will not be created (install rsvg-convert, resvg, inkscape, imagemagick, or python3-gi + librsvg2)" >&2
			if [[ -f "${APPDIR}/usr/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg" ]]; then
				cp "${APPDIR}/usr/share/icons/hicolor/scalable/apps/${EXEC_NAME}.svg" "${APPDIR}/${EXEC_NAME}.svg"
			fi
		fi

		if [[ -f "${BUNDLE_DIR}/LICENSE" ]]; then
			mkdir -p "${APPDIR}/usr/share/licenses/${EXEC_NAME}"
			cp "${BUNDLE_DIR}/LICENSE" "${APPDIR}/usr/share/licenses/${EXEC_NAME}/LICENSE"
		fi

		cat >"${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
SELF=$(readlink -f "$0")
HERE=${SELF%/*}
export PATH="${HERE}/usr/bin:${PATH}"
export LD_LIBRARY_PATH="${HERE}/usr/lib:${LD_LIBRARY_PATH:-}"
exec "${HERE}/usr/bin/velocitty" "$@"
EOF
		chmod 0755 "${APPDIR}/AppRun"

		rm -f "${DIST_DIR}/${APPIMAGE_NAME}"
		echo "📦 Creating AppImage: dist/${APPIMAGE_NAME}"
		ARCH="$APPIMAGE_ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL_BIN" -n "$APPDIR" "${DIST_DIR}/${APPIMAGE_NAME}"
		chmod 0755 "${DIST_DIR}/${APPIMAGE_NAME}"
		echo "✅ Successfully packaged: dist/${APPIMAGE_NAME}"
	else
		echo "⚠️  Warning: appimagetool unavailable, skipping AppImage package"
	fi
fi

if [[ "$LOCAL_INSTALL" == true ]]; then
	PREFIX="${HOME}/.local" "${BUNDLE_DIR}/install.sh"
fi
