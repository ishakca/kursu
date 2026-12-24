; Öğrenci programı. Sessiz kurulum: Kursu-Ogrenci.exe /S [/KAYIT=C:\yol\kayit.json]
; Dosya verilmezse ilk kurulumda programın yanındaki kayit.json kullanılır, o da yoksa öğretmen ağda
; aranır (sessiz kurulumda aranmaz: kodu karşılaştıracak kişi yoktur). Güncellemede sınıf değişmez.
Unicode True
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include x64.nsh
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\SinifYonetimOgrenci"

Name "Kürsü Öğrenci"
OutFile "..\dagitim\Kursu-Ogrenci.exe"
; SYSTEM servisi çalıştıracağı için klasör sabittir: öğrencinin yazabildiği bir yer seçilemez.
InstallDir "$PROGRAMFILES64\SinifYonetim"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ShowInstDetails nevershow

Var Kayit
Var Kutu
Var Guncelleme
Var Bulundu

!define MUI_ICON "..\crates\konsol\icons\icon.ico"
!define MUI_UNICON "..\crates\konsol\icons\icon.ico"
!define MUI_ABORTWARNING
Page custom KayitSayfasi KayitDenetle
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Turkish"

VIProductVersion "0.4.0.0"
VIAddVersionKey /LANG=1055 "ProductName" "Kürsü Öğrenci"
VIAddVersionKey /LANG=1055 "FileDescription" "Kürsü Öğrenci kurulumu"
VIAddVersionKey /LANG=1055 "FileVersion" "0.4.0"
VIAddVersionKey /LANG=1055 "LegalCopyright" ""

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Bu program 64 bit Windows 10 veya 11 gerektirir." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  ${If} ${FileExists} "$INSTDIR\servis.exe"
  ${AndIf} ${FileExists} "$APPDATA\SinifYonetim\kayit.json"
    StrCpy $Guncelleme 1
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/KAYIT=" $Kayit
  ; Güncellemede kendiliğinden alınmaz: klasöre bırakılmış sahte dosya bilgisayarı başka sınıfa bağlardı.
  ${If} ${Errors}
  ${AndIf} $Guncelleme != 1
  ${AndIf} ${FileExists} "$EXEDIR\kayit.json"
    StrCpy $Kayit "$EXEDIR\kayit.json"
  ${EndIf}
FunctionEnd

Function KayitSayfasi
  !insertmacro MUI_HEADER_TEXT "Öğretmene bağlan" "Öğretmen bilgisayarı aynı ağda kendiliğinden bulunur."
  nsDialogs::Create 1018
  Pop $0
  ${If} $Guncelleme == 1
    ${NSD_CreateLabel} 0 0 100% 24u "Bu bilgisayarda program zaten kurulu. Aynı sınıfta kalacaksa kutuyu boş bırakın."
  ${Else}
    ${NSD_CreateLabel} 0 0 100% 40u "1. Öğretmen bilgisayarında Kürsü'yü açıp Bilgisayar ekle'ye basın.$\r$\n2. Burada Kur'a basın ve birkaç saniye bekleyin.$\r$\n3. Çıkan kod iki ekranda aynıysa onaylayın."
  ${EndIf}
  Pop $0
  ${NSD_CreateLabel} 0 62u 100% 10u "Kayıt dosyanız varsa seçin (isteğe bağlı):"
  Pop $0
  ${NSD_CreateFileRequest} 0 74u 75% 13u "$Kayit"
  Pop $Kutu
  ${NSD_CreateBrowseButton} 78% 74u 22% 13u "Gözat..."
  Pop $0
  ${NSD_OnClick} $0 KayitSec
  nsDialogs::Show
FunctionEnd

Function KayitSec
  Pop $0
  nsDialogs::SelectFileDialog open "" "Kayıt dosyası|*.json"
  Pop $0
  ${If} $0 != ""
    ${NSD_SetText} $Kutu $0
  ${EndIf}
FunctionEnd

Function KayitDenetle
  ${NSD_GetText} $Kutu $Kayit
  ${If} $Kayit == ""
  ${AndIf} $Guncelleme == 1
    Return
  ${EndIf}
  ${If} $Kayit == ""
    Call OgretmenBul
    Return
  ${EndIf}
  ${IfNot} ${FileExists} "$Kayit"
    MessageBox MB_ICONEXCLAMATION "Kayıt dosyası bulunamadı."
    Abort
  ${EndIf}
FunctionEnd

; Sınıf dosyasını ağdaki öğretmenden alır. Kodu bu ekrandaki kişi de onaylamadan kullanılmaz:
; öğretmenmiş gibi yanıt veren başka bir bilgisayar olabilir.
Function OgretmenBul
  InitPluginsDir
  File "/oname=$PLUGINSDIR\servis.exe" "..\target\release\servis.exe"
  Delete "$PLUGINSDIR\sonuc.txt"
  nsExec::ExecToStack '"$PLUGINSDIR\servis.exe" bul "$PLUGINSDIR"'
  Pop $0
  Pop $1
  StrCpy $3 ""
  ClearErrors
  FileOpen $2 "$PLUGINSDIR\sonuc.txt" r
  ${IfNot} ${Errors}
    FileReadUTF16LE $2 $3
    FileClose $2
  ${EndIf}
  ${If} $0 != 0
  ${OrIf} $3 == ""
    MessageBox MB_ICONEXCLAMATION "Öğretmene bağlanılamadı.$\r$\n$\r$\n$3"
    Abort
  ${EndIf}
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Kod:  $3$\r$\n$\r$\nÖğretmen ekranında da aynı kod var mı?$\r$\n$\r$\nAynıysa Evet'e basın, sonra öğretmen ekranında Onayla'ya basın. Farklıysa ya da kod çıkmadıysa Hayır'a basın." IDYES ayni
  Delete "$PLUGINSDIR\kayit.json"
  Abort
  ayni:
  StrCpy $Kayit "$PLUGINSDIR\kayit.json"
  StrCpy $Bulundu 1
FunctionEnd

Function Hata
  Pop $1
  MessageBox MB_ICONSTOP "Kurulum tamamlanamadı.$\r$\n$1" /SD IDOK
  SetErrorLevel 2
  Abort
FunctionEnd

Section
  ; Sessiz kurulumda sayfa gösterilmez; aynı denetim burada.
  ${If} $Kayit == ""
  ${AndIf} $Guncelleme != 1
    Push "Kayıt dosyası verilmedi."
    Call Hata
  ${EndIf}
  InitPluginsDir
  File "/oname=$PLUGINSDIR\servis.exe" "..\target\release\servis.exe"
  ; Bozuk dosya, çalışan servis silinmeden önce anlaşılmalı.
  StrCpy $2 $Kayit
  ${If} $2 == ""
    StrCpy $2 "$APPDATA\SinifYonetim\kayit.json"
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\servis.exe" denetle "$2"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Push "Kayıt dosyası bulunamadı veya bozuk. Öğretmen konsolundan yeniden kaydedip o dosyayı seçin."
    Call Hata
  ${EndIf}
  ; Çalışan servis kendi dosyalarını kilitler. Yenisiyle durdurulur; eskisi bozuk olabilir.
  nsExec::ExecToStack '"$PLUGINSDIR\servis.exe" durdur'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Push "Eski servis durdurulamadı. Bilgisayarı yeniden başlatıp tekrar deneyin."
    Call Hata
  ${EndIf}
  SetOutPath "$INSTDIR"
  ; Servis durduktan sonra süreçlerin kapanması biraz sürebilir.
  SetOverwrite try
  StrCpy $4 0
  kopyala:
  ClearErrors
  File "..\target\release\servis.exe"
  File "..\target\release\ajan.exe"
  ${If} ${Errors}
    IntOp $4 $4 + 1
    ${If} $4 < 20
      Sleep 500
      Goto kopyala
    ${EndIf}
    ; Güncelleme olmadıysa bilgisayar servissiz kalmasın.
    nsExec::ExecToStack '"$INSTDIR\servis.exe" kur'
    Pop $0
    Pop $1
    Push "Program dosyaları değiştirilemedi. Bilgisayarı yeniden başlatıp tekrar deneyin."
    Call Hata
  ${EndIf}
  WriteUninstaller "$INSTDIR\kaldir.exe"
  WriteRegStr HKLM "${UNINST}" "DisplayName" "Kürsü Öğrenci"
  WriteRegStr HKLM "${UNINST}" "DisplayVersion" "0.4.0"
  WriteRegStr HKLM "${UNINST}" "DisplayIcon" "$INSTDIR\kaldir.exe"
  WriteRegStr HKLM "${UNINST}" "UninstallString" '"$INSTDIR\kaldir.exe"'
  WriteRegStr HKLM "${UNINST}" "QuietUninstallString" '"$INSTDIR\kaldir.exe" /S'
  WriteRegDWORD HKLM "${UNINST}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST}" "NoRepair" 1
  ${If} $Kayit == ""
    nsExec::ExecToStack '"$INSTDIR\servis.exe" kur'
  ${Else}
    nsExec::ExecToStack '"$INSTDIR\servis.exe" kur "$Kayit"'
  ${EndIf}
  Pop $0
  Pop $1
  ${If} $0 != 0
    Push "Servis kurulamadı. Kayıt dosyasının doğru olduğunu denetleyin; ayrıntı için yönetici komut satırında servis.exe kur komutunu çalıştırın."
    Call Hata
  ${EndIf}
  ${If} $Bulundu == 1
    MessageBox MB_ICONINFORMATION "Kuruldu. Öğretmen ekranında Onayla'ya basınca bu bilgisayar birkaç saniyede listede görünür."
  ${ElseIfNot} ${Silent}
    nsExec::ExecToStack '"$INSTDIR\servis.exe" durum-yaz "$PLUGINSDIR\durum.txt"'
    Pop $0
    Pop $1
    ClearErrors
    FileOpen $2 "$PLUGINSDIR\durum.txt" r
    FileReadUTF16LE $2 $3
    FileClose $2
    MessageBox MB_ICONINFORMATION "$3$\r$\n$\r$\nKod gösteriliyorsa öğretmen konsolundaki kodla aynı olduğunu denetleyip orada onaylayın."
  ${EndIf}
SectionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Section Uninstall
  nsExec::ExecToStack '"$INSTDIR\servis.exe" kaldir'
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Servis kaldırılamadı. Bilgisayarı yeniden başlatıp tekrar deneyin." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  Delete "$INSTDIR\servis.exe"
  Delete "$INSTDIR\ajan.exe"
  Delete "$INSTDIR\kaldir.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${UNINST}"
SectionEnd
