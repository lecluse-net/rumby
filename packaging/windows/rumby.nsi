Unicode true
Name "Rumby"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Rumby"
InstallDirRegKey HKCU "Software\Rumby" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show
BrandingText "Rumby"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1036 "ProductName" "Rumby"
VIAddVersionKey /LANG=1036 "FileDescription" "Installateur de Rumby"
VIAddVersionKey /LANG=1036 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1036 "FileVersion" "${VERSION}"

!include "MUI2.nsh"
!include "x64.nsh"

!define MUI_ICON "..\..\assets\rumby.ico"
!define MUI_UNICON "..\..\assets\rumby.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\rumby.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "gui"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "Rumby nécessite Windows 64 bits."
        Abort
    ${EndIf}
FunctionEnd

Section "Rumby"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File "..\..\LICENSE"
    File "..\..\NOTICE.txt"
    File "${ORT_DIR}\lib\onnxruntime.dll"
    File /oname=ONNX-LICENSE.txt "${ORT_DIR}\LICENSE"
    File /oname=ONNX-ThirdPartyNotices.txt "${ORT_DIR}\ThirdPartyNotices.txt"
    File /oname=rumby.exe "${RUMBY_BIN}"
    File "..\..\assets\rumby.ico"
    SetOutPath "$INSTDIR\tools"
    File "${FFMPEG_DIR}\bin\ffmpeg.exe"
    File "${FFMPEG_DIR}\bin\ffprobe.exe"
    File /oname=FFmpeg-LICENSE.txt "${FFMPEG_DIR}\LICENSE"
    File /oname=FFmpeg-README.txt "${FFMPEG_DIR}\README.txt"
    File "FFmpeg-source.txt"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateDirectory "$SMPROGRAMS\Rumby"
    CreateShortCut "$SMPROGRAMS\Rumby\Rumby.lnk" "$INSTDIR\rumby.exe" "gui" "$INSTDIR\rumby.ico"
    CreateShortCut "$SMPROGRAMS\Rumby\Désinstaller Rumby.lnk" "$INSTDIR\Uninstall.exe"
    WriteRegStr HKCU "Software\Rumby" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "DisplayName" "Rumby"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "Publisher" "Rumby"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "DisplayIcon" "$INSTDIR\rumby.ico"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "NoModify" 1
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    Delete "$SMPROGRAMS\Rumby\Rumby.lnk"
    Delete "$SMPROGRAMS\Rumby\Désinstaller Rumby.lnk"
    RMDir "$SMPROGRAMS\Rumby"
    Delete "$INSTDIR\tools\ffmpeg.exe"
    Delete "$INSTDIR\tools\ffprobe.exe"
    Delete "$INSTDIR\tools\FFmpeg-LICENSE.txt"
    Delete "$INSTDIR\tools\FFmpeg-README.txt"
    Delete "$INSTDIR\tools\FFmpeg-source.txt"
    RMDir "$INSTDIR\tools"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\NOTICE.txt"
    Delete "$INSTDIR\rumby.ico"
    Delete "$INSTDIR\onnxruntime.dll"
    Delete "$INSTDIR\ONNX-LICENSE.txt"
    Delete "$INSTDIR\ONNX-ThirdPartyNotices.txt"
    Delete "$INSTDIR\rumby.exe"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "Software\Rumby"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rumby"
SectionEnd
