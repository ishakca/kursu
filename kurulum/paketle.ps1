# Kurulum dosyalarını üretir: dagitim\Kursu-Ogretmen.exe ve dagitim\Kursu-Ogrenci.exe
# Gerekli: Rust (msvc), araclar\nsis-3.13 ve araclar\nasm-3.02 (bkz. KILAVUZ.md, "Kaynaktan derleme")
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
# NASM yoksa derleme uyarmadan sürer, görüntü sıkıştırma birkaç kat yavaşlar.
if (-not (Test-Path araclar\nasm-3.02\nasm.exe)) { throw 'araclar\nasm-3.02 yok' }
# Program herkese dağıtılır; derleyenin kullanıcı klasörü içine yazılmasın.
$yol = "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$env:USERPROFILE=~']"
cargo build --config $yol --release -p servis -p ajan -p konsol --features konsol/yayin
if ($LASTEXITCODE) { throw 'Derleme başarısız' }
New-Item -ItemType Directory -Force dagitim | Out-Null
foreach ($n in 'ogrenci', 'ogretmen') {
    & araclar\nsis-3.13\makensis.exe /INPUTCHARSET UTF8 /V2 "kurulum\$n.nsi"
    if ($LASTEXITCODE) { throw "$n paketi oluşturulamadı" }
}
Copy-Item kurulum\hizli-kur.bat dagitim
Get-ChildItem dagitim\*.exe | ForEach-Object { '{0}  {1:N1} MB  {2}' -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_).Hash }
