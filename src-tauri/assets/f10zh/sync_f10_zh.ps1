param(
  [Parameter(Mandatory=$true)][string]$OrigExe,
  [Parameter(Mandatory=$true)][string]$ZhExe,
  [string]$ToolkitDir = "",
  [string]$WorkRoot = "",
  [string]$TargetDir = "",
  [switch]$Force
)
$ErrorActionPreference = "Stop"
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
$OutputEncoding = [System.Text.Encoding]::UTF8
if ([string]::IsNullOrWhiteSpace($ToolkitDir)) { $ToolkitDir = Split-Path -Parent $MyInvocation.MyCommand.Path }

function Write-Step($msg) { Write-Output "[f10zh] $msg" }

if (-not (Test-Path -LiteralPath $OrigExe)) { throw "Original core not found: $OrigExe" }

function Get-BuildStampFromExe($path) {
  $bytes = [System.IO.File]::ReadAllBytes($path)
  $text = [System.Text.Encoding]::ASCII.GetString($bytes)
  $m = [regex]::Match($text, 'VODKA-BUILD-ID:([0-9a-f]{12}-20[0-9]{12});')
  if ($m.Success) { return $m.Groups[1].Value }
  $m2 = [regex]::Match($text, '[0-9a-f]{12}-20[0-9]{12}')
  if ($m2.Success) { return $m2.Value }
  return ""
}

$buildId = Get-BuildStampFromExe $OrigExe
if (-not $buildId) { throw "Could not find upstream build ID in original exe: $OrigExe" }
$commit = $buildId.Substring(0, 12)
Write-Step "Detected original core build ID: $buildId"

if ((Test-Path -LiteralPath $ZhExe) -and -not $Force) {
  $zhBuildId = Get-BuildStampFromExe $ZhExe
  if ($zhBuildId -eq $buildId) {
    Write-Step "Existing zh core already matches build ID $buildId (skip rebuild)."
    exit 0
  }
}

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if ((Get-Command cargo.exe -ErrorAction SilentlyContinue) -eq $null -and (Test-Path (Join-Path $cargoBin "cargo.exe"))) {
  $env:PATH = "$cargoBin;$env:PATH"
}
if ((Get-Command cargo.exe -ErrorAction SilentlyContinue) -eq $null) { throw "cargo.exe not found (Rust toolchain missing)" }
if ((Get-Command git.exe -ErrorAction SilentlyContinue) -eq $null) { throw "git.exe not found." }

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = ""
if (Test-Path $vswhere) {
  $vsPath = (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath) | Select-Object -First 1
}
if (-not $vsPath) {
  $fallback = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools"
  if (Test-Path (Join-Path $fallback "VC\Auxiliary\Build\vcvars64.bat")) { $vsPath = $fallback }
}
if (-not $vsPath) { throw "Visual Studio C++ build tools (vcvars64.bat) not found." }
$vcvars = Join-Path $vsPath "VC\Auxiliary\Build\vcvars64.bat"
Write-Step "Using vcvars: $vcvars"

if (-not $WorkRoot) {
  $parent = Split-Path (Split-Path $ZhExe -Parent) -Parent
  $WorkRoot = Join-Path $parent "vodka-f10-zh-build"
}
New-Item -ItemType Directory -Path $WorkRoot -Force | Out-Null
if (-not $TargetDir) { $TargetDir = Join-Path $WorkRoot "target" }
New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null

$pristine = Join-Path $WorkRoot "pristine-$commit"
if (-not (Test-Path (Join-Path $pristine "crates\larp-overlay\src\text.rs"))) {
  $extractDir = Join-Path $WorkRoot "extract-$commit"
  if (Test-Path $extractDir) { Remove-Item -LiteralPath $extractDir -Recurse -Force }
  if ($buildId -eq "91e3fde53d93-20261223170129") {
    $tarPath = Join-Path $WorkRoot "src-$commit.tar.gz"
    $tarUrl = "https://git.gtahub.st/AlphaJack/vodka_backup/releases/download/v0.9.2/vodka-v0.9.2-source.tar.gz"
    Write-Step "Downloading official VODKA 0.9.2 source: $tarUrl"
    & curl.exe -fsSL --retry 3 -m 600 -o $tarPath $tarUrl
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $tarPath)) { throw "Failed to download VODKA 0.9.2 source archive" }
    $wantSha = "fb9ec2747b4fdef355711d056bc3e4eb3b2e4df3e07f36ab9c173788a53925c9"
    $gotSha = (Get-FileHash -LiteralPath $tarPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($gotSha -ne $wantSha) { throw "VODKA 0.9.2 source SHA-256 mismatch: $gotSha" }
    New-Item -ItemType Directory -Path $extractDir -Force | Out-Null
    & tar.exe -xzf $tarPath -C $extractDir
    if ($LASTEXITCODE -ne 0) { throw "tar extract failed for VODKA 0.9.2 source" }
    $inner = Get-ChildItem -LiteralPath $extractDir -Directory | Select-Object -First 1 -ExpandProperty FullName
    Move-Item -LiteralPath $inner -Destination $pristine -Force
    Remove-Item -LiteralPath $tarPath -Force -ErrorAction SilentlyContinue
  } else {
    $zipPath = Join-Path $WorkRoot "src-$commit.zip"
    $urls = @(
      "https://codefloe.com/ClemEsBot1/vodka-continued/archive/$commit.zip",
      "https://git.gtahub.st/ClemEsBot1/vodka-continued/archive/$commit.zip"
    )
    $downloaded = $false
    foreach ($u in $urls) {
      Write-Step "Downloading source: $u"
      & curl.exe -fsSL --retry 2 -m 600 -o $zipPath $u
      if ($LASTEXITCODE -eq 0 -and (Test-Path $zipPath) -and (Get-Item $zipPath).Length -gt 1000000) {
        $downloaded = $true
        break
      }
    }
    if (-not $downloaded) { throw "Failed to download source archive for commit $commit" }
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $inner = Join-Path $extractDir "vodka-continued"
    if (-not (Test-Path $inner)) { $inner = Get-ChildItem -LiteralPath $extractDir -Directory | Select-Object -First 1 -ExpandProperty FullName }
    Move-Item -LiteralPath $inner -Destination $pristine -Force
    Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
  }
  Remove-Item -LiteralPath $extractDir -Recurse -Force -ErrorAction SilentlyContinue
}

$src = Join-Path $WorkRoot "src-$commit"
if (Test-Path $src) { Remove-Item -LiteralPath $src -Recurse -Force }
Copy-Item -LiteralPath $pristine -Destination $src -Recurse -Force

Push-Location $src
try {
  $patchCandidates = @((Join-Path $ToolkitDir "zh-overlay-092.patch"), (Join-Path $ToolkitDir "zh-overlay.patch")) | Where-Object { Test-Path -LiteralPath $_ }
  $applied = $false
  foreach ($pf in $patchCandidates) {
    & git.exe apply --check --whitespace=nowarn $pf
    if ($LASTEXITCODE -eq 0) {
      & git.exe apply --whitespace=nowarn $pf
      if ($LASTEXITCODE -eq 0) { $applied = $true; break }
    }
  }
  if (-not $applied) { throw "git apply failed for build $buildId (upstream overlay files changed). Patch needs refresh." }
} finally { Pop-Location }

Copy-Item -LiteralPath (Join-Path $ToolkitDir "fonts") -Destination (Join-Path $src "crates\larp-overlay\fonts") -Recurse -Force
Copy-Item -LiteralPath (Join-Path $ToolkitDir "zh.rs") -Destination (Join-Path $src "crates\larp-overlay\src\zh.rs") -Force
Copy-Item -LiteralPath (Join-Path $ToolkitDir "zh_data.rs") -Destination (Join-Path $src "crates\larp-overlay\src\zh_data.rs") -Force
New-Item -ItemType Directory -Path (Join-Path $src "crates\larp-overlay\examples") -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $ToolkitDir "render_zh_preview.rs") -Destination (Join-Path $src "crates\larp-overlay\examples\render_zh_preview.rs") -Force
New-Item -ItemType Directory -Path (Join-Path $src ".cargo") -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $ToolkitDir "cargo-config.toml") -Destination (Join-Path $src ".cargo\config.toml") -Force

if (Test-Path (Join-Path $ToolkitDir "stock")) {
  $ffxDst = Join-Path $src "target\ffx-fg-v2.4.0\stock"
  New-Item -ItemType Directory -Path $ffxDst -Force | Out-Null
  Copy-Item -Path (Join-Path $ToolkitDir "stock\*") -Destination $ffxDst -Recurse -Force
}

$now = [DateTime]::Now
foreach ($f in [System.IO.Directory]::EnumerateFiles($src, "*", [System.IO.SearchOption]::AllDirectories)) {
  [System.IO.File]::SetLastWriteTime($f, $now)
}

$logFile = Join-Path $WorkRoot "build-$commit.log"
$buildCmd = Join-Path $WorkRoot "build-$commit.cmd"
$cmdContent = @"
@echo off
call "$vcvars" >nul
set VODKA_BUILD_ID=$buildId
set CARGO_TARGET_DIR=$TargetDir
cd /d "$src"
cargo build --release -p larp --bin vodka > "$logFile" 2>&1
exit /b %ERRORLEVEL%
"@
[System.IO.File]::WriteAllText($buildCmd, $cmdContent, [System.Text.Encoding]::ASCII)

Write-Step "Building larp ($commit) ... log: $logFile"
& cmd.exe /c $buildCmd
if ($LASTEXITCODE -ne 0) {
  Get-Content -LiteralPath $logFile -Tail 30
  throw "cargo build failed with code $LASTEXITCODE. See $logFile"
}

$built = Join-Path $TargetDir "release\vodka.exe"
if (-not (Test-Path $built)) { throw "Built binary missing: $built" }

New-Item -ItemType Directory -Path (Split-Path $ZhExe -Parent) -Force | Out-Null
Copy-Item -LiteralPath $built -Destination $ZhExe -Force

$zhDir = Split-Path $ZhExe -Parent
$tsv = Join-Path $zhDir "f10_zh.tsv"
if (-not (Test-Path $tsv)) {
  [System.IO.File]::WriteAllText($tsv, "# extra F10 translations (Tab separated, hot-reloaded every 2s)`n", [System.Text.UTF8Encoding]::new($false))
}
Copy-Item -LiteralPath (Join-Path $ToolkitDir "fonts\OFL-NotoSansSC.txt") -Destination (Join-Path $zhDir "OFL-NotoSansSC.txt") -Force

Write-Step "Built and deployed zh core for commit $commit -> $ZhExe"
exit 0
