param(
    [string]$Prefix = $env:GTS_PREFIX,
    [string]$SkillDir = $env:GTS_SKILL_DIR,
    [string]$AdapterDir = $env:GTS_OPENCODE_ADAPTER_DIR
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = $env:GTS_REPO
if (-not $Repo) { $Repo = "kar-kal/goodtime-spec" }
if (-not $Prefix) { $Prefix = Join-Path $env:LOCALAPPDATA "gts" }
if (-not $SkillDir) { $SkillDir = Join-Path $env:USERPROFILE ".agents\skills\goodtime-spec" }
if (-not $AdapterDir) { $AdapterDir = Join-Path $Prefix "share\goodtime-spec\opencode" }

$Identity = "https://github.com/$Repo/.github/workflows/release.yml@refs/heads/main"
$Issuer = "https://token.actions.githubusercontent.com"
$CosignVersion = $env:GTS_COSIGN_VERSION
if (-not $CosignVersion) { $CosignVersion = "3.1.6" }

function Get-RemoteFile {
    param([string]$Uri, [string]$OutFile)
    $attempt = 0
    while ($true) {
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $Uri -OutFile $OutFile
            return
        } catch {
            $attempt += 1
            if ($attempt -ge 3) { throw }
            Start-Sleep -Seconds 1
        }
    }
}

function Install-Local {
    param([string]$Root)
    $BinDir = Join-Path $Prefix "bin"
    New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
    Remove-Item (Join-Path $BinDir "gts-worker.exe") -Force -ErrorAction SilentlyContinue
    Copy-Item (Join-Path (Join-Path $Root "bin") "*") $BinDir -Force
    $Parent = Split-Path -Parent $SkillDir
    New-Item -ItemType Directory -Force -Path $Parent | Out-Null
    if (Test-Path $SkillDir) {
        Remove-Item $SkillDir -Recurse -Force
    }
    Copy-Item (Join-Path (Join-Path $Root "share") "goodtime-spec") $SkillDir -Recurse -Force
    $AdapterParent = Split-Path -Parent $AdapterDir
    New-Item -ItemType Directory -Force -Path $AdapterParent | Out-Null
    if (Test-Path $AdapterDir) {
        Remove-Item $AdapterDir -Recurse -Force
    }
    Copy-Item (Join-Path (Join-Path $Root "share") "goodtime-spec-opencode") $AdapterDir -Recurse -Force
    $Gts = Join-Path $BinDir "gts.exe"
    & $Gts --version
    if ($LASTEXITCODE -ne 0) { throw "gts.exe --version failed" }
    if ($env:GTS_NO_OPENCODE -ne "1") {
        & $Gts opencode install --global --adapter $AdapterDir --binary $Gts | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "could not register the OpenCode plugin" }
        Write-Host "registered OpenCode plugin in the global config"
    }
    Write-Host "installed gts binaries to $BinDir"
    Write-Host "installed skill to $SkillDir"
    Write-Host "installed OpenCode adapter to $AdapterDir"
    Write-Host "add to PATH: $BinDir"
}

$Root = $PSScriptRoot
if (-not $Root -and $MyInvocation.MyCommand.Path) {
    $Root = Split-Path -Parent $MyInvocation.MyCommand.Path
}
if ($Root -and (Test-Path (Join-Path (Join-Path $Root "bin") "gts.exe"))) {
    Install-Local -Root $Root
    return
}

if ($env:GTS_VERSION) {
    $Tag = $env:GTS_VERSION
} else {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest"
    $Tag = $release.tag_name
}
if (-not $Tag) { throw "could not resolve the latest release" }
$Version = $Tag.TrimStart("v")
$Asset = "goodtime-spec-$Version-x86_64-pc-windows-msvc.zip"
$Base = $env:GTS_BASE_URL
if (-not $Base) {
    $Base = "https://github.com/$Repo/releases/download/$Tag"
}

$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("gts-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
    $Zip = Join-Path $Tmp $Asset
    Get-RemoteFile -Uri "$Base/$Asset" -OutFile $Zip
    $Sums = Join-Path $Tmp "SHA256SUMS"
    Get-RemoteFile -Uri "$Base/SHA256SUMS" -OutFile $Sums

    $Expected = $null
    foreach ($line in Get-Content $Sums) {
        $parts = $line -split "\s+"
        if ($parts.Count -ge 2 -and $parts[-1] -eq $Asset) {
            $Expected = $parts[0]
            break
        }
    }
    if (-not $Expected) { throw "release checksum missing for $Asset" }
    $Actual = (Get-FileHash -Algorithm SHA256 -Path $Zip).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected.ToLowerInvariant()) { throw "checksum mismatch for $Asset" }

    $Cosign = $null
    if ($env:GTS_ALLOW_CHECKSUM_ONLY -eq "1") {
        Write-Warning "Sigstore disabled; verified SHA-256 only"
    } else {
        $cosignCommand = Get-Command cosign -ErrorAction SilentlyContinue
        if ($cosignCommand) {
            $Cosign = $cosignCommand.Path
        } else {
            $CosignAsset = "cosign-windows-amd64.exe"
            $CosignBase = $env:GTS_COSIGN_BASE_URL
            if (-not $CosignBase) {
                $CosignBase = "https://github.com/sigstore/cosign/releases/download/v$CosignVersion"
            }
            $Cosign = Join-Path $Tmp $CosignAsset
            Write-Host "cosign: provisioning $CosignVersion"
            Get-RemoteFile -Uri "$CosignBase/$CosignAsset" -OutFile $Cosign
            $CosignExpected = "0a5abb35f16b18266d6f3991cb69f8933c4449c1eafb475ae57bde554b273ddf"
            $CosignActual = (Get-FileHash -Algorithm SHA256 -Path $Cosign).Hash.ToLowerInvariant()
            if ($CosignActual -ne $CosignExpected) { throw "cosign checksum mismatch" }
        }
    }

    if ($Cosign) {
        $Bundle = "$Zip.sigstore.json"
        Get-RemoteFile -Uri "$Base/$Asset.sigstore.json" -OutFile $Bundle
        & $Cosign verify-blob --bundle $Bundle --certificate-identity $Identity --certificate-oidc-issuer $Issuer $Zip
        if ($LASTEXITCODE -ne 0) { throw "sigstore verification failed" }
        Write-Host "sigstore: verified"
    }

    $Extract = Join-Path $Tmp "extract"
    Expand-Archive -Path $Zip -DestinationPath $Extract -Force
    & (Join-Path $Extract "install.ps1") -Prefix $Prefix -SkillDir $SkillDir
    if ($LASTEXITCODE -ne 0) { throw "install.ps1 failed" }
} finally {
    Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
}
