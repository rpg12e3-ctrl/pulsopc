<#
  Monta uma versão do PulsoPC para distribuir: app otimizado, instalador, .zip e (se houver certificado)
  assinatura digital de tudo.

  Uso (na pasta app):
    powershell -ExecutionPolicy Bypass -File tools\montar-versao.ps1
    powershell -ExecutionPolicy Bypass -File tools\montar-versao.ps1 -Repo "usuario/pulsopc"
    powershell -ExecutionPolicy Bypass -File tools\montar-versao.ps1 -Pfx "C:\certs\pulsopc.pfx" -Senha "..."

  -Repo   embute o endereço das atualizações automáticas (GitHub Releases) no app.
  -Pfx    certificado de assinatura de código (.pfx). Sem ele, os arquivos saem sem assinatura
          e o Windows SmartScreen mostra o aviso "O Windows protegeu o computador".
          Certificados confiáveis são vendidos por autoridades (Sectigo, DigiCert, Certum...) ou
          pelo Azure Trusted Signing. Um certificado feito em casa NÃO tira o aviso.
#>
param(
    [string]$Repo = "",
    [string]$Pfx = "",
    [string]$Senha = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "PulsoPC $version"

if ($Repo) {
    $env:PULSOPC_UPDATE_REPO = $Repo; Write-Host "Atualizações: github.com/$Repo"
} else {
    Remove-Item Env:PULSOPC_UPDATE_REPO -ErrorAction SilentlyContinue
    Write-Warning "Sem -Repo: esta versão NÃO vai procurar atualizações sozinha. Use -Repo `"usuario/repositorio`" para ligar."
}

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "falha ao montar o app" }

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
function Assinar([string]$arquivo) {
    if (-not $Pfx) { return }
    if (-not $signtool) { throw "signtool.exe não encontrado (instale o Windows SDK)" }
    & $signtool.FullName sign /fd SHA256 /f $Pfx /p $Senha /tr http://timestamp.digicert.com /td SHA256 /d "PulsoPC" $arquivo
    if ($LASTEXITCODE -ne 0) { throw "falha ao assinar $arquivo" }
}

# o app é assinado antes de ir para dentro do instalador
Assinar "target\release\pulso-pc.exe"

Push-Location installer
$env:CARGO_TARGET_DIR = Join-Path $root "target\installer"
cargo build --release
$code = $LASTEXITCODE
Remove-Item Env:\CARGO_TARGET_DIR
Pop-Location
if ($code -ne 0) { throw "falha ao montar o instalador" }

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force "$dist\PulsoPC" | Out-Null
$setup = "$dist\PulsoPC-Setup-$version.exe"
Copy-Item "target\installer\release\pulso-setup.exe" $setup -Force
Copy-Item "target\release\pulso-pc.exe" "$dist\PulsoPC\PulsoPC.exe" -Force
Copy-Item "dist-files\LEIA-ME.txt" "$dist\PulsoPC\LEIA-ME.txt" -Force
Assinar $setup

# Conferência: o programa da pasta e o que vai dentro do instalador são o mesmo arquivo.
$h1 = (Get-FileHash "target\release\pulso-pc.exe" -Algorithm SHA256).Hash
$h2 = (Get-FileHash "$dist\PulsoPC\PulsoPC.exe" -Algorithm SHA256).Hash
$bytes = [IO.File]::ReadAllBytes($setup)
$app = [IO.File]::ReadAllBytes("target\release\pulso-pc.exe")
$sha = [Security.Cryptography.SHA256]::Create()
$found = $false
$i = 1
while ($true) {
    $i = [Array]::IndexOf($bytes, [byte]0x4D, $i)
    if ($i -lt 0 -or $i -gt $bytes.Length - $app.Length) { break }
    if ($bytes[$i + 1] -eq 0x5A -and $bytes[$i + 60] -eq $app[60] -and $bytes[$i + 128] -eq $app[128]) {
        $slice = New-Object byte[] $app.Length
        [Array]::Copy($bytes, $i, $slice, 0, $app.Length)
        if ([BitConverter]::ToString($sha.ComputeHash($slice)).Replace('-', '') -eq $h1) { $found = $true; break }
    }
    $i++
}
Write-Host "SHA-256 do app: $h1"
if ($h1 -ne $h2) { throw "o PulsoPC.exe da pasta dist é diferente do montado" }
if (-not $found) { Write-Host "Aviso: não achei o app idêntico dentro do instalador (confira o build)." } else { Write-Host "O instalador leva exatamente este mesmo app." }
Compress-Archive -Path "$dist\PulsoPC\*" -DestinationPath "$dist\PulsoPC-$version-Windows.zip" -Force

# Pacote para amigos: instalador + desinstalador + guia, num .zip só.
# O desinstalador é o mesmo arquivo do instalador: com o nome "Desinstalar…" ele abre no modo remover.
$amigos = "$dist\Para-amigos"
if (Test-Path $amigos) { Remove-Item "$amigos\*" -Force }
New-Item -ItemType Directory -Force $amigos | Out-Null
Copy-Item $setup "$amigos\PulsoPC-Setup-$version.exe" -Force
Copy-Item $setup "$amigos\Desinstalar-PulsoPC.exe" -Force
Copy-Item "dist-files\COMO-INSTALAR.txt" "$amigos\COMO INSTALAR.txt" -Force
Compress-Archive -Path "$amigos\*" -DestinationPath "$dist\PulsoPC-$version-para-amigos.zip" -Force
Write-Host "Pacote para amigos: $dist\PulsoPC-$version-para-amigos.zip"

# Baixador (arquivo pequeno para mandar aos amigos): busca o instalador mais novo no GitHub.
# Só existe com -Repo, porque precisa saber de onde baixar.
if ($Repo) {
    Push-Location downloader
    $env:CARGO_TARGET_DIR = Join-Path $root "target\downloader"
    cargo build --release
    $code = $LASTEXITCODE
    Remove-Item Env:\CARGO_TARGET_DIR
    Pop-Location
    if ($code -ne 0) { throw "falha ao montar o baixador" }
    Copy-Item "target\downloader\release\pulso-baixador.exe" "$dist\Baixar-PulsoPC.exe" -Force
    Assinar "$dist\Baixar-PulsoPC.exe"
    Write-Host "Baixador: $dist\Baixar-PulsoPC.exe (mande este para os amigos)"
} else {
    Write-Warning "Sem -Repo o baixador para amigos não é montado."
}

Write-Host ""
Write-Host "Pronto em $dist"
Write-Host "Para publicar a atualização: crie uma Release v$version no GitHub e anexe $(Split-Path $setup -Leaf)."
if (-not $Pfx) { Write-Host "Aviso: sem certificado, os arquivos não foram assinados." }
