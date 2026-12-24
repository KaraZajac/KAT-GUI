# Run in Developer PowerShell for VS with the x64 MSVC Rust toolchain.
param([Parameter(Mandatory)][string]$Bin)

$ErrorActionPreference = 'Stop'
$Bin = (Resolve-Path -LiteralPath $Bin).Path
$dlls = 'libhackrf.dll', 'libusb-1.0.dll', 'libwinpthread-1.dll'
foreach ($dll in $dlls) {
    if (!(Test-Path -LiteralPath (Join-Path $Bin $dll) -PathType Leaf)) {
        throw "Missing $dll in $Bin"
    }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $target = Join-Path $PWD.Path 'target'
    $lib = New-Item -ItemType Directory -Force -Path "$target\hackrf-msvc"
    $exports = dumpbin.exe /nologo /exports "$Bin\libhackrf.dll" | ForEach-Object {
        if ($_ -match '\s(hackrf_\w+)\s*$') { $Matches[1] }
    }
    if ($LASTEXITCODE -ne 0 -or $exports -notcontains 'hackrf_init') {
        throw 'Cannot read HackRF exports from libhackrf.dll'
    }
    # kat-radio links against hackrf.lib. MSYS2 supplies a GNU import library.
    @('LIBRARY libhackrf.dll', 'EXPORTS') + $exports |
        Set-Content -LiteralPath "$lib\hackrf.def" -Encoding ascii
    lib.exe /nologo /machine:x64 "/def:$lib\hackrf.def" "/out:$lib\hackrf.lib"
    if ($LASTEXITCODE -ne 0) { throw 'Could not create hackrf.lib' }

    cargo rustc -p kat-gui --locked --release --target-dir $target -- -L "native=$lib"
    if ($LASTEXITCODE -ne 0) { throw 'KAT-GUI build failed' }
    foreach ($dll in $dlls) {
        Copy-Item -LiteralPath (Join-Path $Bin $dll) -Destination "$target\release" -Force
    }
} finally {
    Pop-Location
}
