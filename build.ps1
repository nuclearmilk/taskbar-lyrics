param(
    [switch]$Release,
    [switch]$Test
)

$ErrorActionPreference = "Stop"

# Ensure Cargo is on PATH dynamically from current user's profile.
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) {
    $env:PATH = "$cargoBin;$env:PATH"
}

$target = "x86_64-pc-windows-gnullvm"
$sysroot = (rustc --print sysroot).Trim()
$gnuLibs = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\lib\self-contained"

# Use built-in rust-lld (self-contained, zero MSVC required) + gnu self-contained Win32 import libs (bcrypt/advapi32).
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = "rust-lld"
$env:RUSTFLAGS = "-C linker-flavor=ld.lld -C link-self-contained=yes -C link-arg=-L$gnuLibs"

# Use an ASCII target dir under %LOCALAPPDATA% to avoid linker issues with non-ASCII workspace paths.
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "taskbar-lyrics-build"

Push-Location $PSScriptRoot
try {
    if ($Test) {
        cargo test --target $target
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Release) {
        cargo build --release --target $target
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $distDir = Join-Path $PSScriptRoot "dist"
        New-Item -ItemType Directory -Force -Path $distDir | Out-Null
        $srcExe = Join-Path $env:CARGO_TARGET_DIR "$target\release\taskbar-lyrics.exe"
        $dstExe = Join-Path $distDir "taskbar-lyrics.exe"
        Copy-Item -Force $srcExe $dstExe
        $sizeMb = [math]::Round((Get-Item $dstExe).Length / 1MB, 2)
        Write-Host "Built standalone executable: $dstExe ($sizeMb MB)"
    } elseif (-not $Test) {
        cargo build --target $target
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
} finally {
    Pop-Location
}
