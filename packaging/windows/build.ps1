<#
.SYNOPSIS
  Compila Luna y crea su instalador, target\installer\luna-<versión>-windows-x86_64-setup.exe.
.DESCRIPTION
  Necesita Rust (MSVC) e Inno Setup 6 o posterior: winget install JRSoftware.InnoSetup
.PARAMETER Iscc
  Dónde está ISCC.exe, si no está en su sitio de siempre.
#>
param([string]$Iscc)

$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot)
$target = 'x86_64-pc-windows-msvc'

if (-not $Iscc) {
    $places = @((Get-Command iscc.exe -ErrorAction Ignore).Source)
    foreach ($base in $env:ProgramFiles, ${env:ProgramFiles(x86)}, "$env:LOCALAPPDATA\Programs") {
        foreach ($v in 7, 6) { $places += "$base\Inno Setup $v\ISCC.exe" }
    }
    $Iscc = $places | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $Iscc) { throw 'No encuentro Inno Setup. Instálalo con: winget install JRSoftware.InnoSetup' }

Push-Location $root
try {
    # El tiempo de ejecución de C va dentro: en un Windows recién instalado puede no estar.
    cargo build --release -p luna --locked --target $target --config "target.$target.rustflags=['-Ctarget-feature=+crt-static']"
    if ($LASTEXITCODE) { throw 'Luna no se ha podido compilar.' }
    $out = (cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json)
    $version = ($out.packages | Where-Object name -eq 'luna').version.Replace('+', '.')
    $program = Join-Path $out.target_directory "$target\release\luna.exe"
    $folder = Join-Path $out.target_directory 'installer'
    & $Iscc /Qp "/DVersion=$version" "/DPrograma=$program" "/O$folder" "$PSScriptRoot\luna.iss"
    if ($LASTEXITCODE) { throw 'El instalador no se ha podido crear.' }
    Write-Host "Listo: $folder\luna-$version-windows-x86_64-setup.exe"
} finally {
    Pop-Location
}
