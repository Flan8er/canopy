#!/bin/sh
# Builds Canopy for the platform it runs on, in target/release/:
#
#   macOS   Canopy.app: release build, icon, Info.plist, ad-hoc code signature
#   Linux   canopy-<version>-linux-<arch>.tar.gz: the binary, a .desktop entry, icons at every
#           size, an install script, and a SHA-256 checksum beside it
#
#   scripts/bundle.sh            build for this platform
#   scripts/bundle.sh --icon     (macOS) also redraw the icon from tools/icon/make_icon.swift
#
# Windows isn't covered: GPUI supports it, but it has to be built on Windows.
#
# macOS's ad-hoc signature lets the app run on this Mac. To give it to others, sign it with a
# Developer ID and notarize it. Linux has no equivalent: publish the checksum with the archive.
# Adapted from containerize's bundle script.
set -eu
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

mac() {
    if [ "${1:-}" = "--icon" ] || [ ! -f assets/Canopy.icns ]; then
        work="$(mktemp -d)"
        swift tools/icon/make_icon.swift "$work/Canopy.iconset" assets/icon-1024.png
        iconutil -c icns "$work/Canopy.iconset" -o assets/Canopy.icns
        rm -rf "$work"
    fi
    cargo build --release -p canopy
    app="target/release/Canopy.app"
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp target/release/canopy "$app/Contents/MacOS/canopy"
    cp assets/Canopy.icns "$app/Contents/Resources/Canopy.icns"
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Canopy</string>
    <key>CFBundleDisplayName</key><string>Canopy</string>
    <key>CFBundleIdentifier</key><string>local.canopy.Canopy</string>
    <key>CFBundleExecutable</key><string>canopy</string>
    <key>CFBundleIconFile</key><string>Canopy</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    echo "Built $app ($version), signed ad hoc"
    echo "Open it with:  open $app   (or drag it into /Applications)"
}

linux() {
    command -v convert >/dev/null || { echo "needs ImageMagick (convert) for the icons" >&2; exit 1; }
    cargo build --release -p canopy
    # The dev container builds into CARGO_TARGET_DIR; elsewhere it's target/.
    built="${CARGO_TARGET_DIR:-target}/release/canopy"
    arch="$(uname -m)"
    name="canopy-$version-linux-$arch"
    out="target/release"
    stage="$(mktemp -d)/$name"
    mkdir -p "$stage/bin" "$stage/share/applications" "$out"
    cp "$built" "$stage/bin/canopy"
    strip "$stage/bin/canopy" 2>/dev/null || true
    for size in 16 32 48 64 128 256 512; do
        dir="$stage/share/icons/hicolor/${size}x${size}/apps"
        mkdir -p "$dir"
        convert assets/icon-1024.png -resize "${size}x${size}" "$dir/canopy.png"
    done
    cat > "$stage/share/applications/canopy.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Canopy
Comment=Every git repository under one folder, and what needs attention in each
Exec=canopy
Icon=canopy
Categories=Development;RevisionControl;
Terminal=false
DESKTOP
    cat > "$stage/install.sh" <<'INSTALL'
#!/bin/sh
# Installs Canopy for this user (~/.local), or system-wide with PREFIX=/usr/local (and sudo).
set -eu
prefix="${PREFIX:-$HOME/.local}"
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$prefix/bin" "$prefix/share"
cp "$here/bin/canopy" "$prefix/bin/canopy"
cp -R "$here/share/." "$prefix/share/"
command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/share/applications" 2>/dev/null || true
echo "Installed to $prefix (make sure $prefix/bin is on your PATH)"
INSTALL
    chmod +x "$stage/install.sh"
    cp LICENSE* README.md "$stage/" 2>/dev/null || true
    tar -C "$(dirname "$stage")" -czf "$out/$name.tar.gz" "$name"
    (cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
    rm -rf "$(dirname "$stage")"
    echo "Built $out/$name.tar.gz ($version)"
    echo "Checksum:  $out/$name.tar.gz.sha256"
    echo "Install:   tar -xzf $name.tar.gz && $name/install.sh"
}

case "$(uname)" in
    Darwin) mac "${1:-}" ;;
    Linux) linux ;;
    *) echo "scripts/bundle.sh builds on macOS or Linux; build Windows on Windows" >&2; exit 1 ;;
esac
