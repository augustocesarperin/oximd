#!/usr/bin/env bash
# pack.sh <folder with the archives of a release> <new folder>: the same programs as packages for pip and npm
set -euo pipefail

archives=$(cd "$1" && pwd)
mkdir -p "$2/pip" "$2/npm"
out=$(cd "$2" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

version=$(grep -m1 '^version = ' "$root/Cargo.toml" | cut -d'"' -f2)
summary=$(grep -m1 '^description = ' "$root/crates/oximd/Cargo.toml" | cut -d'"' -f2)
page=https://github.com/augustocesarperin/oximd

unpack() {
  local target=$1 folder=$2
  mkdir -p "$folder"
  if [ -f "$archives/oximd-$target.zip" ]; then
    unzip -q "$archives/oximd-$target.zip" -d "$folder"
  else
    tar -xzf "$archives/oximd-$target.tar.gz" -C "$folder" --strip-components 1
  fi
}

pack_wheel() {
  local programs=$1 tag=py3-none-$2 suffix=$3
  local wheel=$work/$tag
  local info=$wheel/oximd-$version.dist-info
  local scripts=$wheel/oximd-$version.data/scripts
  mkdir -p "$wheel/oximd" "$info/licenses" "$scripts"
  cp "$root"/packaging/pip/*.py "$wheel/oximd/"
  cp "$programs"/LICENSE* "$info/licenses/"
  install -m 755 "$programs/oximd$suffix" "$programs/oximd-mcp$suffix" "$scripts/"
  cat >"$info/WHEEL" <<WHEEL
Wheel-Version: 1.0
Generator: packaging/pack.sh
Root-Is-Purelib: false
Tag: $tag
WHEEL
  cat - <(sed -E "s#\]\(([^):]+)\)#]($page/blob/v$version/\1)#g" "$root/README.md") >"$info/METADATA" <<METADATA
Metadata-Version: 2.4
Name: oximd
Version: $version
Summary: $summary
Keywords: pdf,markdown,docx,xlsx,pptx,epub,rag,mcp,ocr
License-Expression: AGPL-3.0-or-later
License-File: LICENSE
License-File: LICENSE-ocr-models
License-File: LICENSE-table-model
Requires-Python: >=3.10
Project-URL: Repository, $page
Project-URL: Changelog, $page/blob/v$version/CHANGELOG.md
Description-Content-Type: text/markdown

METADATA
  (
    cd "$wheel"
    record=oximd-$version.dist-info/RECORD
    find ./* -type f | cut -c3- | sort | while read -r file; do
      hash=$(openssl dgst -sha256 -binary "$file" | openssl base64 -A | tr '+/' '-_' | tr -d '=')
      echo "$file,sha256=$hash,$(($(wc -c <"$file")))"
    done >"$work/record"
    { cat "$work/record"; echo "$record,,"; } >"$record"
    zip -qrDX "$out/pip/oximd-$version-$tag.whl" .
  )
}

pack_npm() {
  local programs=$1 system=$2 suffix=$3
  local package=$work/npm-$system
  mkdir -p "$package/bin"
  cp "$programs"/LICENSE* "$package/"
  install -m 755 "$programs/oximd$suffix" "$programs/oximd-mcp$suffix" "$package/bin/"
  cat >"$package/package.json" <<JSON
{
  "name": "oximd-$system",
  "version": "$version",
  "description": "The OxiMD programs for $system, which the package oximd installs",
  "license": "AGPL-3.0-or-later",
  "repository": { "type": "git", "url": "git+$page.git" },
  "os": ["${system%-*}"],
  "cpu": ["${system#*-}"]
}
JSON
  (cd "$out/npm" && npm pack --silent "$package" >/dev/null)
}

pack_npm_launcher() {
  local package=$work/npm
  mkdir -p "$package/bin"
  cp "$root/LICENSE" "$root/README.md" "$root/packaging/npm/run.js" "$package/"
  for name in oximd oximd-mcp; do
    printf '#!/usr/bin/env node\nrequire("../run.js")("%s");\n' "$name" >"$package/bin/$name.js"
  done
  cat >"$package/package.json" <<JSON
{
  "name": "oximd",
  "version": "$version",
  "description": "$summary",
  "keywords": ["pdf", "markdown", "docx", "xlsx", "pptx", "epub", "rag", "mcp", "ocr"],
  "license": "AGPL-3.0-or-later",
  "repository": { "type": "git", "url": "git+$page.git" },
  "bin": { "oximd": "bin/oximd.js", "oximd-mcp": "bin/oximd-mcp.js" },
  "engines": { "node": ">=18" },
  "optionalDependencies": {
$(printf "    \"oximd-%s\": \"$version\"\n" "$@" | sed '$!s/$/,/')
  }
}
JSON
  (cd "$out/npm" && npm pack --silent "$package" >/dev/null)
}

systems=()
while read -r target wheel_tag system suffix; do
  unpack "$target" "$work/$target"
  pack_wheel "$work/$target" "$wheel_tag" "$suffix"
  pack_npm "$work/$target" "$system" "$suffix"
  systems+=("$system")
done <<'TARGETS'
x86_64-pc-windows-msvc win_amd64 win32-x64 .exe
x86_64-unknown-linux-gnu manylinux_2_17_x86_64 linux-x64
aarch64-unknown-linux-gnu manylinux_2_17_aarch64 linux-arm64
x86_64-apple-darwin macosx_10_12_x86_64 darwin-x64
aarch64-apple-darwin macosx_11_0_arm64 darwin-arm64
TARGETS
pack_npm_launcher "${systems[@]}"
