# Windows 11 preview package. Build the Tauri release binary first.
param([version]$Version = '0.6.1.1')
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\src-tauri"
$target = Join-Path $root 'target\release'
$stage = Join-Path $target 'msix'
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (!$tool) { throw 'Install Windows SDK with MakeAppx.' }
New-Item -ItemType Directory -Force -Path "$stage\Assets" | Out-Null
Copy-Item -LiteralPath "$target\zima-connect-desktop.exe" -Destination "$stage\LevenConnect.exe"
Copy-Item -Path "$PSScriptRoot\Assets\*.png" -Destination "$stage\Assets"
[xml]$manifest = Get-Content -Raw -LiteralPath "$PSScriptRoot\AppxManifest.xml"
$manifest.Package.Identity.Version = $Version.ToString(4)
$manifest.Save("$stage\AppxManifest.xml")
& $tool.FullName pack /o /d $stage /p "$target\LevenConnect-$Version-x64.msix"
if ($LASTEXITCODE) { throw 'MSIX packaging failed' }
