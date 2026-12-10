Unicode true

!include "x64.nsh"

!ifndef VERSION
  !define VERSION "0.2.2"
!endif
!ifndef ICON
  !define ICON "datas/icons/favicon.ico"
!endif
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Spinorama"
!define PROTOCOL_KEY "Software\Classes\spinorama"
!define OPEN_COMMAND '"$INSTDIR\spinorama.exe" --open "%1"'

Name "Spinorama"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Spinorama"
RequestExecutionLevel user
Icon "${ICON}"
UninstallIcon "${ICON}"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "Spinorama requires 64-bit Windows." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
FunctionEnd

Section "Spinorama"
    SetOutPath "$INSTDIR"
    File /oname=spinorama.exe "${BINARY}"
    File /oname=Spinorama.ico "${ICON}"
    WriteUninstaller "$INSTDIR\Uninstall.exe"

    CreateShortCut "$SMPROGRAMS\Spinorama.lnk" "$INSTDIR\spinorama.exe" "" "$INSTDIR\Spinorama.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Spinorama"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Spinorama"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Spinorama.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

    WriteRegStr HKCU "${PROTOCOL_KEY}" "" "URL:Spinorama"
    WriteRegStr HKCU "${PROTOCOL_KEY}" "URL Protocol" ""
    WriteRegStr HKCU "${PROTOCOL_KEY}\DefaultIcon" "" "$INSTDIR\Spinorama.ico"
    WriteRegStr HKCU "${PROTOCOL_KEY}\shell\open\command" "" '${OPEN_COMMAND}'
SectionEnd

Section "Uninstall"
    ClearErrors
    Delete "$INSTDIR\spinorama.exe"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "Close Spinorama before uninstalling it." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}

    ReadRegStr $0 HKCU "${PROTOCOL_KEY}\shell\open\command" ""
    ${If} $0 == '${OPEN_COMMAND}'
        DeleteRegKey HKCU "${PROTOCOL_KEY}"
    ${EndIf}
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 == $INSTDIR
        DeleteRegKey HKCU "${UNINSTALL_KEY}"
        Delete "$SMPROGRAMS\Spinorama.lnk"
    ${EndIf}
    Delete "$INSTDIR\Spinorama.ico"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
