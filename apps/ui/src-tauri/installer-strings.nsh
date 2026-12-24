; What the installer and the uninstaller say, one line per language: 1033 is English, 1036 is French.
; NSIS cannot read the Fluent catalogs of `locales\`, so this file is the catalog of these programs.
; A key must exist in both languages (test `installer_strings_exist_in_every_language`).

LangString PtSayForced 1033 "PowerTamer did not close by itself, so the installer had to end it. It is running again."
LangString PtSayForced 1036 "PowerTamer ne s’est pas fermé de lui-même, donc l’installateur a dû l’arrêter. Il est de nouveau en marche."

LangString PtSayUpdate 1033 "An update or another installation of PowerTamer is running. No file was changed. Wait until it is done, then try again."
LangString PtSayUpdate 1036 "Une mise à jour ou une autre installation de PowerTamer est en cours. Aucun fichier n’a été modifié. Attendez qu’elle soit terminée, puis réessayez."

LangString PtSaySession 1033 "PowerTamer is open in another Windows session. No file was changed. Close it there, then try again."
LangString PtSaySession 1036 "PowerTamer est ouvert dans une autre session Windows. Aucun fichier n’a été modifié. Fermez-le dans cette session, puis réessayez."

LangString PtSayBusy 1033 "PowerTamer is already closing or being updated. No file was changed. Wait a moment, then try again."
LangString PtSayBusy 1036 "PowerTamer est déjà en train de se fermer ou de se mettre à jour. Aucun fichier n’a été modifié. Attendez un moment, puis réessayez."

LangString PtSayStuck 1033 "PowerTamer did not close. No file was changed. Quit it from its icon near the clock, or sign out of Windows and back in, then try again."
LangString PtSayStuck 1036 "PowerTamer ne s’est pas fermé. Aucun fichier n’a été modifié. Quittez-le à partir de son icône près de l’horloge, ou fermez votre session Windows et rouvrez-la, puis réessayez."

LangString PtSayInUse 1033 "A PowerTamer file is still in use. No file was changed. Close the windows and commands that use PowerTamer, then try again."
LangString PtSayInUse 1036 "Un fichier de PowerTamer est encore utilisé. Aucun fichier n’a été modifié. Fermez les fenêtres et les commandes qui utilisent PowerTamer, puis réessayez."

LangString PtSayData 1033 "The installer cannot write in $LOCALAPPDATA\PowerTamer. No file was changed. Check that you can save files there, then try again."
LangString PtSayData 1036 "L’installateur ne peut pas écrire dans $LOCALAPPDATA\PowerTamer. Aucun fichier n’a été modifié. Vérifiez que vous pouvez y enregistrer des fichiers, puis réessayez."

LangString PtSayNotStarted 1033 "PowerTamer is installed, but the installer could not start it again. Start powertamer.exe from $INSTDIR."
LangString PtSayNotStarted 1036 "PowerTamer est installé, mais l’installateur n’a pas pu le redémarrer. Lancez powertamer.exe à partir de $INSTDIR."

LangString PtSayNotRestored 1033 "PowerTamer is removed, but it could not confirm that every monitor it had turned off is on again. If one stays black, turn it on with its own button."
LangString PtSayNotRestored 1036 "PowerTamer est supprimé, mais il n’a pas pu confirmer que tous les écrans qu’il avait éteints sont rallumés. Si l’un d’eux reste noir, rallumez-le avec son propre bouton."
