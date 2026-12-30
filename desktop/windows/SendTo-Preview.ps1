# Run as the user of the installed Windows Share preview, without elevation.
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$folder = [Environment]::GetFolderPath('SendTo')
$link = Join-Path $folder 'Leven Connect (Preview).lnk'
$aliasPath = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\LevenConnectPreview.exe'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
if ((Test-Path -LiteralPath $link) -and ($shortcut.TargetPath -ne $aliasPath -or $shortcut.Arguments -ne '--send-to')) {
    throw 'Another shortcut already uses this name.'
}
if ($Remove) {
    if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link }
    return
}
$package = Get-AppxPackage -Name 'Leven.Connect.Preview'
if (!$package -or !(Test-Path -LiteralPath $aliasPath)) {
    throw 'Install the preview and enable the LevenConnectPreview.exe app execution alias first.'
}
$shortcut.TargetPath = $aliasPath
$shortcut.Arguments = '--send-to'
$shortcut.Description = 'Review files in Leven Connect'
$shortcut.Save()
Write-Output 'Ready in Explorer > Send to > Leven Connect (Preview)'
