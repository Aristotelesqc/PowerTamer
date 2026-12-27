; Tauri NSIS hooks: stop PowerTamer before its files are replaced or removed (ADR 0035 §§5 and 11).
;
; 1. Before anything is stopped: refuse while an update or another installer runs, or while PowerTamer
;    runs from this folder in another Windows session.
; 2. Stop the core: clean quit, plain quit, `WM_CLOSE`, and last, end the programs of this folder and
;    session. The core owns monitor power, so the first three let it turn monitors back on. After a
;    forced end, the core that starts next does it from its journal.
; 3. Wait for `pwrtmr` and the core, which keep their own files in use.
; 4. Hold `update.lock` exclusively until the files are in place, so that no core starts meanwhile.
; 5. Start the core again if it was stopped, whatever the result (ADR 0025 §4). When the copy fails, NSIS
;    gives these hooks no chance before the installer closes: at once in silent mode, else when the
;    person closes its window.
;
; A refusal changes no file and ends with code 2. The uninstaller refuses where ADR 0035 §5 has it end a
; core by force: that is only safe once it can restore the monitors itself afterwards, which is not
; written yet (#56, #358, #526).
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
Var PtRestored    ; 0 when a core stopped without confirming that its monitors are on again.
Var PtLock        ; Handle of `update.lock` while it is held, or 0.
Var PtCode        ; Exit code of the last `pwrtmr`.
Var PtReply       ; Its line of output.
Var PtCoreAtOpen  ; 1 when a core ran when the installer window opened.
Var PtStartResult ; 0 when the core was started again, else an error.
Var PtFileError   ; Win32 error code from the last file write probe, or 0.
Var PtFileHolders ; Program/service names holding the last probed file, or "".
Var PtRmDiag      ; Short Restart Manager status when PtFileHolders returns "".
Var PtProbeExisted ; 1 when the last failed copy probe found an existing file.
Var PtTimeH       ; Output high DWORD from PtReadFileTime.
Var PtTimeL       ; Output low DWORD from PtReadFileTime.
Var PtUiTimeH     ; Pre-copy timestamp snapshot for powertamer-ui.exe.
Var PtUiTimeL
Var PtCoreTimeH   ; Pre-copy timestamp snapshot for powertamer.exe.
Var PtCoreTimeL
Var PtClientTimeH ; Pre-copy timestamp snapshot for cli\pwrtmr.exe.
Var PtClientTimeL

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
;   "window"    ends only the settings window in this session;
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
    ${If} $0 == "window"
      StrCpy $1 ""
    ${EndIf}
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
            ${OrIf} $6 == "window here"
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

; Pushes 1 when a core of this session runs. It has its mutex from start to end, but its window later.
Function ${UN}PtCoreRuns
  Push $0
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\PowerTamer.Core") p .r0' ; SYNCHRONIZE
  ${If} $0 P<> 0
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $0 1
  ${Else}
    System::Call 'user32::FindWindowW(w "PowerTamerCoreWindow", p 0) p .r0'
    ${If} $0 P<> 0
      StrCpy $0 1
    ${Else}
      StrCpy $0 0
    ${EndIf}
  ${EndIf}
  Exch $0
FunctionEnd

; Gives back 1 once no core is left: none runs in this session, and the process seen at the start has
; ended.
Function ${UN}PtCoreEnded
  Push $0
  Push $1
  StrCpy $1 1
  Call ${UN}PtCoreRuns
  Pop $0
  ${If} $0 = 1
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
    ${If} ${FileExists} "${PT_CLIENT}"
      UserInfo::GetAccountType
      Pop $PtStartResult
      ${If} $PtStartResult == "Admin"
        ; This starts a program as the signed-in user, but in a job that a core cannot leave, so pwrtmr
        ; would refuse. The core stays in that job (#557).
        nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" "--background"
        Pop $PtStartResult
      ${Else}
        nsExec::Exec /TIMEOUT=30000 '"${PT_CLIENT}" start --no-wait'
        Pop $PtStartResult
        ${If} $PtStartResult != "0"
          ; An older one does not know the command, or the program that ran the installer keeps it in such
          ; a job. Never leave PowerTamer stopped (ADR 0035 section 5), even if this core can end with that
          ; job (#557). The next one restores the monitors from the journal.
          Push "pwrtmr did not start the core (result $PtStartResult)"
          Call ${UN}PtLog
          ClearErrors
          Exec '"$INSTDIR\powertamer.exe" --background'
          StrCpy $PtStartResult 0
          ${If} ${Errors}
            ; Windows may have to ask the person first, which only this one can do.
            nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" "--background"
            Pop $PtStartResult
          ${EndIf}
        ${EndIf}
      ${EndIf}
    ${Else}
      ; A build without pwrtmr may not know the option.
      nsis_tauri_utils::RunAsUser "$INSTDIR\powertamer.exe" ""
      Pop $PtStartResult
    ${EndIf}
    Push "core started again (result $PtStartResult)"
    Call ${UN}PtLog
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

; Takes a window handle from the stack and gives back an open SYNCHRONIZE process handle
; pinned to the window's PID, or 0 if the window disappeared or its process could not be opened.
Function ${UN}PtOpenCoreWindow
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $1 0
  ${If} $0 P<> 0
    StrCpy $2 0
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r2)'
    ${If} $2 <> 0
      ; SYNCHRONIZE. Until this handle is closed, Windows gives the PID in $2 to no other process.
      System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r2) p .r3'
      ${If} $3 P<> 0
        StrCpy $4 0
        System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r4)'
        ${If} $4 = $2
          StrCpy $1 $3
          StrCpy $3 0
        ${EndIf}
        ${If} $3 P<> 0
          System::Call 'kernel32::CloseHandle(p r3)'
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  StrCpy $0 $1
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Takes a pwrtmr reply line from the stack and gives back 1 when restoration is
; complete or none_owned and no nonzero unresolved=<n> or workers_in_flight=<m> count is present.
; On exit 4 pwrtmr appends " unresolved=<n> workers_in_flight=<m> ui_exited=<bool>";
; ui_exited=false alone (with unresolved=0 and workers_in_flight=0) still counts as restored.
Function ${UN}PtIsRestored
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $1 0
  ${If} $0 == "status=stopped restoration=complete"
  ${OrIf} $0 == "status=stopped restoration=none_owned"
    StrCpy $1 1
  ${Else}
    !insertmacro PtStartsWith $2 $0 "status=stopped restoration=complete "
    ${If} $2 = 0
      !insertmacro PtStartsWith $2 $0 "status=stopped restoration=none_owned "
    ${EndIf}
    ${If} $2 = 1
      StrCpy $1 1
      StrLen $2 $0
      StrCpy $3 0
      ${DoWhile} $3 < $2
        StrCpy $4 $0 19 $3
        ${If} $4 == " workers_in_flight="
          IntOp $3 $3 + 19
          StrCpy $4 $0 2 $3
          ${If} $4 != "0"
          ${AndIf} $4 != "0 "
            StrCpy $1 0
          ${EndIf}
        ${Else}
          StrCpy $4 $0 12 $3
          ${If} $4 == " unresolved="
            IntOp $3 $3 + 12
            StrCpy $4 $0 2 $3
            ${If} $4 != "0"
            ${AndIf} $4 != "0 "
              StrCpy $1 0
            ${EndIf}
          ${Else}
            IntOp $3 $3 + 1
          ${EndIf}
        ${EndIf}
      ${Loop}
    ${EndIf}
  ${EndIf}
  StrCpy $0 $1
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Notes the core that runs now, and once it has a window, its process, to know later when it has ended.
Function ${UN}PtSeeCore
  Push $0
  Push $1
  Call ${UN}PtCoreRuns
  Pop $0
  ${If} $0 = 1
    StrCpy $PtCoreSeen 1
  ${EndIf}
  ${If} $PtCore P= 0
    StrCpy $0 0
    ${Do}
      System::Call 'user32::FindWindowExW(p 0, p r0, w "PowerTamerCoreWindow", p 0) p .r0'
      ${If} $0 P= 0
        ${Break}
      ${EndIf}
      Push $0
      Call ${UN}PtOpenCoreWindow
      Pop $1
      ${If} $1 P<> 0
        StrCpy $PtCore $1
        ${Break}
      ${EndIf}
    ${Loop}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Stops the core of this session, or refuses.
Function ${UN}PtStopCore
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $PtCore 0
  StrCpy $PtCoreSeen 0
  Call ${UN}PtSeeCore

  ; $2 = what to do next: "" when the core ended, "close" for WM_CLOSE, "end" for a forced end.
  ; $3 = the stage that pwrtmr names when it gives up.
  StrCpy $2 "close"
  StrCpy $3 ""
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
      !insertmacro PtStartsWith $0 $PtReply "status=timeout stage="
      ${If} $0 = 1
        ; Without a stage, pwrtmr could not even ask whether a core runs.
        StrCpy $3 $PtReply "" 21
      ${EndIf}
      ; Only a core that has started to stop and is stuck skips WM_CLOSE.
      ${If} $3 == "restoring"
      ${OrIf} $3 == "exiting"
        StrCpy $PtCoreSeen 1
        StrCpy $2 "end"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ${If} $2 == "close"
    StrCpy $1 "its own exit" ; Nothing has asked it to stop yet.
  ${EndIf}

  ; The end of the process decides, not the answer alone. The window may have come meanwhile.
  Call ${UN}PtSeeCore
  Push 0
  Call ${UN}PtWaitCore
  Pop $0
  ${If} $3 != ""
  ${AndIf} $PtCore P= 0
    ${If} $PtCoreSeen = 1
      ; pwrtmr used up its 30 s, and this core still has no window to close.
      StrCpy $2 "end"
    ${ElseIf} $PtMayForce = 1
      ; A core may have started since PtSeeCore; mark it seen so it is restarted (ADR 0035 section 5).
      Call ${UN}PtCoreRuns
      Pop $1
      ${If} $1 = 1
        StrCpy $PtCoreSeen 1
        Call ${UN}PtSeeCore
        StrCpy $0 0
        StrCpy $1 "its own exit"
      ${Else}
        ; No core runs. pwrtmr asks through a powertamer.exe that it starts, and that one is stuck. This
        ; also ends the settings window, which has no core to talk to.
        Push "programs"
        Call ${UN}PtScan
        Pop $1
        Push "no core runs, programs ended: $1 ($PtReply)"
        Call ${UN}PtLog
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $0 = 0
  ${AndIf} $2 != "end"
    ; A core that is starting gets its window a moment later. Once asked, it has 30 s.
    ${For} $2 0 60
      Push 0
      Call ${UN}PtWaitCore
      Pop $0
      ${If} $0 = 1
        ${ExitFor}
      ${EndIf}
      ${If} $1 != "WM_CLOSE"
        StrCpy $3 0
        ${Do}
          System::Call 'user32::FindWindowExW(p 0, p r3, w "PowerTamerCoreWindow", p 0) p .r3'
          ${If} $3 P= 0
            ${Break}
          ${EndIf}
          Push $3
          Call ${UN}PtOpenCoreWindow
          Pop $0
          ${If} $0 P<> 0
            System::Call 'user32::PostMessageW(p r3, i 0x10, p 0, p 0)'
            ${If} $PtCore P= 0
              StrCpy $PtCore $0
            ${Else}
              System::Call 'kernel32::CloseHandle(p r0)'
            ${EndIf}
            StrCpy $1 "WM_CLOSE"
            StrCpy $2 0
            StrCpy $0 0
            ${Break}
          ${EndIf}
        ${Loop}
      ${EndIf}
      Sleep 500
    ${Next}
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
    Push $PtReply
    Call ${UN}PtIsRestored
    Pop $PtRestored
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Replaces the string on the stack with its basename (everything after the last \ or /), with
; control newlines removed, so logs never include user directories or full paths.
Function ${UN}PtBasename
  Exch $0
  Push $1
  Push $2
  Push $3
  StrLen $1 $0
  ${DoWhile} $1 > 0
    IntOp $1 $1 - 1
    StrCpy $2 $0 1 $1
    ${If} $2 == "\"
    ${OrIf} $2 == "/"
      IntOp $1 $1 + 1
      StrCpy $0 $0 "" $1
      ${Break}
    ${EndIf}
  ${Loop}
  StrCpy $3 ""
  StrLen $1 $0
  ${For} $2 0 $1
    ${If} $2 >= $1
      ${Break}
    ${EndIf}
    Push $0
    StrCpy $0 $0 1 $2
    ${If} $0 != "$\r"
    ${AndIf} $0 != "$\n"
      StrCpy $3 "$3$0"
    ${EndIf}
    Pop $0
  ${Next}
  StrCpy $0 $3
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Takes a full file path from the stack and returns a comma-separated list of unique program or
; service names reported by Windows Restart Manager (max ~200 chars), or "" when unavailable.
; Logs only basenames/service short names — never user paths or command lines.
Function ${UN}PtFileHolders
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
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  StrCpy $R0 ""
  StrCpy $R1 0
  StrCpy $PtRmDiag "alloc"
  ; CCH_RM_SESSION_KEY = 32 chars + NUL = 33 WCHARs (66 bytes; allocate 68).
  System::Alloc 68
  Pop $1
  ${If} $1 P<> 0
    StrCpy $2 0
    StrCpy $3 -1
    System::Call 'rstrtmgr::RmStartSession(*i .r2, i 0, p r1) i .r3'
    System::Free $1
    ${If} $3 != "0"
      StrCpy $PtRmDiag "start=$3"
    ${Else}
      ; Register one file path via an explicit LPCWSTR[1] array.
      System::Alloc 2048
      Pop $4
      System::Alloc 4
      Pop $5
      StrCpy $3 -1
      ${If} $4 P<> 0
      ${AndIf} $5 P<> 0
        System::Call '*$4(&w1024 r0)'
        System::Call '*$5(p r4)'
        System::Call 'rstrtmgr::RmRegisterResources(i r2, i 1, p r5, i 0, p 0, i 0, p 0) i .r3'
      ${EndIf}
      ${If} $5 P<> 0
        System::Free $5
      ${EndIf}
      ${If} $4 P<> 0
        System::Free $4
      ${EndIf}
      ${If} $3 != "0"
        StrCpy $PtRmDiag "reg=$3"
      ${Else}
        StrCpy $4 0
        StrCpy $5 0
        StrCpy $6 0
        StrCpy $3 -1
        System::Call 'rstrtmgr::RmGetList(i r2, *i .r4, *i r5, p 0, *i .r6) i .r3'
        StrCpy $PtRmDiag "list1=$3/$4"
        ${For} $R5 0 2
          ${If} $3 != "234" ; ERROR_MORE_DATA
          ${OrIf} $4 <= 0
            ${Break}
          ${EndIf}
          StrCpy $5 $4
          ${If} $5 > 32
            StrCpy $5 32
          ${EndIf}
          ; RM_PROCESS_INFO is 668 bytes on 32-bit x86 Unicode:
          ; RM_UNIQUE_PROCESS (12) + strAppName[256] (512) + strServiceShortName[64] (128) + 4 DWORDs (16).
          IntOp $7 $5 * 668
          System::Alloc $7
          Pop $R1
          ${If} $R1 P= 0
            StrCpy $PtRmDiag "alloc2"
            ${Break}
          ${EndIf}
          System::Alloc 4
          Pop $R6
          ${If} $R6 P= 0
            System::Free $R1
            StrCpy $R1 0
            StrCpy $PtRmDiag "alloc3"
            ${Break}
          ${EndIf}
          System::Call '*$R6(i r5)'
          StrCpy $3 -1
          System::Call 'rstrtmgr::RmGetList(i r2, *i .r4, p r16, p r11, *i .r6) i .r3'
          System::Call '*$R6(i .r5)'
          System::Free $R6
          StrCpy $PtRmDiag "list2=$3/$4/$5"
          ${If} $3 == "0"
            ${Break}
          ${EndIf}
          System::Free $R1
          StrCpy $R1 0
        ${Next}
        ${If} $3 == "0"
        ${AndIf} $R1 P<> 0
        ${AndIf} $5 > 0
          StrCpy $R3 $5
          StrCpy $PtRmDiag "names0/$5"
          ${For} $R2 0 $R3
            ${If} $R2 >= $R3
              ${Break}
            ${EndIf}
            IntOp $7 $R2 * 668
            IntOp $7 $R1 + $7
            StrCpy $9 ""
            ; Prefer the executable basename from the live process PID (PROCESS_QUERY_LIMITED_INFORMATION).
            System::Call '*$7(i .r4)'
            System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r4) p .r14'
            ${If} $R4 P<> 0
              StrCpy $8 ""
              System::Call 'kernel32::QueryFullProcessImageNameW(p r14, i 0, w .r8, *i ${NSIS_MAX_STRLEN}) i .r6'
              System::Call 'kernel32::CloseHandle(p r14)'
              ${If} $6 <> 0
                StrCpy $9 $8
              ${EndIf}
            ${EndIf}
            ${If} $9 == ""
              IntOp $6 $7 + 524 ; strServiceShortName
              System::Call '*$6(&w64 .r9)'
            ${EndIf}
            ${If} $9 == ""
              IntOp $6 $7 + 12 ; strAppName
              System::Call '*$6(&w256 .r9)'
            ${EndIf}
            ${If} $9 != ""
              Push $9
              Call ${UN}PtBasename
              Pop $9
            ${EndIf}
            ${If} $9 != ""
              StrLen $6 $R0
              ${If} $6 < 200
                ; Check exact comma-delimited token membership to avoid partial matches.
                StrCpy $R6 0
                ${If} $R0 != ""
                  StrCpy $8 ", $R0, "
                  StrLen $4 ", $9, "
                  StrLen $5 $8
                  IntOp $5 $5 - $4
                  ${If} $5 >= 0
                    ${For} $6 0 $5
                      StrCpy $R4 $8 $4 $6
                      ${If} $R4 == ", $9, "
                        StrCpy $R6 1
                        ${Break}
                      ${EndIf}
                    ${Next}
                  ${EndIf}
                ${EndIf}
                ${If} $R6 = 0
                  ${If} $R0 == ""
                    StrCpy $R0 $9
                  ${Else}
                    StrCpy $R0 "$R0, $9"
                  ${EndIf}
                ${EndIf}
              ${EndIf}
            ${EndIf}
          ${Next}
        ${EndIf}
        ${If} $R1 P<> 0
          System::Free $R1
        ${EndIf}
      ${EndIf}
      System::Call 'rstrtmgr::RmEndSession(i r2)'
    ${EndIf}
  ${EndIf}
  StrCpy $0 $R0
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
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

; Takes a full file path (lower) and display name (upper) from the stack, queries Restart Manager
; using $PtFileError from the last PtWaitFile call, and returns a redacted log reason.
Function ${UN}PtFormatFileInUse
  Exch $0 ; display name
  Exch
  Exch $1 ; full path
  Push $2
  Push $1
  Call ${UN}PtFileHolders
  Pop $2
  StrCpy $PtFileHolders $2
  ${If} $2 != ""
    StrCpy $0 "before copy: $0 is in use (error $PtFileError, held by: $2)"
  ${ElseIf} $PtRmDiag != ""
    StrCpy $0 "before copy: $0 is in use (error $PtFileError, rm: $PtRmDiag)"
  ${Else}
    StrCpy $0 "before copy: $0 is in use (error $PtFileError)"
  ${EndIf}
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Takes a number of half seconds, then a file, from the stack, and gives back 1 when the file is missing
; or can be replaced within that time. Sets $PtFileError to the last Win32 error code on failure.
Function ${UN}PtWaitFile
  Exch $0
  Exch
  Exch $1
  Push $2
  Push $3
  StrCpy $PtFileError 0
  ${Do}
    System::Call 'kernel32::GetFileAttributesW(w r0) i .r2 ?e'
    Pop $3
    ${If} $2 = -1
      ${If} $3 = 2 ; ERROR_FILE_NOT_FOUND
      ${OrIf} $3 = 3 ; ERROR_PATH_NOT_FOUND
        StrCpy $PtFileError 0
        StrCpy $0 1
        ${Break}
      ${EndIf}
    ${Else}
      IntOp $3 $2 & 16 ; FILE_ATTRIBUTE_DIRECTORY
      ${If} $3 = 0
        IntOp $3 $2 & 1 ; FILE_ATTRIBUTE_READONLY
        ${If} $3 <> 0
          SetFileAttributes "$0" NORMAL ; NSIS replaces a read-only file too.
        ${EndIf}
      ${EndIf}
    ${EndIf}
    ; GENERIC_WRITE, share 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL
    System::Call 'kernel32::CreateFileW(w r0, i 0x40000000, i 0, p 0, i 3, i 0x80, p 0) p .r2 ?e'
    Pop $3
    ${If} $2 P<> -1
      System::Call 'kernel32::CloseHandle(p r2)'
      StrCpy $PtFileError 0
      StrCpy $0 1
      ${Break}
    ${EndIf}
    ${If} $3 = 2
    ${OrIf} $3 = 3
      StrCpy $PtFileError 0
      StrCpy $0 1
      ${Break}
    ${EndIf}
    StrCpy $PtFileError $3
    ${If} $1 <= 0
      StrCpy $0 0
      ${Break}
    ${EndIf}
    Sleep 500
    IntOp $1 $1 - 1
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Waits up to 5 s until no process runs the installed pwrtmr.exe, then ends those left in this Windows
; session: pwrtmr writes no file and holds no lock, so nothing else is lost. Refuses when the file is
; still in use after that, for example from another session.
Function ${UN}PtWaitForClient
  Push $0
  Push 10
  Push "${PT_CLIENT}"
  Call ${UN}PtWaitFile
  Pop $0
  ${If} $0 = 0
    Push "client"
    Call ${UN}PtScan
    Pop $0
    Push "pwrtmr commands ended: $0"
    Call ${UN}PtLog
    Push 10
    Push "${PT_CLIENT}"
    Call ${UN}PtWaitFile
    Pop $0
    ${If} $0 = 0
      Push "${PT_CLIENT}"
      Push "cli\pwrtmr.exe"
      Call ${UN}PtFormatFileInUse
      Pop $0
      Push "$(PtSayInUse)"
      Push "$0"
      Call ${UN}PtRefuse
    ${EndIf}
  ${EndIf}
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
      ; Held against everyone, the lock belongs to an update or another installer, not to a program.
      Push ${PT_SHARED}
      Call ${UN}PtTryLock
      Pop $0
      ${If} $0 = 32
        ${ExitFor}
      ${EndIf}
      ${If} $PtMayForce = 1
        Push "programs"
      ${Else}
        Push "window"
      ${EndIf}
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
  StrCpy $PtRestored 1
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
    Push "$(PtSayData)"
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
  ; A core older than `update.lock`, or another program, may still use this file.
  Push 20
  Push "$INSTDIR\powertamer.exe"
  Call ${UN}PtWaitFile
  Pop $0
  ${If} $0 = 0
    Push "$INSTDIR\powertamer.exe"
    Push "powertamer.exe"
    Call ${UN}PtFormatFileInUse
    Pop $0
    Push "$(PtSayInUse)"
    Push "$0"
    Call ${UN}PtRefuse
  ${EndIf}
  ; Tauri copies powertamer-ui.exe first, so wait for it too before changing any file.
  Push 20
  Push "$INSTDIR\powertamer-ui.exe"
  Call ${UN}PtWaitFile
  Pop $0
  ${If} $0 = 0
    Push "$INSTDIR\powertamer-ui.exe"
    Push "powertamer-ui.exe"
    Call ${UN}PtFormatFileInUse
    Pop $0
    Push "$(PtSayInUse)"
    Push "$0"
    Call ${UN}PtRefuse
  ${EndIf}
  Pop $0
FunctionEnd

!macroend

!define MUI_CUSTOMFUNCTION_GUIINIT PtOnOpen
!insertmacro PtFunctions ""
!insertmacro PtFunctions "un."

; Reads a file's last-write timestamp into $PtTimeH/$PtTimeL (0/0 when missing or unreadable).
Function PtReadFileTime
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $PtTimeH 0
  StrCpy $PtTimeL 0
  ; 0 access (metadata only), FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS|FILE_ATTRIBUTE_NORMAL
  System::Call 'kernel32::CreateFileW(w r0, i 0, i 7, p 0, i 3, i 0x02000080, p 0) p .r1'
  ${If} $1 P<> -1
    System::Alloc 8
    Pop $2
    ${If} $2 P<> 0
      System::Call 'kernel32::GetFileTime(p r1, p 0, p 0, p r2) i .r3'
      ${If} $3 <> 0
        System::Call '*$2(i .r3, i .r0)'
        StrCpy $PtTimeL $3
        StrCpy $PtTimeH $0
      ${EndIf}
      System::Free $2
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r1)'
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Probes whether a program file can be replaced (or created when missing).
; Input: full path (lower), display name (upper). Output: "" when OK, else "<name> (error <e>[, held by: ...])".
; Sets $PtFileError, $PtFileHolders, and $PtProbeExisted for the caller.
Function PtProbeCopyFile
  Exch $0 ; display name
  Exch
  Exch $1 ; full path
  Push $2
  Push $3
  Push $4
  StrCpy $PtFileError 0
  StrCpy $PtFileHolders ""
  StrCpy $PtProbeExisted 0
  ; GENERIC_WRITE, share 0, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL
  System::Call 'kernel32::CreateFileW(w r1, i 0x40000000, i 0, p 0, i 3, i 0x80, p 0) p .r2 ?e'
  Pop $3
  ${If} $2 P<> -1
    System::Call 'kernel32::CloseHandle(p r2)'
    StrCpy $0 ""
  ${ElseIf} $3 = 2 ; ERROR_FILE_NOT_FOUND
    ; Check whether creating a missing file in this folder is allowed, deleting it immediately on close.
    System::Call 'kernel32::CreateFileW(w r1, i 0x40000000, i 0, p 0, i 1, i 0x04000080, p 0) p .r2 ?e'
    Pop $3
    ${If} $2 P<> -1
      System::Call 'kernel32::CloseHandle(p r2)'
      StrCpy $0 ""
    ${Else}
      StrCpy $PtFileError $3
      StrCpy $0 "$0 (error $3)"
    ${EndIf}
  ${Else}
    StrCpy $PtProbeExisted 1
    StrCpy $PtFileError $3
    Push $1
    Call PtFileHolders
    Pop $4
    StrCpy $PtFileHolders $4
    ${If} $4 != ""
      StrCpy $0 "$0 (error $3, held by: $4)"
    ${ElseIf} $PtRmDiag != ""
      StrCpy $0 "$0 (error $3, rm: $PtRmDiag)"
    ${Else}
      StrCpy $0 "$0 (error $3)"
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; NSIS calls these when the install stops after the hooks, for example during the copy.
Function .onInstFailed
  ${If} $PtLock P<> 0
    Push $0
    Push $1
    Push $2
    Push $3
    Push $4
    Push $5
    Push $R0
    StrCpy $0 0 ; 1 when at least one executable timestamp changed since PtPrepare finished.
    Push "$INSTDIR\powertamer-ui.exe"
    Call PtReadFileTime
    ${If} $PtTimeH != $PtUiTimeH
    ${OrIf} $PtTimeL != $PtUiTimeL
      StrCpy $0 1
    ${EndIf}
    Push "$INSTDIR\powertamer.exe"
    Call PtReadFileTime
    ${If} $PtTimeH != $PtCoreTimeH
    ${OrIf} $PtTimeL != $PtCoreTimeL
      StrCpy $0 1
    ${EndIf}
    Push "$INSTDIR\cli\pwrtmr.exe"
    Call PtReadFileTime
    ${If} $PtTimeH != $PtClientTimeH
    ${OrIf} $PtTimeL != $PtClientTimeL
      StrCpy $0 1
    ${EndIf}
    StrCpy $1 "" ; Concatenated failing file diagnostics.
    StrCpy $2 "" ; First failing file display name.
    StrCpy $3 0  ; First failing file existed flag.
    StrCpy $4 0  ; First failing file Win32 error.
    StrCpy $5 "" ; First failing file holders.
    Push "$INSTDIR\powertamer-ui.exe"
    Push "powertamer-ui.exe"
    Call PtProbeCopyFile
    Pop $R0
    ${If} $R0 != ""
      StrCpy $1 $R0
      StrCpy $2 "powertamer-ui.exe"
      StrCpy $3 $PtProbeExisted
      StrCpy $4 $PtFileError
      StrCpy $5 $PtFileHolders
    ${EndIf}
    Push "$INSTDIR\powertamer.exe"
    Push "powertamer.exe"
    Call PtProbeCopyFile
    Pop $R0
    ${If} $R0 != ""
      ${If} $1 == ""
        StrCpy $1 $R0
        StrCpy $2 "powertamer.exe"
        StrCpy $3 $PtProbeExisted
        StrCpy $4 $PtFileError
        StrCpy $5 $PtFileHolders
      ${Else}
        StrCpy $1 "$1; $R0"
      ${EndIf}
    ${EndIf}
    Push "$INSTDIR\cli\pwrtmr.exe"
    Push "cli\pwrtmr.exe"
    Call PtProbeCopyFile
    Pop $R0
    ${If} $R0 != ""
      ${If} $1 == ""
        StrCpy $1 $R0
        StrCpy $2 "cli\pwrtmr.exe"
        StrCpy $3 $PtProbeExisted
        StrCpy $4 $PtFileError
        StrCpy $5 $PtFileHolders
      ${Else}
        StrCpy $1 "$1; $R0"
      ${EndIf}
    ${EndIf}
    Push "$INSTDIR\uninstall.exe"
    Push "uninstall.exe"
    Call PtProbeCopyFile
    Pop $R0
    ${If} $R0 != ""
      ${If} $1 == ""
        StrCpy $1 $R0
        StrCpy $2 "uninstall.exe"
        StrCpy $3 $PtProbeExisted
        StrCpy $4 $PtFileError
        StrCpy $5 $PtFileHolders
      ${Else}
        StrCpy $1 "$1; $R0"
      ${EndIf}
    ${EndIf}
    ${If} $1 == ""
      Push "failed before or during copy (no locked program file found)"
    ${ElseIf} $0 = 1
      Push "failed during copy: $1"
    ${ElseIf} $2 == "powertamer-ui.exe"
    ${AndIf} $3 = 1
    ${AndIf} $4 = 32
      Push "failed before copy: $1"
    ${ElseIf} $2 == "powertamer-ui.exe"
    ${AndIf} $3 = 1
    ${AndIf} $5 != ""
      Push "failed before copy: $1"
    ${Else}
      Push "failed during copy: $1"
    ${EndIf}
    Call PtLog
    Pop $R0
    Pop $5
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  ${EndIf}
  Call PtRestart
FunctionEnd
Function un.onUninstFailed
  Call un.PtRestart
FunctionEnd

; Only a hook: at this point Tauri has declared what the function needs.
!macro NSIS_HOOK_PREFINISHPAGE
  ; Runs when the installer window opens, so not in a silent install.
  Function PtOnOpen
    Push $0
    Call PtCoreRuns
    Pop $PtCoreAtOpen
    ; Over another version, Tauri offers to uninstall first, or to replace. Select the second: a stuck
    ; core can be replaced but not uninstalled, and the next core restores what the last one left. For
    ; the same version, its second choice is to uninstall only, so leave the first.
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    nsis_tauri_utils::SemverCompare "${VERSION}" "$0"
    Pop $0
    ${If} $0 <> 0
      StrCpy $ReinstallPageCheck 2
    ${EndIf}
    Pop $0
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  StrCpy $PtMayForce 1
  Call PtPrepare
  ${If} $PtCoreAtOpen = 1
  ${AndIf} $UninstallExitCode == 0
    ; Tauri ran the uninstaller first, and that one stops the core without starting it again. The
    ; variable is empty when it did not run.
    StrCpy $PtCoreStopped 1
  ${EndIf}
  ; Record executable timestamps before Tauri touches any file so .onInstFailed can tell whether
  ; copying had already started.
  Push "$INSTDIR\powertamer-ui.exe"
  Call PtReadFileTime
  StrCpy $PtUiTimeH $PtTimeH
  StrCpy $PtUiTimeL $PtTimeL
  Push "$INSTDIR\powertamer.exe"
  Call PtReadFileTime
  StrCpy $PtCoreTimeH $PtTimeH
  StrCpy $PtCoreTimeL $PtTimeL
  Push "$INSTDIR\cli\pwrtmr.exe"
  Call PtReadFileTime
  StrCpy $PtClientTimeH $PtTimeH
  StrCpy $PtClientTimeL $PtTimeL
  ; A pwrtmr can still start between this check and the copy. A silent install would then skip its
  ; file and report success; with this option it fails.
  AllowSkipFiles off
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; NSIS saves the language only when a page closes, and a silent install shows none. The uninstaller
  ; would then ask for a language, or keep the one of an older install.
  WriteRegStr "${MUI_LANGDLL_REGISTRY_ROOT}" "${MUI_LANGDLL_REGISTRY_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}" $LANGUAGE
  StrCpy $PtStartResult 0
  Call PtRestart
  Call PtInteractive
  Pop $0
  ${If} $0 = 1
    ${If} $PtStartResult <> 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(PtSayNotStarted)"
    ${ElseIf} $PtForced = 1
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
  ${If} $PtRestored = 0
    Call un.PtInteractive
    Pop $0
    ${If} $0 = 1
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(PtSayNotRestored)"
    ${EndIf}
  ${EndIf}
!macroend
