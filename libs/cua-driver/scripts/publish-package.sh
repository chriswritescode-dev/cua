#!/bin/bash
set -euo pipefail

registry="https://git.lab.cstech.dev"
package="tooling/generic/cua-driver"
dry_run=0
case "${1:-}" in
    "") ;;
    --dry-run) dry_run=1 ;;
    *) echo "usage: publish-package.sh [--dry-run]" >&2; exit 2 ;;
esac

die() { echo "error: $*" >&2; exit 1; }
[ "$(uname -sm)" = "Darwin arm64" ] || die "publish from an Apple Silicon Mac"
scripts="$(cd "$(dirname "$0")" && pwd)"
rust="$scripts/../rust"
[ -z "$(git -C "$scripts" status --porcelain)" ] || die "commit your changes first"
sha="$(git -C "$scripts" rev-parse HEAD)"

base="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\([0-9.]*\)".*/\1/p' "$rust/Cargo.toml")"
[[ "$base" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "could not read the driver version"
page="$(curl -qfsSL --proto '=https' --connect-timeout 10 -o /dev/null -w '%{url_effective}' "$registry/tooling/-/packages/generic/cua-driver")"
latest="${page##*/}"
case "$latest" in
    "$base") version="$base.1" ;;
    "$base".*) version="$base.$((${latest##*.} + 1))" ;;
    *)
        [ "$(printf '%s\n' "$latest" "$base" | sort -V | tail -1)" = "$base" ] \
            || die "published version $latest is newer than $base"
        version="$base"
        ;;
esac
echo "Building Cua Driver $version from $sha"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
target="${CARGO_TARGET_DIR:-$rust/target}"
(
    cd "$rust"
    CARGO_TARGET_DIR="$target" CUA_DRIVER_SOURCE_SHA="$sha" CUA_DRIVER_PACKAGE_VERSION="$version" \
        cargo build --release --locked -p cua-driver -p cursor-theme-cli
)

app="$tmp/CuaDriverLocal.app"
ditto "$rust/scripts/CuaDriverBundle" "$app"
mkdir -p "$app/Contents/MacOS"
rm -f "$app/Contents/MacOS/.gitkeep"
cp "$target/release/cua-driver" "$app/Contents/MacOS/cua-driver-local"
cp "$target/release/cua-cursor-theme" "$app/Contents/MacOS/cua-cursor-theme"
info="$app/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$version" "$info"
plutil -replace CFBundleVersion -string "$version" "$info"
plutil -replace CFBundleExecutable -string cua-driver-local "$info"
plutil -replace CFBundleIdentifier -string com.trycua.driver.local "$info"
plutil -replace CFBundleName -string "Cua Driver Local" "$info"
plutil -replace CFBundleDisplayName -string "Cua Driver Local" "$info"

OS=Darwin RED="" GREEN="" YELLOW="" NORMAL="" CUA_DRIVER_REQUIRE_STABLE_SIGNING=1
export OS RED GREEN YELLOW NORMAL CUA_DRIVER_REQUIRE_STABLE_SIGNING
# shellcheck source=_local-signing.sh
. "$scripts/_local-signing.sh"
sign_staged_local_app "$app" /Applications/CuaDriverLocal.app >/dev/null
requirement="$(sed -n "s/^requirement='\(.*\)'$/\1/p" "$scripts/install-package.sh")"
[ -n "$requirement" ] || die "install-package.sh has no signing requirement"
codesign --verify --deep --strict -R="$requirement" "$app" \
    || die "this Mac does not have the certificate install-package.sh expects"
[ "$("$app/Contents/MacOS/cua-driver-local" --version)" = "cua-driver $base" ] || die "the built driver does not run"

zip="cua-driver-$version-macos-arm64.zip"
ditto -c -k --norsrc --noextattr --keepParent "$app" "$tmp/$zip"
sed "s/@VERSION@/$version/" "$scripts/install-package.sh" > "$tmp/install.sh"
url="$registry/api/packages/$package/$version"
if [ "$dry_run" = 1 ]; then
    echo "Dry run: $version is ready and signed; nothing was uploaded"
    exit 0
fi

auth() {
    ruby -ryaml -e '
login = (YAML.load_file(File.expand_path("~/Library/Application Support/tea/config.yml"))["logins"] || [])
  .find { |entry| entry["url"] == ARGV[0] }
abort("error: run tea login add for #{ARGV[0]}") if login.nil? || login["token"].to_s.empty?
puts "header = \"Authorization: token #{login["token"]}\""' "$registry"
}
header="$(auth)"
for file in "$zip" install.sh; do
    curl -qfsS -K - --proto '=https' --max-time 600 -T "$tmp/$file" "$url/$file" <<<"$header" >/dev/null
    curl -qfsS --proto '=https' --max-time 600 -o "$tmp/check" "$url/$file"
    cmp -s "$tmp/check" "$tmp/$file" || die "$file does not match after upload"
done
echo "Published $registry/tooling/-/packages/generic/cua-driver/$version"
