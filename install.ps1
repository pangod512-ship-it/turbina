# Instala Turbina en este equipo.
#
# Uso: clic derecho en install.ps1 > "Ejecutar con PowerShell", o en una
# PowerShell como administrador:
#     powershell -ExecutionPolicy Bypass -File .\install.ps1
#
# Copia turbina.exe a "C:\Program Files\Turbina", crea un acceso directo en el
# menú Inicio y activa el inicio con Windows (minimizado y como administrador).
# Para desinstalar:  .\install.ps1 -Uninstall

param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'

# Pedir administrador si no lo tiene (relanza este mismo script elevado).
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($Uninstall) { $argList += '-Uninstall' }
    Start-Process powershell.exe -Verb RunAs -ArgumentList $argList
    exit
}

$dest = Join-Path $env:ProgramFiles 'Turbina'
$exe = Join-Path $dest 'turbina.exe'
$lnk = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Turbina.lnk'

if ($Uninstall) {
    if (Test-Path $exe) { Start-Process $exe -ArgumentList '--autostart-off' -Wait }
    Get-Process turbina -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
    Remove-Item $lnk -ErrorAction SilentlyContinue
    Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host 'Turbina se desinstaló.' -ForegroundColor Green
    Read-Host 'Pulsa Enter para cerrar'
    exit
}

# El .exe junto a este script (descargado de Releases) o el compilado con cargo.
$src = @(
    (Join-Path $PSScriptRoot 'turbina.exe'),
    (Join-Path $PSScriptRoot 'target\release\turbina.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $src) {
    Write-Host 'No encuentro turbina.exe junto a este script.' -ForegroundColor Red
    Write-Host 'Descárgalo de la página Releases del repositorio y ponlo en esta carpeta.'
    Read-Host 'Pulsa Enter para cerrar'
    exit 1
}

# Cerrar una versión anterior abierta para poder reemplazarla.
Get-Process turbina -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $src $exe -Force

$shell = New-Object -ComObject WScript.Shell
$s = $shell.CreateShortcut($lnk)
$s.TargetPath = $exe
$s.WorkingDirectory = $dest
$s.Description = 'Turbina: optimizador ligero de Windows'
$s.Save()

$p = Start-Process $exe -ArgumentList '--autostart-on' -Wait -PassThru
if ($p.ExitCode -ne 0) {
    Write-Host 'Turbina se copió, pero no se pudo activar el inicio con Windows.' -ForegroundColor Yellow
    Write-Host 'Ábrela y actívalo en la pestaña Equipo.'
} else {
    Write-Host "Turbina instalada en $dest" -ForegroundColor Green
    Write-Host 'Se abrirá minimizada cada vez que inicies sesión.'
}
Start-Process $exe
Read-Host 'Pulsa Enter para cerrar'
