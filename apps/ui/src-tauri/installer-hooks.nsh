; Tauri NSIS hooks: stop PowerTamer before its files are replaced or removed (ADR 0035 §§5 and 11).
;
; 1. Before anything is stopped: refuse while an update or another installer runs, or while PowerTamer
;    runs from this folder in another Windows session.
; 2. Stop the core: clean quit, plain quit, `WM_CLOSE`, and last, end the programs of this folder and
;    session. The core owns monitor power, so the first three let it turn monitors back on. After a
;    forced end, the core that starts next does it from its journal.
; 3. Wait for `pwrtmr`, which keeps its own file in use.
; 4. Hold `update.lock` exclusively until the files are in place, so that no core starts meanwhile.
; 5. Start the core again if it was stopped, whatever the result (ADR 0025 §4).
;
; A refusal changes no file and ends with code 2. The uninstaller never ends a core by force: without
; a next core, a monitor could stay off (#56, #526).
; `logs\installer.log` keeps which step ended the core.

!include LogicLib.nsh
!include FileFunc.nsh
!include "${__FILEDIR__}\installer-strings.nsh"

!define PT_CLIENT "$INSTDIR\cli\pwrtmr.exe"
!define PT_DATA "$LOCALAPPDATA\PowerTamer"

!define PT_SHARED 3    ; FILE_SHARE_READ | FILE_SHARE_WRITE, as a running program holds the lock.
!define PT_EXCLUSIVE 0 ; As the installer and an update hold it.

Var PtMayForce    ; 1 when the core may be ended by force.
Var PtCore        ; Handle of the core process that ran at the start, or 0.
Var PtCoreSeen    ; 1 when a core ran at the start.
Var PtCoreStopped ; 1 when these hooks stopped a core that must run again.
Var PtForced      ; 1 when the core was ended by force.
Var PtLock        ; Handle of `update.lock` while it is held, or 0.
Var PtCode        ; Exit code of the last `pwrtmr`.
Var PtReply       ; Its line of output.

; Sets OUT to 1 when TEXT starts with START.
!macro PtStartsWith OUT TEXT START
  StrLen ${OUT} "${START}"
  StrCpy ${OUT} "${TEXT}" ${OUT}
  ${If} ${OUT} == "${START}"
    StrCpy ${OUT} 1
  ${Else}
    StrCpy ${OUT} 0
  ${EndIf}
!macroend

; NSIS wants every function twice: UN is "" for the installer and "un." for the uninstaller.
!macro PtFunctions UN

; Takes a line from the stack and adds it to the log with the time in UTC.
Function ${UN}PtLog
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  System::Alloc 16
  Pop $1
  System::Call 'kernel32::GetSystemTime(p r1)'
  System::Call '*$1(&i2 .r2, &i2 .r3, &i2, &i2 .r4, &i2 .r5, &i2 .r6, &i2 .r7, &i2)'
  System::Free $1
  System::Call 'user32::wsprintfW(w .r2, w "%04d-%02d-%02dT%02d:%02d:%02dZ", i r2, i r3, i r4, i r5, i r6, i r7) ? c'
  CreateDirectory "${PT_DATA}\logs"
  ClearErrors
  FileOpen $1 "${PT_DATA}\logs\installer.log" a
  ${IfNot} ${Errors}
    FileSeek $1 0 END
    FileWrite $1 "$2 $0$\r$\n"
    FileClose $1
  ${EndIf}
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Replaces the file name on the stack by its path once links and short names are resolved, or by ""
; when it cannot be read whole.
Function ${UN}PtFinalPath
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $1 ""
  ClearErrors
  FileOpen $3 "$0" r
  ${IfNot} ${Errors}
    ; Returns the length without the end mark, 0 on failure, or the size it needs when that is too long.
    System::Call 'kernel32::GetFinalPathNameByHandleW(p r3, w .r1, i ${NSIS_MAX_STRLEN}, i 0) i .r2'
    FileClose $3
    ${If} $2 = 0
    ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
      StrCpy $1 ""
    ${EndIf}
  ${EndIf}
  StrCpy $0 $1
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Takes a kind from the stack and gives back how many running programs it found:
;   "client"    ends the installed pwrtmr in this Windows session;
;   "programs"  ends the installed core and settings window in this session;
;   "elsewhere" only counts the core and settings window of this folder in other sessions.
; Any doubt about a process leaves it running.
Function ${UN}PtScan
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  StrCpy $9 0
  ; $1 and $2 = the real paths of the programs, $3 = this session, $4 = the list of processes.
  ${If} $0 == "client"
    Push "${PT_CLIENT}"
    Call ${UN}PtFinalPath
    Pop $1
    StrCpy $2 ""
  ${Else}
    Push "$INSTDIR\powertamer.exe"
    Call ${UN}PtFinalPath
    Pop $1
    Push "$INSTDIR\powertamer-ui.exe"
    Call ${UN}PtFinalPath
    Pop $2
  ${EndIf}
  System::Call 'kernel32::GetCurrentProcessId() i .r5'
  System::Call 'kernel32::ProcessIdToSessionId(i r5, *i .r3) i .r6'
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .r4' ; TH32CS_SNAPPROCESS
  ${If} $6 <> 0
  ${AndIf} $4 P<> -1
    ; PROCESSENTRY32W: 556 bytes in this 32-bit program.
    System::Alloc 556
    Pop $5
    System::Call '*$5(i 556)'
    System::Call 'kernel32::Process32FirstW(p r4, p r5) i .r6'
    ${While} $6 <> 0
      System::Call '*$5(i, i, i .r6, p, i, i, i, i, i, &w260 .r7)'
      ${If} $7 == "pwrtmr.exe"
      ${OrIf} $7 == "powertamer.exe"
      ${OrIf} $7 == "powertamer-ui.exe"
        ; PROCESS_QUERY_LIMITED_INFORMATION, and to end it PROCESS_TERMINATE | SYNCHRONIZE.
        ${If} $0 == "elsewhere"
          StrCpy $7 0x1000
        ${Else}
          StrCpy $7 0x101001
        ${EndIf}
        ; Until this handle is closed, Windows gives the number in $6 to no other process. So the
        ; session and the program read here are those of the process that is ended.
        System::Call 'kernel32::OpenProcess(i r7, i 0, i r6) p .r7'
        ${If} $7 P<> 0
          Push ""
          System::Call 'kernel32::ProcessIdToSessionId(i r6, *i .r8) i .r6'
          ${If} $6 <> 0
            StrCpy $6 "$0 here"
            ${If} $8 <> $3
              StrCpy $6 "$0 there"
            ${EndIf}
            ${If} $6 == "elsewhere there"
            ${OrIf} $6 == "programs here"
            ${OrIf} $6 == "client here"
              System::Call 'kernel32::QueryFullProcessImageNameW(p r7, i 0, w .r8, *i ${NSIS_MAX_STRLEN}) i .r6'
              ${If} $6 <> 0
                Pop $6
                Push $8
                Call ${UN}PtFinalPath
              ${EndIf}
            ${EndIf}
          ${EndIf}
          Pop $8 ; The real path of the program, or "" when it is not one to look at.
          ${If} $8 != ""
            ${If} $8 == $1
            ${OrIf} $8 == $2
              IntOp $9 $9 + 1
              ${If} $0 != "elsewhere"
                System::Call 'kernel32::TerminateProcess(p r7, i 1)'
                System::Call 'kernel32::WaitForSingleObject(p r7, i 5000)'
              ${EndIf}
            ${EndIf}
          ${EndIf}
          System::Call 'kernel32::CloseHandle(p r7)'
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::Process32NextW(p r4, p r5) i .r6'
    ${EndWhile}
    System::Free $5
    System::Call 'kernel32::CloseHandle(p r4)'
  ${EndIf}
  StrCpy $0 $9
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Takes ${PT_SHARED} or ${PT_EXCLUSIVE} from the stack and gives back 0 when `update.lock` is free for
; it, else the Windows error (32 = held by a program). An exclusive lock stays held in $PtLock.
Function ${UN}PtTryLock
  Exch $0
  Push $1
  Push $2
  CreateDirectory "${PT_DATA}\updates"
  ; GENERIC_READ | GENERIC_WRITE, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL
  System::Call 'kernel32::CreateFileW(w "${PT_DATA}\updates\update.lock", i 0xC0000000, i r0, p 0, i 4, i 0x80, p 0) p .r1 ?e'
  Pop $2
  ${If} $1 P= -1
    ${If} $2 = 0
      StrCpy $2 -1
    ${EndIf}
  ${Else}
    StrCpy $2 0
    ${If} $0 = ${PT_EXCLUSIVE}
      StrCpy $PtLock $1
    ${Else}
      System::Call 'kernel32::CloseHandle(p r1)'
    ${EndIf}
  ${EndIf}
  StrCpy $0 $2
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Gives back 1 once no core is left: no core window in this session, and the process seen at the start
; has ended.
Function ${UN}PtCoreEnded
  Push $0
  Push $1
  StrCpy $1 1
  System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .r0'
  ${If} $0 P<> 0
    StrCpy $1 0
  ${ElseIf} $PtCore P<> 0
    StrCpy $0 $PtCore
    System::Call 'kernel32::WaitForSingleObject(p r0, i 0) i .r0'
    ${If} $0 <> 0
      StrCpy $1 0
    ${EndIf}
  ${EndIf}
  StrCpy $0 $1
  Pop $1
  Exch $0
FunctionEnd

; Takes a number of half seconds from the stack and gives back 1 when the core ends within that time.
Function ${UN}PtWaitCore
  Exch $0
  Push $1
  ${Do}
    Call ${UN}PtCoreEnded
    Pop $1
    ${If} $1 = 1
    ${OrIf} $0 <= 0
      ${Break}
    ${EndIf}
    Sleep 500
    IntOp $0 $0 - 1
  ${Loop}
  StrCpy $0 $1
  Pop $1
  Exch $0
FunctionEnd

; Starts the core again when these hooks stopped it, and lets the lock go first.
Function ${UN}PtRestart
  ${If} $PtLock P<> 0
    Push $0
    StrCpy $0 $PtLock
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $PtLock 0
    Pop $0
  ${EndIf}
  ${If} $PtCoreStopped = 1
    StrCpy $PtCoreStopped 0
    ; As the signed-in user even when the installer is elevated, and without opening a window.
    ; A build without pwrtmr may not know the option.
    ${If} ${FileExists} "${PT_CLIENT}"
      nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" "--background"
    ${Else}
      nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" ""
    ${EndIf}
    Exch $0
    Push "core started again (result $0)"
    Call ${UN}PtLog
    Pop $0
  ${EndIf}
FunctionEnd

; Gives back 1 when a person can answer a message.
Function ${UN}PtInteractive
  Push $0
  Push $1
  StrCpy $0 1
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/P" $1
  ${IfNot} ${Errors}
  ${OrIf} ${Silent}
    StrCpy $0 0
  ${EndIf}
  Pop $1
  Exch $0
FunctionEnd

; Takes a name for the log and a message from the stack, then ends the installer with code 2.
Function ${UN}PtRefuse
  Exch $0
  Exch
  Exch $1
  Push "refused: $0"
  Call ${UN}PtLog
  Call ${UN}PtRestart
  Call ${UN}PtInteractive
  Pop $0
  ${If} $0 = 1
    MessageBox MB_OK|MB_ICONEXCLAMATION "$1"
  ${EndIf}
  SetErrorLevel 2
  Abort
FunctionEnd

; Takes the options of `pwrtmr quit` from the stack, and sets $PtCode and $PtReply.
Function ${UN}PtQuit
  Exch $0
  ; pwrtmr gives up after 30 s. The other limit only covers a pwrtmr that hangs.
  nsExec::ExecToStack /TIMEOUT=45000 '"${PT_CLIENT}" --kv quit --installer-stop $0 --timeout 30'
  Pop $PtCode
  Pop $PtReply
  ${Do}
    StrCpy $0 $PtReply 1 -1
    ${If} $0 != "$\r"
    ${AndIf} $0 != "$\n"
      ${Break}
    ${EndIf}
    StrCpy $PtReply $PtReply -1
  ${Loop}
  Pop $0
FunctionEnd

; Stops the core of this session, or refuses.
Function ${UN}PtStopCore
  Push $0
  Push $1
  Push $2
  StrCpy $PtCore 0
  StrCpy $PtCoreSeen 0
  System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .r0'
  ${If} $0 P<> 0
    StrCpy $PtCoreSeen 1
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r1)'
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r1) p .r1' ; SYNCHRONIZE
    StrCpy $PtCore $1
  ${EndIf}

  ; $2 = what to do next: "" when the core ended, "close" for WM_CLOSE, "end" for a forced end.
  StrCpy $2 "close"
  ${If} ${FileExists} "${PT_CLIENT}"
    StrCpy $1 "clean quit"
    Push "--require-clean"
    Call ${UN}PtQuit
    !insertmacro PtStartsWith $0 $PtReply "status=refused reason=restoration_not_clean"
    ${If} $0 = 1
      StrCpy $1 "plain quit"
      Push ""
      Call ${UN}PtQuit
      StrCpy $2 "end"
    ${EndIf}
    ${If} $PtCode == 5
      Push "$(PtSayBusy)"
      Push "$PtReply"
      Call ${UN}PtRefuse
    ${EndIf}
    !insertmacro PtStartsWith $0 $PtReply "status=stopped"
    ${If} $0 = 1
      StrCpy $PtCoreSeen 1
      StrCpy $2 ""
    ${ElseIf} $PtCode == 12
      ; A core is there but does not answer, or it has started to stop and is stuck.
      StrCpy $PtCoreSeen 1
      StrCpy $0 $PtReply "" -16
      ${If} $0 != "stage=connecting"
        StrCpy $2 "end"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; The end of the process decides, not the answer alone.
  Push 0
  Call ${UN}PtWaitCore
  Pop $0
  ${If} $PtCode == 12
  ${AndIf} $PtCore P= 0
    ; This core has no window to close or to watch.
    StrCpy $0 0
    StrCpy $2 "end"
  ${EndIf}
  ${If} $0 = 0
  ${AndIf} $2 != "end"
    StrCpy $1 "WM_CLOSE"
    System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .r0'
    System::Call 'user32::PostMessageW(p r0, i 0x10, p 0, p 0)'
    Push 60
    Call ${UN}PtWaitCore
    Pop $0
  ${EndIf}
  ${If} $0 = 0
    ${If} $PtMayForce = 0
      Push "$(PtSayStuck)"
      Push "the core did not stop"
      Call ${UN}PtRefuse
    ${EndIf}
    StrCpy $1 "forced end"
    StrCpy $PtForced 1
    Push "programs"
    Call ${UN}PtScan
    Pop $0
    Push 10
    Call ${UN}PtWaitCore
    Pop $0
    ${If} $0 = 0
      Push "$(PtSayStuck)"
      Push "the core did not stop"
      Call ${UN}PtRefuse
    ${EndIf}
  ${EndIf}

  ${If} $PtCore P<> 0
    StrCpy $0 $PtCore
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $PtCore 0
  ${EndIf}
  ${If} $PtCoreSeen = 1
    StrCpy $PtCoreStopped 1
    Push "core stopped by: $1 ($PtReply)"
    Call ${UN}PtLog
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Waits up to 5 s until no process runs the installed pwrtmr.exe, then ends those left in this Windows
; session: pwrtmr writes no file and holds no lock, so nothing else is lost. Refuses when the file is
; still in use after that, for example from another session.
Function ${UN}PtWaitForClient
  Push $0
  Push $1
  Push $2
  ${For} $2 1 2
    ${For} $1 0 10
      ${IfNot} ${FileExists} "${PT_CLIENT}"
        ${ExitFor}
      ${EndIf}
      ; Windows refuses write access to the file of a running program.
      ClearErrors
      FileOpen $0 "${PT_CLIENT}" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitFor}
      ${EndIf}
      Sleep 500
    ${Next}
    ${If} $1 <= 10
      ${ExitFor}
    ${EndIf}
    ${If} $2 = 1
      Push "client"
      Call ${UN}PtScan
      Pop $0
      Push "pwrtmr commands ended: $0"
      Call ${UN}PtLog
    ${EndIf}
  ${Next}
  ${If} $2 > 2
    Push "$(PtSayInUse)"
    Push "pwrtmr.exe is in use"
    Call ${UN}PtRefuse
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Takes `update.lock` exclusively. Once the core has ended, a settings window, a mock core or a request
; may still hold it: they get 5 s, then they are ended. A core that started meanwhile is left alone.
Function ${UN}PtHoldLock
  Push $0
  Push $1
  ${For} $1 0 20
    Push ${PT_EXCLUSIVE}
    Call ${UN}PtTryLock
    Pop $0
    ${If} $0 = 0
      ${ExitFor}
    ${EndIf}
    ${If} $1 = 10
      Call ${UN}PtCoreEnded
      Pop $0
      ${If} $0 = 0
        ${ExitFor}
      ${EndIf}
      Push "programs"
      Call ${UN}PtScan
      Pop $0
      Push "programs ended to free update.lock: $0"
      Call ${UN}PtLog
    ${EndIf}
    Sleep 500
  ${Next}
  ${If} $PtLock P= 0
    ; An update that took the lock after the first check starts the core itself.
    Push ${PT_SHARED}
    Call ${UN}PtTryLock
    Pop $1
    ${If} $1 = 32
      StrCpy $PtCoreStopped 0
      Push "$(PtSayUpdate)"
      Push "an update or another installer holds update.lock"
    ${Else}
      Push "$(PtSayInUse)"
      Push "update.lock is not free"
    ${EndIf}
    Call ${UN}PtRefuse
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Function ${UN}PtPrepare
  Push $0
  StrCpy $PtCoreStopped 0
  StrCpy $PtForced 0
  StrCpy $PtLock 0
  StrCpy $PtCode ""
  StrCpy $PtReply ""
  Push ${PT_SHARED}
  Call ${UN}PtTryLock
  Pop $0
  ${If} $0 = 32
    Push "$(PtSayUpdate)"
    Push "an update or another installer holds update.lock"
    Call ${UN}PtRefuse
  ${ElseIf} $0 <> 0
    Push "$(PtSayInUse)"
    Push "update.lock cannot be opened (error $0)"
    Call ${UN}PtRefuse
  ${EndIf}
  Push "elsewhere"
  Call ${UN}PtScan
  Pop $0
  ${If} $0 > 0
    Push "$(PtSaySession)"
    Push "PowerTamer runs in another session"
    Call ${UN}PtRefuse
  ${EndIf}
  Call ${UN}PtStopCore
  Call ${UN}PtWaitForClient
  Call ${UN}PtHoldLock
  Pop $0
FunctionEnd

!macroend

!insertmacro PtFunctions ""
!insertmacro PtFunctions "un."

; NSIS calls these when the install stops after the hooks, for example during the copy.
Function .onInstFailed
  Call PtRestart
FunctionEnd
Function un.onUninstFailed
  Call un.PtRestart
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  StrCpy $PtMayForce 1
  Call PtPrepare
  ; A pwrtmr can still start between this check and the copy. A silent install would then skip its
  ; file and report success; with this option it fails.
  AllowSkipFiles off
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; NSIS saves the language only when a page closes, and a silent install shows none. The uninstaller
  ; would then ask for a language, or keep the one of an older install.
  WriteRegStr "${MUI_LANGDLL_REGISTRY_ROOT}" "${MUI_LANGDLL_REGISTRY_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}" $LANGUAGE
  Call PtRestart
  ${If} $PtForced = 1
    Call PtInteractive
    Pop $0
    ${If} $0 = 1
      MessageBox MB_OK|MB_ICONINFORMATION "$(PtSayForced)"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $PtMayForce 0
  Call un.PtPrepare
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  StrCpy $PtCoreStopped 0
  Call un.PtRestart
!macroend
