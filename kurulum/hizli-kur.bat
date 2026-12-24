@echo off
rem Hizli kurulum: Kursu-Ogretmen.exe, Kursu-Ogrenci.exe ve kayit.json ile ayni klasorde durmali.
rem Dosya Windows-1254 kodlamasindadir: cmd, UTF-8 Turkce harflerde satirlari kaydirir.
chcp 1254 >nul
title Kürsü kurulumu
setlocal
set "KUR=%~f0"
fltmc >nul 2>&1
if errorlevel 1 (
  echo Yönetici izni isteniyor, açýlan pencerede Evet'e basýn...
  powershell -NoProfile -Command "try { Start-Process -FilePath $env:KUR -Verb RunAs -ErrorAction Stop } catch { exit 1 }"
  if errorlevel 1 (
    echo Yönetici izni verilmedi, kurulum yapýlmadý.
    pause
  )
  exit /b
)

echo.
echo   KÜRSÜ HIZLI KURULUM
echo.
echo   1 - Bu bir ÖÐRENCÝ bilgisayarý
echo   2 - Bu ÖÐRETMEN bilgisayarý
echo   3 - Vazgeç
echo.
choice /c 123 /n /m "  1, 2 veya 3'e basýn: "
if errorlevel 3 exit /b
if errorlevel 2 goto ogretmen

set "SERVIS=%ProgramFiles%\SinifYonetim\servis.exe"
if not exist "%SERVIS%" if not exist "%~dp0kayit.json" (
  echo.
  echo   kayit.json bulunamadý.
  echo   Öðretmen konsolunda Bilgisayar ekle, sonra Kayýt dosyasýný kaydet'e basýn.
  echo   Dosyayý bu klasöre koyup yeniden deneyin.
  goto son
)
if not exist "%~dp0Kursu-Ogrenci.exe" goto eksik
echo   Kuruluyor, bekleyin...
start "" /wait "%~dp0Kursu-Ogrenci.exe" /S
if errorlevel 1 goto hata
echo.
echo   KURULDU.
"%SERVIS%" durum
echo.
echo   Onay kodu çýktýysa öðretmen konsolundaki kodla ayný olduðunu denetleyip orada onaylayýn.
goto son

:ogretmen
if not exist "%~dp0Kursu-Ogretmen.exe" goto eksik
echo   Kuruluyor, bekleyin...
start "" /wait "%~dp0Kursu-Ogretmen.exe" /S
if errorlevel 1 goto hata
echo.
echo   KURULDU. Masaüstündeki Kürsü simgesine çift týklayýn.
goto son

:eksik
echo.
echo   Kurulum dosyasý bulunamadý. Bat dosyasýný kurulum dosyalarýyla ayný klasörde tutun.
goto son

:hata
echo.
echo   KURULAMADI. Kürsü açýksa kapatýn, kayit.json dosyasýný denetleyin.
echo   Olmazsa bilgisayarý yeniden baþlatýp bir daha deneyin.

:son
echo.
pause
