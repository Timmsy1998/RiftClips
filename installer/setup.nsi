Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor zlib
!include "MUI2.nsh"
!include "x64.nsh"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RiftClipsRust"
Name "RiftClips"
OutFile "..\dist\RiftClips-${VERSION}-windows-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\RiftClips Rust"
BrandingText "RiftClips  /  ${VERSION}     "
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "RiftClips"
VIAddVersionKey "FileDescription" "RiftClips Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "RiftClips contributors"
!define MUI_ICON "..\assets\mark.ico"
!define MUI_UNICON "..\assets\mark.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\assets\setup.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH FitControl
!define MUI_BGCOLOR "15171D"
!define MUI_TEXTCOLOR "F3F4EF"
!define MUI_WELCOMEPAGE_TITLE "Install RiftClips"
!define MUI_WELCOMEPAGE_TEXT "League highlights, saved locally.$\r$\n$\r$\nSetup will install RiftClips ${VERSION} for your Windows account and add a Start menu shortcut.$\r$\n$\r$\nIncludes FFmpeg and Coach. Coach downloads a 2.5 GB AI model when idle. Turn it off in Settings > Coaching.$\r$\n$\r$\nQuit RiftClips before updating."
!define MUI_WELCOMEPAGE_BUTTON "Install"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "RiftClips is ready"
!define MUI_FINISHPAGE_TEXT "Open Settings to connect OBS and save your first test replay."
!define MUI_FINISHPAGE_RUN "$INSTDIR\riftclips.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "RiftClips needs 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "..\dist\riftclips.exe"
  File "..\LICENSE"
  File "..\README.md"
  File "..\CONTRIBUTING.md"
  File "..\RELEASING.md"
  File "..\SECURITY.md"
  File "..\COACHING.md"
  File "llama-LICENSE.txt"
  File "..\target\llama-b13918-bin-win-cpu-x64.zip"
  SetOutPath "$INSTDIR\assets"
  File "..\assets\mark.png"
  SetOutPath "$INSTDIR"
  SetOutPath "$INSTDIR\media"
  File "..\target\media\ffmpeg.exe"
  File "..\target\media\ffplay.exe"
  File "..\target\media\LICENSE"
  File "..\target\media\README.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ClearErrors
  CreateShortcut "$SMPROGRAMS\RiftClips.lnk" "$INSTDIR\riftclips.exe"
  IfErrors +2
    Delete "$SMPROGRAMS\RiftClips (Rust).lnk"
  WriteRegStr HKCU "${APPKEY}" "DisplayName" "RiftClips"
  WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\riftclips.exe"
  WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\riftclips.exe"
  IfErrors 0 +3
    MessageBox MB_ICONSTOP "Quit RiftClips before uninstalling."
    Abort
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "RiftClips"
  ${If} $0 == '"$INSTDIR\riftclips.exe"'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "RiftClips"
  ${EndIf}
  Delete "$INSTDIR\media\ffmpeg.exe"
  Delete "$INSTDIR\media\ffplay.exe"
  Delete "$INSTDIR\media\LICENSE"
  Delete "$INSTDIR\media\README.txt"
  RMDir "$INSTDIR\media"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\CONTRIBUTING.md"
  Delete "$INSTDIR\RELEASING.md"
  Delete "$INSTDIR\SECURITY.md"
  Delete "$INSTDIR\COACHING.md"
  Delete "$INSTDIR\llama-LICENSE.txt"
  Delete "$INSTDIR\llama-b13918-bin-win-cpu-x64.zip"
  Delete "$INSTDIR\assets\mark.png"
  RMDir "$INSTDIR\assets"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\RiftClips.lnk"
  Delete "$SMPROGRAMS\RiftClips (Rust).lnk"
  DeleteRegKey HKCU "${APPKEY}"
  RMDir "$INSTDIR"
SectionEnd
