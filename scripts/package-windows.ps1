$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Select-String '^version = "([^"]+)"' "$root/Cargo.toml").Matches[0].Groups[1].Value
$out = New-Item -ItemType Directory -Force -Path "$root/dist/windows"
$portable = Join-Path $out "Koldify-$version-windows-x86_64.exe"
$setup = Join-Path $out "Koldify-$version-windows-x86_64-Setup.exe"
Copy-Item "$root/target/release/Koldify.exe" $portable -Force
Copy-Item $portable $setup -Force
# Setup removes this trailer when it installs the portable payload.
[IO.File]::AppendAllText($setup, "Koldify.Setup.v1", [Text.Encoding]::ASCII)
Get-Item $portable, $setup
