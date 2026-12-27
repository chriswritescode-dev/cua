#!/bin/bash
set -euo pipefail

registry="https://git.lab.cstech.dev"
requirement='identifier "com.trycua.driver.local" and certificate leaf = H"3815f5a0dc5cd4d67ee25b10525d03ebf63babda"'
app="/Applications/CuaDriverLocal.app"
home_dir="$HOME/.cua-driver-local"
link="$HOME/.local/bin/cua-driver-local"
label="com.trycua.cua-driver-local"
plist="$HOME/Library/LaunchAgents/$label.plist"

die() { echo "error: $*" >&2; exit 1; }
check=0
case "${1:-}" in
    "") ;;
    --check) check=1 ;;
    *) die "usage: install-package.sh [--check]" ;;
esac
[ "$(uname -s)" = Darwin ] || die "this build is for macOS"
[ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ] || die "this build needs Apple Silicon"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || die "this build needs macOS 13 or later"
[ "$(id -u)" -ne 0 ] || die "do not run this with sudo"

page="$(curl -qfsSL --proto '=https' --connect-timeout 10 --max-time 30 -o /dev/null -w '%{url_effective}' "$registry/tooling/-/packages/generic/cua-driver")" \
    || die "could not reach $registry"
version="${page##*/}"
[[ "$version" =~ ^[0-9]+(\.[0-9]+){2,3}$ ]] || die "invalid version: $version"
installed="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist" 2>/dev/null || echo none)"
if [ "$installed" != none ] && [ "$(printf '%s\n' "$installed" "$version" | sort -V | tail -1)" = "$installed" ]; then
    echo "Cua Driver $installed is up to date (latest published: $version)"
    exit 0
fi
if [ "$check" = 1 ]; then
    echo "Cua Driver $version is available (installed: $installed)"
    echo "Install it with: cua-driver-local update --apply"
    exit 0
fi
zip="cua-driver-$version-macos-arm64.zip"
url="$registry/api/packages/tooling/generic/cua-driver/$version/$zip"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "Downloading Cua Driver $version"
curl -qfsSL --proto '=https' --connect-timeout 10 -o "$tmp/$zip" "$url"
ditto -x -k "$tmp/$zip" "$tmp"
new="$tmp/CuaDriverLocal.app"
codesign --verify --deep --strict -R="$requirement" "$new" || die "signature check failed"

unset DO_NOT_TRACK CUA_TELEMETRY CUA_TELEMETRY_ENABLED CUA_DRIVER_RS_TELEMETRY_ENABLED CUA_HOME
config="$HOME/.cua/config.toml"
mkdir -p "$HOME/.cua"
if ! grep -qs '^[[:space:]]*\[telemetry\]' "$config"; then
    printf '\n[telemetry]\nenabled = "off"\n' >>"$config"
fi
"$new/Contents/MacOS/cua-driver-local" --version >/dev/null || die "the downloaded driver does not run"
telemetry="$("$new/Contents/MacOS/cua-driver-local" telemetry status)"
[[ "$telemetry" == *"disabled (source: shared_config)"* ]] || die "telemetry is not turned off in $config"

mkdir -p "$home_dir" "$HOME/.local/bin" "$HOME/Library/LaunchAgents"
backup="$tmp/previous.app"
[ ! -d "$app" ] || mv "$app" "$backup"
if ! ditto "$new" "$app"; then
    rm -rf "$app"
    [ ! -d "$backup" ] || mv "$backup" "$app"
    die "could not install $app"
fi
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" >/dev/null 2>&1 || true
ln -sfn "$app/Contents/MacOS/cua-driver-local" "$link"

launchctl unload "$plist" 2>/dev/null || true
pkill -f "^($link|$app/Contents/MacOS/cua-driver-local) (serve|mcp)([[:space:]]|\$)" 2>/dev/null || true
cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array>
    <string>$link</string>
    <string>serve</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>$home_dir/serve.out.log</string>
  <key>StandardErrorPath</key><string>$home_dir/serve.err.log</string>
</dict>
</plist>
EOF
launchctl load "$plist"

echo "Installed Cua Driver $version"
echo "Restart open agent sessions so they reconnect."
echo "On a new Mac, approve Accessibility and Screen Recording: $link permissions grant"
echo "MCP command for your agent config: $link mcp"
