; Öğretmen konsolu. Sessiz kurulum: Kursu-Ogretmen.exe /S
Unicode True
!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\SinifYonetimKonsol"
!define WEBVIEW "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "Kürsü"
OutFile "..\dagitim\Kursu-Ogretmen.exe"
InstallDir "$PROGRAMFILES64\SinifYonetimKonsol"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ShowInstDetails nevershow

!define MUI_ICON "..\crates\konsol\icons\icon.ico"
!define MUI_UNICON "..\crates\konsol\icons\icon.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Turkish"

VIProductVersion "0.4.1.0"
VIAddVersionKey /LANG=1055 "ProductName" "Kürsü"
VIAddVersionKey /LANG=1055 "FileDescription" "Kürsü öğretmen konsolu kurulumu"
VIAddVersionKey /LANG=1055 "FileVersion" "0.4.1"
VIAddVersionKey /LANG=1055 "LegalCopyright" ""

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Bu program 64 bit Windows 10 veya 11 gerektirir." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  dene:
  ClearErrors
  SetOverwrite try
  File "/oname=sinif-konsol.exe" "..\target\release\konsol.exe"
  ${If} ${Errors}
  ${AndIf} ${Silent}
    ; Program kendini güncelliyor: çalışan dosya silinemez ama adı değişir. Program sonra yeniden açılır.
    Delete "$INSTDIR\sinif-konsol.eski.exe"
    ClearErrors
    Rename "$INSTDIR\sinif-konsol.exe" "$INSTDIR\sinif-konsol.eski.exe"
    File "/oname=sinif-konsol.exe" "..\target\release\konsol.exe"
    ${If} ${Errors}
      Rename "$INSTDIR\sinif-konsol.eski.exe" "$INSTDIR\sinif-konsol.exe"
      SetErrors
    ${EndIf}
  ${EndIf}
  ${If} ${Errors}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Kürsü açık. Kapatıp yeniden deneyin." /SD IDCANCEL IDRETRY dene
    SetErrorLevel 2
    Abort
  ${EndIf}
  Delete /REBOOTOK "$INSTDIR\sinif-konsol.eski.exe"
  WriteUninstaller "$INSTDIR\kaldir.exe"
  ; Programın eski adı.
  Delete "$SMPROGRAMS\Sınıf Yönetim.lnk"
  Delete "$DESKTOP\Sınıf Yönetim.lnk"
  CreateShortcut "$SMPROGRAMS\Kürsü.lnk" "$INSTDIR\sinif-konsol.exe"
  CreateShortcut "$DESKTOP\Kürsü.lnk" "$INSTDIR\sinif-konsol.exe"
  ; Güvenlik duvarı sorusuna "İptal" denmişse Windows engelleme kuralı bırakır; önce o silinir.
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name=all program="$INSTDIR\sinif-konsol.exe"'
  Pop $0
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="Sinif Yonetim" dir=in action=allow program="$INSTDIR\sinif-konsol.exe" protocol=UDP localport=47110,47111 profile=any remoteip=LocalSubnet,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "Güvenlik duvarı kuralı eklenemedi. Öğrenciler bağlanamazsa UDP 47110 ve 47111 bağlantı noktalarına izin verin." /SD IDOK
  ${EndIf}
  WriteRegStr HKLM "${UNINST}" "DisplayName" "Kürsü"
  WriteRegStr HKLM "${UNINST}" "DisplayVersion" "0.4.1"
  WriteRegStr HKLM "${UNINST}" "DisplayIcon" "$INSTDIR\sinif-konsol.exe"
  WriteRegStr HKLM "${UNINST}" "UninstallString" '"$INSTDIR\kaldir.exe"'
  WriteRegStr HKLM "${UNINST}" "QuietUninstallString" '"$INSTDIR\kaldir.exe" /S'
  WriteRegDWORD HKLM "${UNINST}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST}" "NoRepair" 1
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${WEBVIEW}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "SOFTWARE\${WEBVIEW}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_ICONEXCLAMATION "Bu bilgisayarda Microsoft Edge WebView2 yok. Program açılmazsa Microsoft'un sitesinden WebView2 Runtime'ı kurun." /SD IDOK
  ${EndIf}
SectionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Section Uninstall
  ClearErrors
  Delete "$INSTDIR\sinif-konsol.exe"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Kürsü açık. Kapatıp yeniden deneyin." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="Sinif Yonetim"'
  Pop $0
  Delete "$SMPROGRAMS\Kürsü.lnk"
  Delete "$DESKTOP\Kürsü.lnk"
  Delete "$INSTDIR\sinif-konsol.eski.exe"
  Delete "$INSTDIR\kaldir.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${UNINST}"
  ; Sınıf anahtarı ve cihaz listesi bilerek kalır: silinirse bütün öğrenciler yeniden kaydolmalı.
  MessageBox MB_ICONINFORMATION "Sınıf bilgileriniz silinmedi. Yeniden kurarsanız kaldığınız yerden sürer." /SD IDOK
SectionEnd
