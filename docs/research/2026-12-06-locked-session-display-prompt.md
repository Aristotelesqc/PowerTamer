> Prompt given to Gemini 4 Neon (Deep Research) for the first revision of
> [the locked-session display report](2026-12-06-locked-session-display.md). The prompts for
> revisions 2 and 2.1 were the two GPT-6.2 peer reviews, archived as comments on
> [pull request #166](https://github.com/Aristotelesqc/PowerTamer/pull/166).
> Revision 2.1 is the version kept in the repository.

```text
# Research: what Windows 11 does with displays in a locked session

I maintain an open-source Windows 11 power manager. One feature turns external monitors off
through DDC/CI (VCP 0xD6) a short time after the user locks the session, because some monitors
wake each other in a loop when Windows only blanks them. I must decide whether this lock-time
Off should yield when another application asks Windows to keep the display on. I need facts,
not opinions, about Windows 11 behaviour.

## Questions

1. **Timeline after a lock.** On Windows 11 (23H2, 24H2, 25H2), after `LockWorkStation` or
   Win+L, what happens to each display, step by step? The primary display shows the lock screen
   (LogonUI). What happens to the secondary displays: are they blanked (black image, still
   powered), put in DPMS standby, or detached from the desktop? After how long, and which setting
   controls it (`VIDEOCONLOCK`, "Console lock display off timeout", the normal display timeout)?
   Does this differ between Modern Standby (S0 low power idle) and S3 systems, and between AC
   and battery?
2. **Application display requests while locked.** Does an application's display-required request
   (`SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_CONTINUOUS)` or
   `PowerSetRequest(PowerRequestDisplayRequired)`) still prevent the display from turning off
   while the session is locked? Does Windows ignore, honour or partly honour it? Same question
   for system-required and away-mode requests, and for presentation mode / full-screen apps
   (`QUNS_PRESENTATION_MODE`, `QUNS_RUNNING_D3D_FULL_SCREEN`).
3. **Can anything be shown while locked?** Apart from the lock screen itself (background,
   Spotlight, slideshow, widgets/"lock screen status"), can an application render anything
   visible on any display while the session is locked? What about secondary displays?
4. **Notifications.** Which power and session notifications fire during the lock and when the
   displays go dark: `GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`,
   `GUID_SESSION_DISPLAY_STATUS`, `GUID_SESSION_USER_PRESENCE`, `WTS_SESSION_LOCK`? Do they fire
   for blanking, for DPMS standby, or both?
5. **Other features that change the timing:** presence sensing (wake on approach, lock on
   leave, dim when looking away), Dynamic Lock, screen saver settings, the "Turn off my screen
   after" setting, Remote Desktop and fast user switching, and Group Policy or MDM settings that
   affect display timeouts while locked.
6. **Observing other applications' requests.** Is there a documented API that a non-elevated
   process can use to learn that another process holds a display-required request (the data
   `powercfg /requests` shows, which needs elevation)? If not, what can a non-elevated process
   learn, and how reliably?

## How to answer

- Prefer Microsoft documentation (Learn, Windows hardware docs, power and Modern Standby docs,
  Win32 API pages) and Microsoft engineers' posts. Use third-party sources only when Microsoft is
  silent, and say so.
- For every claim, give the source URL and a confidence grade: **documented** (Microsoft states
  it), **reported** (credible third-party measurement or a reproducible bug report), **anecdotal**
  (forum posts), or **unknown**. Name the Windows version each source applies to.
- Say plainly where sources disagree or where the answer is unknown. Do not fill gaps with
  guesses.
- Finish with a short test protocol that a developer can run on one Windows 11 PC with two
  monitors to settle each **unknown** or **anecdotal** point (what to run, what to observe, what
  each outcome means).
- Write in English. Put the complete report in the answer.
```
