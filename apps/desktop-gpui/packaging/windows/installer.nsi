; Installs the app for the current user, without administrator rights.
; build.ps1 runs makensis with VERSION, FILE_VERSION, PROGRAMS (the folder with
; the built files), ICON and OUTPUT.
;
; It takes the place of the Electron version, which updates to it: it takes the
; arguments electron-updater uses (--updated skips the questions, --force-run
; starts the app afterwards) and uses the same folder and registry keys.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!define NAME "conduit"
; What electron-builder makes out of the name media.conduit.desktop.
!define ID "bbc8e518-6307-5d3a-a652-17798c6a6943"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"

Name "${NAME}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\conduit"
InstallDirRegKey HKCU "Software\${ID}" "InstallLocation"
BrandingText " "
VIProductVersion "${FILE_VERSION}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Conduit"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\conduit.exe"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInUpdate
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updated

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--updated" $1
  ${IfNot} ${Errors}
    StrCpy $Updated 1
    SetAutoClose true
  ${EndIf}
FunctionEnd

Function SkipInUpdate
  ${If} $Updated == 1
    Abort
  ${EndIf}
FunctionEnd

; Windows does not let a program's file be written while it runs. An app that is
; being updated is about to close, so give it 15 seconds.
!macro WaitFor PROGRAM
  StrCpy $0 0
  ${DoWhile} ${FileExists} "$INSTDIR\${PROGRAM}"
    ClearErrors
    FileOpen $1 "$INSTDIR\${PROGRAM}" a
    ${IfNot} ${Errors}
      FileClose $1
      ${ExitDo}
    ${EndIf}
    IntOp $0 $0 + 1
    ${If} $Updated != 1
    ${OrIf} $0 >= 30
      ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close ${NAME} to continue." /SD IDCANCEL IDCANCEL`
        SetErrorLevel 1
        Quit
      ${EndIf}
      StrCpy $0 0
    ${EndIf}
    Sleep 500
  ${Loop}
!macroend

; Runs the uninstaller of the Electron version at DIRECTORY, if there is one. It
; leaves the shortcuts when this version goes to the same folder.
!macro RemoveElectron ROOT MODE
  ReadRegStr $0 ${ROOT} "Software\${ID}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\resources\app.asar"
    DetailPrint "Removing the previous version"
    StrCpy $1 ""
    ${If} $0 == $INSTDIR
      StrCpy $1 "--keep-shortcuts"
    ${EndIf}
    InitPluginsDir
    ; From a copy, because it cannot delete itself while it runs.
    CopyFiles /SILENT "$0\Uninstall conduit.exe" "$PLUGINSDIR\uninstall.exe"
    ExecWait '"$PLUGINSDIR\uninstall.exe" /S /${MODE} --updated $1 _?=$0'
    Delete "$LOCALAPPDATA\@conduitdesktop-updater\installer.exe"
  ${EndIf}
!macroend

Section
  !insertmacro WaitFor "conduit.exe"
  !insertmacro WaitFor "conduit-p2p.exe"
  SetRegView 64
  !insertmacro RemoveElectron HKCU currentuser
  ; Installed for all users, it asks for administrator rights.
  !insertmacro RemoveElectron HKLM allusers
  SetRegView lastused
  SetOutPath "$INSTDIR"
  File "${PROGRAMS}\conduit.exe"
  File "${PROGRAMS}\conduit-p2p.exe"
  File "${PROGRAMS}\libmpv-2.dll"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; 0.1.7 wrote them with a capital, which writing to them again does not change.
  Rename "$SMPROGRAMS\Conduit.lnk" "$SMPROGRAMS\${NAME}.lnk"
  Rename "$DESKTOP\Conduit.lnk" "$DESKTOP\${NAME}.lnk"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\conduit.exe"
  ; Whoever deleted it does not get it back with every update.
  ${If} $Updated != 1
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\conduit.exe"
  ${EndIf}

  WriteRegStr HKCU "Software\${ID}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\conduit.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Conduit"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" "$0"

  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "--force-run" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\conduit.exe"'
  ${EndIf}
SectionEnd

; Leaves the settings and the sign-in in %LOCALAPPDATA%\conduit-gpui.
Section "Uninstall"
  !insertmacro WaitFor "conduit.exe"
  !insertmacro WaitFor "conduit-p2p.exe"
  Delete "$INSTDIR\conduit.exe"
  Delete "$INSTDIR\conduit-p2p.exe"
  Delete "$INSTDIR\libmpv-2.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "Software\${ID}"
SectionEnd
