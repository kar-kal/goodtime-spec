param(
    [string]$Prefix = "$env:LOCALAPPDATA\gts",
    [string]$SkillDir = "$env:USERPROFILE\.agents\skills\goodtime-spec"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not (Test-Path "$Root\bin\gts.exe")) {
    throw "install.ps1 must run from an extracted goodtime-spec release archive"
}

$BinDir = Join-Path $Prefix "bin"
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
Copy-Item "$Root\bin\*" $BinDir -Force

$Parent = Split-Path -Parent $SkillDir
New-Item -ItemType Directory -Force -Path $Parent | Out-Null
if (Test-Path $SkillDir) {
    Remove-Item $SkillDir -Recurse -Force
}
Copy-Item "$Root\share\goodtime-spec" $SkillDir -Recurse -Force

& "$BinDir\gts.exe" --version
Write-Host "installed gts binaries to $BinDir"
Write-Host "installed skill to $SkillDir"
Write-Host "installed OpenCode adapter to $SkillDir\opencode"
Write-Host "add to PATH: $BinDir"
