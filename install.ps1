# PortoCraft — instalador Windows (one-liner, no PowerShell):
#   irm https://raw.githubusercontent.com/raillen/web-process/main/install.ps1 | iex
# Uso: install.ps1 [versao]   (ex.: v0.01; sem argumento pega a ultima release)
param([string]$Version = "latest")

$ErrorActionPreference = "Stop"
$Repo = "raillen/web-process"

if ($env:PROCESSOR_ARCHITECTURE -notin @("AMD64", "x86")) {
    throw "PortoCraft: arquitetura nao suportada ($env:PROCESSOR_ARCHITECTURE). So ha binario Windows x86_64."
}

if ($Version -eq "latest") {
    $resp = Invoke-WebRequest -UseBasicParsing -MaximumRedirection 0 `
        "https://github.com/$Repo/releases/latest" -ErrorAction SilentlyContinue
    $Version = ($resp.Headers.Location -split "/")[-1]
}

$Asset = "portocraft-$Version-windows-x86_64.zip"
$Base = "https://github.com/$Repo/releases/download/$Version"
$Tmp = Join-Path $env:TEMP "portocraft-$Version"
$Dest = Join-Path $env:LOCALAPPDATA "Programs\PortoCraft"
New-Item -ItemType Directory -Force $Tmp, $Dest | Out-Null

Write-Host "PortoCraft $Version — baixando $Asset"
Invoke-WebRequest "$Base/$Asset" -OutFile "$Tmp\$Asset"

try {
    $sums = (Invoke-WebRequest "$Base/SHA256SUMS" -UseBasicParsing).Content
    $expected = (($sums -split "`n") | Where-Object { $_ -match [regex]::Escape($Asset) }) -split "\s+" | Select-Object -First 1
    $actual = (Get-FileHash "$Tmp\$Asset" -Algorithm SHA256).Hash.ToLower()
    if ($expected -and $actual -ne $expected.Trim().ToLower()) { throw "SHA256 nao bate para $Asset" }
    Write-Host "Checksum OK"
} catch { Write-Warning "Nao verifiquei o checksum: $($_.Exception.Message)" }

Expand-Archive -Force "$Tmp\$Asset" $Tmp
Copy-Item -Force "$Tmp\portocraft.exe" "$Dest\portocraft.exe"

$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -notlike "*$Dest*") {
    [Environment]::SetEnvironmentVariable("Path", "$userPath;$Dest", "User")
    Write-Host "Adicionado ao PATH do usuario (reabra o terminal para valer)."
}

$shell = New-Object -ComObject WScript.Shell
foreach ($folder in @([Environment]::GetFolderPath("Desktop"), [Environment]::GetFolderPath("Programs"))) {
    $shortcut = $shell.CreateShortcut((Join-Path $folder "PortoCraft.lnk"))
    $shortcut.TargetPath = "$Dest\portocraft.exe"
    $shortcut.WorkingDirectory = $Dest
    $shortcut.Save()
}

Write-Host "PortoCraft instalado em $Dest\portocraft.exe"
Write-Host "Para abrir: portocraft  (ou pelo atalho PortoCraft)"
