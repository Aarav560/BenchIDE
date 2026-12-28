; Added to the installer that Tauri writes. The work is done by `bench-app.exe --before-uninstall`, in leave.rs:
; it takes BenchIDE out of Claude Desktop's settings and, with --keep-work, copies sketches and modules to Documents.
; Exit codes: 0 nothing to keep, 10 copied, anything else failed.
Var WorkKept

!macro NSIS_HOOK_POSTINSTALL
  ${If} $NoShortcutMode <> 1
    CreateShortcut "$SMPROGRAMS\Uninstall ${PRODUCTNAME}.lnk" "$INSTDIR\uninstall.exe"
  ${EndIf}
  ; Versions up to 0.4.0 brought these.
  Delete "$INSTDIR\arduino-cli.exe"
  Delete "$INSTDIR\arduino-language-server.exe"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $WorkKept 0
  ${If} $UpdateMode <> 1
    ; The app must be closed first, so that everything it knows is on the disk.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ClearErrors
    ${If} $DeleteAppDataCheckboxState = 1
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --before-uninstall --keep-work' $WorkKept
      ${If} ${Errors}
        StrCpy $WorkKept 1
      ${EndIf}
      ${If} $WorkKept <> 0
      ${AndIf} $WorkKept <> 10
        ; Nothing may be deleted that was not copied.
        StrCpy $DeleteAppDataCheckboxState 0
      ${EndIf}
    ${Else}
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --before-uninstall'
    ${EndIf}
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    Delete "$SMPROGRAMS\Uninstall ${PRODUCTNAME}.lnk"
    ; Compiled files, which can always be made again.
    RmDir /r "$LOCALAPPDATA\BenchIDE-build"
    ${If} $PassiveMode <> 1
      ${If} $WorkKept = 10
        MessageBox MB_OK|MB_ICONINFORMATION "Your sketches and modules were copied to a ${PRODUCTNAME} folder in Documents before the application data was deleted." /SD IDOK
      ${ElseIf} $WorkKept <> 0
        MessageBox MB_OK|MB_ICONEXCLAMATION "Your sketches and modules could not be copied to Documents, so the application data was not deleted. It is in $APPDATA\${BUNDLEID}." /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
