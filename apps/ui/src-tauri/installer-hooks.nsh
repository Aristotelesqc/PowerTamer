; Tauri NSIS hooks: stop the running core before files are replaced or removed.
;
; The core owns monitor power state, so it is closed the same way the tray Quit action does:
; WM_CLOSE to its message window restores owned monitors, then the process exits. If it does
; not exit in time, the installer aborts and changes nothing, leaving the running app intact.
; They also save the language of the install for the uninstaller.

!macro PowerTamerStopCore
  Push $R7
  Push $R8
  Push $R9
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

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PowerTamerStopCore
!macroend

; NSIS saves the language only when a page closes, and a silent install shows none. The uninstaller
; would then ask for a language, or keep the one of an older install.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr "${MUI_LANGDLL_REGISTRY_ROOT}" "${MUI_LANGDLL_REGISTRY_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}" $LANGUAGE
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PowerTamerStopCore
!macroend
