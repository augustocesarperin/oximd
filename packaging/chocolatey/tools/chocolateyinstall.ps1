$ErrorActionPreference = 'Stop'

$package = @{
  PackageName    = $env:ChocolateyPackageName
  Url64bit       = 'https://github.com/augustocesarperin/oximd/releases/download/v@VERSION@/oximd-x86_64-pc-windows-msvc.zip'
  Checksum64     = '@x86_64-pc-windows-msvc@'
  ChecksumType64 = 'sha256'
  UnzipLocation  = Split-Path -Parent $MyInvocation.MyCommand.Definition
}
Install-ChocolateyZipPackage @package
