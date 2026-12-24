; Tauri NSIS hooks: stop the running core before files are replaced or removed.
;
; The core owns monitor power state, so it is closed the same way the tray Quit action does:
; WM_CLOSE to its message window restores owned monitors, then the process exits. If it does
; not exit in time, the installer aborts and changes nothing, leaving the running app intact.
; A running pwrtmr keeps its own file in use, so the hooks then wait for it too (ADR 0035 §11).
; They also save the language of the install for the uninstaller.

!define POWERTAMER_CLIENT "$INSTDIR\cli\pwrtmr.exe"
Var PowerTamerCoreStopped

!macro PowerTamerStopCore
  Push $R7
  Push $R8
  Push $R9
  StrCpy $PowerTamerCoreStopped 0
  System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .R9'
  IntPtrCmp $R9 0 pt_done pt_close pt_close
pt_close:
  System::Call 'user32::PostMessageW(p R9, i 0x10, p 0, p 0)'
  StrCpy $R8 0
pt_wait:
  Sleep 500
  IntOp $R8 $R8 + 1
  System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .R9'
  IntPtrCmp $R9 0 pt_exited pt_still pt_still
pt_still:
  ; Up to 30 s for the bounded monitor restore.
  IntCmp $R8 60 pt_fail pt_wait pt_fail
pt_exited:
  StrCpy $R8 0
pt_unlock:
  ; The window is gone but the process may still hold powertamer.exe. Wait until it is writable.
  StrCpy $PowerTamerCoreStopped 1
  IfFileExists "$INSTDIR\powertamer.exe" 0 pt_done
  ClearErrors
  FileOpen $R7 "$INSTDIR\powertamer.exe" a
  IfErrors 0 pt_unlocked
  Sleep 500
  IntOp $R8 $R8 + 1
  IntCmp $R8 20 pt_fail pt_unlock pt_fail
pt_unlocked:
  FileClose $R7
  Goto pt_done
pt_fail:
  SetErrorLevel 2
  Abort
pt_done:
  Pop $R9
  Pop $R8
  Pop $R7
!macroend

; Sets OUT to the path that FILE has once links and short names are resolved, or to "" when
; it cannot be read whole. LABEL must be unique in the section.
!macro PowerTamerFinalPath LABEL OUT FILE
  Push $0
  Push $1
  Push $2
  StrCpy $1 ""
  ClearErrors
  FileOpen $0 "${FILE}" r
  IfErrors ${LABEL}
  ; Returns the length without the end mark, 0 on failure, or the size it needs when that is too long.
  System::Call 'kernel32::GetFinalPathNameByHandleW(p r0, w .r1, i ${NSIS_MAX_STRLEN}, i 0) i .r2'
  FileClose $0
  IntCmp $2 0 ${LABEL}_unknown
  IntCmp $2 ${NSIS_MAX_STRLEN} ${LABEL}_unknown ${LABEL}
${LABEL}_unknown:
  StrCpy $1 ""
${LABEL}:
  StrCpy ${OUT} $1
  Pop $2
  Pop $1
  Pop $0
!macroend

; Waits up to 5 s until no process runs the installed pwrtmr.exe, then ends those left in this Windows
; session: pwrtmr writes no file and holds no lock, so nothing else is lost. When the file is still in
; use after that, for example from another session, the installer aborts before it copies anything.
!macro PowerTamerWaitForClient
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  Push $R8
  Push $R9
  StrCpy $R9 0 ; 1 once the remaining processes were ended.
pc_try:
  StrCpy $R8 0
pc_wait:
  IfFileExists "${POWERTAMER_CLIENT}" 0 pc_done
  ; Windows refuses write access to the file of a running program.
  ClearErrors
  FileOpen $R7 "${POWERTAMER_CLIENT}" a
  IfErrors 0 pc_free
  IntCmp $R8 10 pc_expired
  Sleep 500
  IntOp $R8 $R8 + 1
  Goto pc_wait
pc_free:
  FileClose $R7
  Goto pc_done

pc_expired:
  IntCmp $R9 1 pc_fail
  StrCpy $R9 1
  ; $R0 = the real path of the installed client, $R1 = this session, $R2 = the list of processes.
  !insertmacro PowerTamerFinalPath pc_client $R0 "${POWERTAMER_CLIENT}"
  StrCmp $R0 "" pc_fail
  System::Call 'kernel32::GetCurrentProcessId() i .R3'
  System::Call 'kernel32::ProcessIdToSessionId(i R3, *i .R1) i .R4'
  IntCmp $R4 0 pc_fail
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .R2' ; TH32CS_SNAPPROCESS
  IntPtrCmp $R2 -1 pc_fail
  ; PROCESSENTRY32W: 556 bytes in this 32-bit program.
  System::Alloc 556
  Pop $R3
  System::Call '*$R3(i 556)'
  System::Call 'kernel32::Process32FirstW(p R2, p R3) i .R4'
pc_process:
  IntCmp $R4 0 pc_listed
  System::Call '*$R3(i, i, i .R5, p, i, i, i, i, i, &w260 .R6)'
  StrCmp $R6 "pwrtmr.exe" 0 pc_next
  ; PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | SYNCHRONIZE
  System::Call 'kernel32::OpenProcess(i 0x101001, i 0, i R5) p .R6'
  IntPtrCmp $R6 0 pc_next
  ; Until this handle is closed, Windows gives the number in $R5 to no other process. So the session
  ; and the program read here are those of the process that is ended. Any doubt leaves it running.
  System::Call 'kernel32::ProcessIdToSessionId(i R5, *i .R7) i .R4'
  IntCmp $R4 0 pc_close
  StrCmp $R7 $R1 0 pc_close
  System::Call 'kernel32::QueryFullProcessImageNameW(p R6, i 0, w .R7, *i ${NSIS_MAX_STRLEN}) i .R4'
  IntCmp $R4 0 pc_close
  !insertmacro PowerTamerFinalPath pc_image $R7 "$R7"
  StrCmp $R7 $R0 0 pc_close
  System::Call 'kernel32::TerminateProcess(p R6, i 1)'
  System::Call 'kernel32::WaitForSingleObject(p R6, i 5000)'
pc_close:
  System::Call 'kernel32::CloseHandle(p R6)'
pc_next:
  System::Call 'kernel32::Process32NextW(p R2, p R3) i .R4'
  Goto pc_process
pc_listed:
  System::Free $R3
  System::Call 'kernel32::CloseHandle(p R2)'
  Goto pc_try

pc_fail:
  ; The files are untouched, so do not leave PowerTamer stopped (ADR 0035 §5). It starts as the
  ; signed-in user even when the installer is elevated, and without opening a window.
  StrCmp $PowerTamerCoreStopped 1 0 pc_abort
  nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" "--background"
  Pop $R0
pc_abort:
  SetErrorLevel 2
  Abort
pc_done:
  Pop $R9
  Pop $R8
  Pop $R7
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PowerTamerStopCore
  !insertmacro PowerTamerWaitForClient
  ; A program can still start between this check and the copy. A silent install would then skip its
  ; file and report success; with this option it fails.
  AllowSkipFiles off
!macroend

; NSIS saves the language only when a page closes, and a silent install shows none. The uninstaller
; would then ask for a language, or keep the one of an older install.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr "${MUI_LANGDLL_REGISTRY_ROOT}" "${MUI_LANGDLL_REGISTRY_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}" $LANGUAGE
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PowerTamerStopCore
  !insertmacro PowerTamerWaitForClient
!macroend
