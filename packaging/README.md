# Packages

`pack.sh` turns the archives of a release into what each package manager takes. In the files here,
`@VERSION@` stands for the version and `@<target>@` for the checksum of an archive.

| Folder | Published on | How |
|---|---|---|
| `pip`, `npm`, `nuget`, `docker`, `mcp` | PyPI, npm, NuGet, ghcr.io, the MCP registry | by the Packages workflow, with the crates |
| `homebrew` | this repository, as a tap | commit the filled file as `Formula/oximd.rb` |
| `scoop` | this repository, as a bucket | commit the filled file as `bucket/oximd.json` |
| `winget` | `microsoft/winget-pkgs` | `wingetcreate submit winget` |
| `chocolatey` | Chocolatey | `choco pack`, then `choco push` |
| `snap` | the Snap Store | `snapcraft`, then `snapcraft upload --release=stable` |
| `aur` | the Arch User Repository, as `oximd-bin` | push to the repository of the package |

The workflow keeps the filled files as its artifact `packages`.
