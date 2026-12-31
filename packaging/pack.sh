#!/usr/bin/env bash
# pack.sh <folder with the archives of a release> <new folder>: the same programs as packages for each package manager
set -euo pipefail

archives=$(cd "$1" && pwd)
mkdir -p "$2"/{docker,npm,nuget,pip}
out=$(cd "$2" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

version=$(grep -m1 '^version = ' "$root/Cargo.toml" | cut -d'"' -f2)
summary=$(grep -m1 '^description = ' "$root/crates/oximd/Cargo.toml" | cut -d'"' -f2)
page=https://github.com/augustocesarperin/oximd
fills=(-e "s/@VERSION@/$version/g")

unpack() {
  local target=$1 folder=$2
  local archive=$archives/oximd-$target
  mkdir -p "$folder"
  if [ -f "$archive.zip" ]; then
    archive=$archive.zip
    unzip -q "$archive" -d "$folder"
  else
    archive=$archive.tar.gz
    tar -xzf "$archive" -C "$folder" --strip-components 1
  fi
  fills+=(-e "s/@$target@/$(openssl dgst -sha256 -r "$archive" | cut -d' ' -f1)/g")
}

readme_with_full_links() {
  sed -E "s#\]\(([^):]+)\)#]($page/blob/v$version/\1)#g" "$root/README.md"
}

pack_wheel() {
  local programs=$1 tag=py3-none-$2 suffix=$3
  local wheel=$work/$tag
  local info=$wheel/oximd-$version.dist-info
  local scripts=$wheel/oximd-$version.data/scripts
  mkdir -p "$wheel/oximd" "$info/licenses" "$scripts"
  cp "$root"/packaging/pip/*.py "$wheel/oximd/"
  cp -r "$programs"/LICENSE* "$info/licenses/"
  install -m 755 "$programs/oximd$suffix" "$scripts/"
  cat >"$info/WHEEL" <<WHEEL
Wheel-Version: 1.0
Generator: packaging/pack.sh
Root-Is-Purelib: false
Tag: $tag
WHEEL
  cat - <(readme_with_full_links) >"$info/METADATA" <<METADATA
Metadata-Version: 2.4
Name: oximd
Version: $version
Summary: $summary
Keywords: pdf,markdown,docx,xlsx,pptx,epub,rag,mcp,ocr
License-Expression: AGPL-3.0-or-later
License-File: LICENSE
License-File: LICENSES/AGPL-3.0-or-later.txt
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
  cp -r "$programs"/LICENSE* "$package/"
  install -m 755 "$programs/oximd$suffix" "$package/bin/"
  cat >"$package/package.json" <<JSON
{
  "name": "oximd-$system",
  "version": "$version",
  "description": "The OxiMD program for $system, which the package oximd installs",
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
  cp -r "$root"/LICENSE* "$root/README.md" "$package/"
  cp "$root/packaging/npm/oximd.js" "$package/bin/"
  cat >"$package/package.json" <<JSON
{
  "name": "oximd",
  "version": "$version",
  "description": "$summary",
  "keywords": ["pdf", "markdown", "docx", "xlsx", "pptx", "epub", "rag", "mcp", "ocr"],
  "license": "AGPL-3.0-or-later",
  "repository": { "type": "git", "url": "git+$page.git" },
  "mcpName": "io.github.augustocesarperin/oximd",
  "bin": { "oximd": "bin/oximd.js" },
  "engines": { "node": ">=18" },
  "optionalDependencies": {
$(printf "    \"oximd-%s\": \"$version\"\n" "$@" | sed '$!s/$/,/')
  }
}
JSON
  (cd "$out/npm" && npm pack --silent "$package" >/dev/null)
}

pack_nuget() {
  local package=$1 id=$2 type=$3 about=$4
  cp -r "$root"/LICENSE* "$root/packaging/nuget/README.md" "$package/"
  mkdir -p "$package/_rels"
  cat >"$package/$id.nuspec" <<NUSPEC
<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://schemas.microsoft.com/packaging/2013/05/nuspec.xsd">
  <metadata>
    <id>$id</id>
    <version>$version</version>
    <authors>Augusto Cesar Perin</authors>
    <description>$about</description>
    <license type="expression">AGPL-3.0-or-later</license>
    <readme>README.md</readme>
    <projectUrl>$page</projectUrl>
    <repository type="git" url="$page.git" />
    <tags>pdf markdown docx xlsx pptx epub rag mcp ocr</tags>
    <packageTypes>
      <packageType name="$type" />
    </packageTypes>
  </metadata>
</package>
NUSPEC
  cat >"$package/_rels/.rels" <<RELS
<?xml version="1.0" encoding="utf-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Type="http://schemas.microsoft.com/packaging/2010/07/manifest" Target="/$id.nuspec" Id="nuspec" />
</Relationships>
RELS
  (
    cd "$package"
    {
      echo '<?xml version="1.0" encoding="utf-8"?>'
      echo '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
      echo '  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml" />'
      find ./* -type f ! -path './_rels/*' | cut -c2- | sort | while read -r file; do
        echo "  <Override PartName=\"$file\" ContentType=\"application/octet\" />"
      done
      echo '</Types>'
    } >"$work/types"
    mv "$work/types" '[Content_Types].xml'
    zip -qrDX "$out/nuget/$id.$version.nupkg" .
  )
}

pack_nuget_program() {
  local programs=$1 system=$2 suffix=$3
  local package=$work/nuget-$system
  mkdir -p "$package/tools/any/$system"
  install -m 755 "$programs/oximd$suffix" "$package/tools/any/$system/"
  cat >"$package/tools/any/$system/DotnetToolSettings.xml" <<SETTINGS
<DotNetCliTool Version="2">
  <Commands>
    <Command Name="oximd" EntryPoint="oximd$suffix" Runner="executable" />
  </Commands>
</DotNetCliTool>
SETTINGS
  pack_nuget "$package" "oximd.$system" DotnetToolRidPackage \
    "The OxiMD program for $system, which the tool oximd installs"
}

pack_nuget_launcher() {
  local package=$work/nuget
  mkdir -p "$package/tools/any/any"
  cat >"$package/tools/any/any/DotnetToolSettings.xml" <<SETTINGS
<DotNetCliTool Version="2">
  <Commands>
    <Command Name="oximd" />
  </Commands>
  <RuntimeIdentifierPackages>
$(printf '    <RuntimeIdentifierPackage RuntimeIdentifier="%s" Id="oximd.%s" />\n' "$@")
  </RuntimeIdentifierPackages>
</DotNetCliTool>
SETTINGS
  pack_nuget "$package" oximd DotnetTool "$summary"
}

npm_systems=()
nuget_systems=()
while read -r target wheel_tag npm_system nuget_system suffix; do
  unpack "$target" "$work/$target"
  pack_wheel "$work/$target" "$wheel_tag" "$suffix"
  pack_npm "$work/$target" "$npm_system" "$suffix"
  pack_nuget_program "$work/$target" "$nuget_system" "$suffix"
  npm_systems+=("$npm_system")
  nuget_systems+=("$nuget_system" "$nuget_system")
done <<'TARGETS'
x86_64-pc-windows-msvc win_amd64 win32-x64 win-x64 .exe
x86_64-unknown-linux-gnu manylinux_2_17_x86_64 linux-x64 linux-x64
aarch64-unknown-linux-gnu manylinux_2_17_aarch64 linux-arm64 linux-arm64
x86_64-apple-darwin macosx_10_12_x86_64 darwin-x64 osx-x64
aarch64-apple-darwin macosx_11_0_arm64 darwin-arm64 osx-arm64
TARGETS
pack_npm_launcher "${npm_systems[@]}"
pack_nuget_launcher "${nuget_systems[@]}"

cp "$root/packaging/docker/Dockerfile" "$out/docker/"
install -Dm 755 "$work/x86_64-unknown-linux-gnu/oximd" "$out/docker/amd64/oximd"
install -Dm 755 "$work/aarch64-unknown-linux-gnu/oximd" "$out/docker/arm64/oximd"

for manager in aur chocolatey homebrew mcp scoop snap winget; do
  cp -r "$root/packaging/$manager" "$out/"
  find "$out/$manager" -type f -exec sed -i "${fills[@]}" {} +
done
