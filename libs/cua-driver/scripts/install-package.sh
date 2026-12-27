#!/bin/bash
set -euo pipefail

version="${CUA_DRIVER_PACKAGE_VERSION:-@VERSION@}"
requirement='identifier "com.trycua.driver.local" and certificate leaf = H"3815f5a0dc5cd4d67ee25b10525d03ebf63babda"'
zip="cua-driver-$version-macos-arm64.zip"
url="https://git.lab.cstech.dev/api/packages/tooling/generic/cua-driver/$version/$zip"
app="/Applications/CuaDriverLocal.app"
home_dir="$HOME/.cua-driver-local"
link="$HOME/.local/bin/cua-driver-local"
label="com.trycua.cua-driver-local"
plist="$HOME/Library/LaunchAgents/$label.plist"

die() { echo "error: $*" >&2; exit 1; }
[[ "$version" =~ ^[0-9]+(\.[0-9]+){2,3}$ ]] || die "invalid version: $version"
[ "$(uname -s)" = Darwin ] || die "this build is for macOS"
[ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ] || die "this build needs Apple Silicon"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || die "this build needs macOS 13 or later"
[ "$(id -u)" -ne 0 ] || die "do not run this with sudo"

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
