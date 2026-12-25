# Build and package Solvable Klondike for Windows (64-bit).
#
# Steps, in order. The script stops with an error if any of them fails:
#   1. Run the test suite.
#   2. Build solvable-klondike.exe in release mode. The C runtime is linked into
#      the executable, so players do not have to install the Visual C++
#      Redistributable, and local folder names are kept out of it.
#   3. Gather the executable, LICENSE.txt and THIRD-PARTY-LICENSES.txt in
#      dist\SolvableKlondike. The previous folder is replaced.
#   4. Create the ZIP to distribute and its SHA-256 checksum file. The version
#      in the file name comes from Cargo.toml.
#
# Options:
#   -SkipTests   Skip step 1.
#
# Requirements: 64-bit Windows, the Rust toolchain (https://rustup.rs) and the
# Visual Studio C++ Build Tools.
#
# Examples:
#   .\build.ps1
#   .\build.ps1 -SkipTests
#
# Results:
#   dist\SolvableKlondike\solvable-klondike.exe
#   dist\SolvableKlondike-v<version>-win64.zip
#   dist\SolvableKlondike-v<version>-win64.zip.sha256
#
# If a ZIP or checksum for the same version already exists, it is moved to
# dist\previous\<date-time>\ instead of being overwritten.

[CmdletBinding()]
param(
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
Set-Location -LiteralPath $PSScriptRoot
$target = "x86_64-pc-windows-msvc"

# Read the version first, so that a problem is reported before the long steps.
$manifest = Get-Content -LiteralPath (Join-Path $PSScriptRoot "Cargo.toml") -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
    throw "version not found in Cargo.toml."
}
$version = $Matches[1]
Write-Host "Version: $version" -ForegroundColor Cyan

if (-not $SkipTests) {
    Write-Host "Running tests before the build..." -ForegroundColor Cyan
    cargo test --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Tests failed; build cancelled." }
}

Write-Host "Building the executable..." -ForegroundColor Cyan
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$flags = @(
    "-Ctarget-feature=+crt-static",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$PSScriptRoot=solvable-klondike",
    "-Clink-arg=/PDBALTPATH:solvable_klondike.pdb"
)
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Cargo separates these flags with the character 0x1F, which allows spaces in paths.
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F
    cargo build --release --locked --target $target
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
}
finally { $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags }

$exe = Join-Path $PSScriptRoot "target\$target\release\solvable-klondike.exe"
if (-not (Test-Path -LiteralPath $exe)) { throw "Executable not found after the build: $exe" }

Write-Host "Creating the ZIP..." -ForegroundColor Cyan
$dist = Join-Path $PSScriptRoot "dist"
$appFolder = Join-Path $dist "SolvableKlondike"
if (Test-Path -LiteralPath $appFolder) { Remove-Item -LiteralPath $appFolder -Recurse -Force }
New-Item -ItemType Directory -Path $appFolder -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination $appFolder
# LICENSE has no extension in the repository; .txt lets Windows users open it.
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "LICENSE") -Destination (Join-Path $appFolder "LICENSE.txt")
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "THIRD-PARTY-LICENSES.txt") -Destination $appFolder

$zipName = "SolvableKlondike-v$version-win64.zip"
$zip = Join-Path $dist $zipName
$checksum = "$zip.sha256"

# Build under a temporary name: a failure must not leave a partial ZIP behind.
$zipTemp = Join-Path $dist "partial-$zipName"
if (Test-Path -LiteralPath $zipTemp) { Remove-Item -LiteralPath $zipTemp -Force }
Compress-Archive -LiteralPath $appFolder -DestinationPath $zipTemp -CompressionLevel Optimal

# Keep an existing package: it may be the one that was published.
$existing = @($zip, $checksum | Where-Object { Test-Path -LiteralPath $_ })
if ($existing.Count -gt 0) {
    $previous = Join-Path $dist "previous\$(Get-Date -Format 'yyyy-MM-dd-HHmmss')"
    New-Item -ItemType Directory -Path $previous -Force | Out-Null
    Move-Item -LiteralPath $existing -Destination $previous
    Write-Host "Existing package moved to: $previous" -ForegroundColor Yellow
}
Move-Item -LiteralPath $zipTemp -Destination $zip

# Same format as sha256sum: hash, two spaces, file name.
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
Set-Content -LiteralPath $checksum -Value "$hash  $zipName" -Encoding Ascii

Write-Host ""
Write-Host "Build succeeded." -ForegroundColor Green
Write-Host "Executable: $(Join-Path $appFolder 'solvable-klondike.exe')" -ForegroundColor Green
Write-Host "ZIP to distribute: $zip" -ForegroundColor Green
Write-Host "SHA-256: $hash" -ForegroundColor Green
