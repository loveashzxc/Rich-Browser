; The template deletes a ticked profile with RMDir /r, which goes through a
; folder link and deletes what it points at. rd removes such a link alone, so
; these hooks delete the profile instead: the first takes the job from the
; template, the second does it once the browser is closed and its files are
; gone. An uninstall that stops before that leaves the profile whole.
; A silent uninstall has no checkbox and keeps the profile. The window that
; asks instead (crates/rich-setup) passes the answer as /DELETEDATA.
; One entry at a time, because the profile folder may itself be a link, and
; then its content has to go too.
!macro RICH_DELETE_PROFILE path
  Push $0
  Push $1
  Push $2
  FindFirst $1 $0 "${path}\*.*"
  ${DoWhile} $0 != ""
    ${If} $0 != "."
    ${AndIf} $0 != ".."
      ${If} ${FileExists} "${path}\$0\*.*"
        nsExec::Exec '"$SYSDIR\cmd.exe" /d /s /c "rd /s /q "${path}\$0""'
        Pop $2
      ${Else}
        Delete "${path}\$0"
        RMDir "${path}\$0"
      ${EndIf}
    ${EndIf}
    FindNext $1 $0
  ${Loop}
  FindClose $1
  RMDir "${path}"
  Pop $2
  Pop $1
  Pop $0
!macroend

!define RICH_PROFILE_TAKEN 2
!macro NSIS_HOOK_PREUNINSTALL
  Push $0
  ClearErrors
  ${GetOptions} $CMDLINE "/DELETEDATA" $0
  ${IfNot} ${Errors}
    StrCpy $DeleteAppDataCheckboxState 1
  ${EndIf}
  ClearErrors
  Pop $0
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    StrCpy $DeleteAppDataCheckboxState ${RICH_PROFILE_TAKEN}
  ${EndIf}
!macroend

; Rich Browser registers itself as a browser per user when asked to become the
; default (desktop/src/default_browser/windows.rs), under names taken from its
; product name so every identity has its own. Uninstalling removes only this
; product's registration so Default apps never lists a browser that is gone.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    Push $R0
    Push $R1
    ; The URL class is the one this product's capabilities name, and only while
    ; it is still the class Rich Browser wrote for it.
    ReadRegStr $R0 HKCU "Software\Clients\StartMenuInternet\${PRODUCTNAME}\Capabilities\URLAssociations" "https"
    ${If} $R0 != ""
      ReadRegStr $R1 HKCU "Software\Classes\$R0" ""
      ${If} $R1 == "${PRODUCTNAME} Web Page"
        DeleteRegKey HKCU "Software\Classes\$R0"
      ${EndIf}
    ${EndIf}
    DeleteRegKey HKCU "Software\Clients\StartMenuInternet\${PRODUCTNAME}"
    DeleteRegValue HKCU "Software\RegisteredApplications" "${PRODUCTNAME}"
    ; Windows keeps the on/off state of the login entry, which the installer
    ; template removes, in a second value.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
    Pop $R1
    Pop $R0
  ${EndIf}
  ${If} $DeleteAppDataCheckboxState = ${RICH_PROFILE_TAKEN}
    ; The remembered folder and language go with the profile, as in the template.
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
    !insertmacro RICH_DELETE_PROFILE "$APPDATA\${BUNDLEID}"
    !insertmacro RICH_DELETE_PROFILE "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
!macroend

; Versions 1.1.3 and 1.1.4 named another publisher, and the remembered folder
; lies under that name. Without a folder of its own yet, and unless the command
; line names one with /D=, this installer goes where that version is. NSIS
; cuts /D= out of $CMDLINE, so the whole line comes from Windows.
!define RICH_OLD_MANUKEY "Software\Rich"
!define RICH_OLD_PRODUCTKEY "${RICH_OLD_MANUKEY}\${PRODUCTNAME}"
!macro RICH_RESTORE_OLD_FOLDER
  Push $0
  Push $1
  ReadRegStr $0 HKCU "${MANUPRODUCTKEY}" ""
  ${If} $0 == ""
    ReadRegStr $0 HKCU "${RICH_OLD_PRODUCTKEY}" ""
    System::Call 'kernel32::GetCommandLineW()w.r1'
    ${StrLoc} $1 $1 " /D=" ">"
    ${If} $0 != ""
    ${AndIf} $1 == ""
      StrCpy $INSTDIR $0
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
!macroend

; With a window, RichKeepInstalled has done this before the folder page.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${Silent}
    !insertmacro RICH_RESTORE_OLD_FOLDER
    SetOutPath $INSTDIR
  ${EndIf}
!macroend

; A silent install skips the page that stores the language, and an uninstaller
; that finds none stored asks for it in a window of its own.
;
; The window around this installer (crates/rich-setup) runs it silently. /NS
; leaves out every shortcut; with /STARTMENU only the desktop stays without one.
; When the window itself was packed with the browser (scripts/build-setup.mjs),
; Windows opens it to uninstall, and uninstall.exe /S stays the quiet way.
!define RICH_REMOVE_WINDOW "$INSTDIR\RichBrowser-Remove.exe"
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "Installer Language" $LANGUAGE
  DeleteRegKey HKCU "${RICH_OLD_PRODUCTKEY}"
  DeleteRegKey /ifempty HKCU "${RICH_OLD_MANUKEY}"
  Push $0
  ClearErrors
  ${GetOptions} $CMDLINE "/STARTMENU" $0
  ${IfNot} ${Errors}
  ${AndIf} $NoShortcutMode = 1
    StrCpy $NoShortcutMode 0
    Call CreateOrUpdateStartMenuShortcut
    StrCpy $NoShortcutMode 1
  ${EndIf}
  ClearErrors
  Pop $0
  ${If} ${FileExists} "${RICH_REMOVE_WINDOW}"
    WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"${RICH_REMOVE_WINDOW}$\""
    WriteRegStr SHCTX "${UNINSTKEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  ${EndIf}
!macroend

; Over an older version the wizard offers to uninstall it first, and the
; template selects that. It would drop the pinned shortcuts and the browser
; registration, so installing over the older version is selected instead.
; windows/installer-languages/English.nsh inserts this: the template includes
; it after it declares $ReinstallPageCheck.
!define MUI_CUSTOMFUNCTION_GUIINIT RichKeepInstalled
!macro RICH_KEEP_INSTALLED
  Function RichKeepInstalled
    !insertmacro RICH_RESTORE_OLD_FOLDER
    Push $0
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $0
      ${If} $0 = 1
        StrCpy $ReinstallPageCheck 2
      ${EndIf}
    ${EndIf}
    Pop $0
  FunctionEnd
!macroend
