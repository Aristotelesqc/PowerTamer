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

LangString PtSayStuck 1033 "PowerTamer did not close. No file was changed. Quit it from its icon near the clock, then try again."
LangString PtSayStuck 1036 "PowerTamer ne s’est pas fermé. Aucun fichier n’a été modifié. Quittez-le à partir de son icône près de l’horloge, puis réessayez."

LangString PtSayInUse 1033 "A PowerTamer file is still in use. No file was changed. Close the windows and commands that use PowerTamer, then try again."
LangString PtSayInUse 1036 "Un fichier de PowerTamer est encore utilisé. Aucun fichier n’a été modifié. Fermez les fenêtres et les commandes qui utilisent PowerTamer, puis réessayez."
