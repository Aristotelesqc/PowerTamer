> **Provenance.** Codex (GPT-6), 2026-12-12 UTC. Revisions examined:
> [microsoft/PowerToys at `13ce65c1e76bf32f82c92095f1dbbade47567526`][ms-rev]
> and [Aristotelesqc/PowerTamer at `feedc7ff4f743cd1a098177daebd60129638ebb4`][pt-rev].
> [Research prompt](2026-12-12-powerdisplay-comparative-audit-prompt.md).
>
> **Coordinator verification notes (2026-12-12 UTC).** Traced the two pinned snapshots
> from display inventory to native I/O and from startup to recovery. Compared upstream pull
> request merge metadata and selected patches with current source. Issue reports are field
> evidence for the stated configurations. Open pull requests are identified by head SHA and
> treated as proposals. Reviewed test assertions and the upstream driver fixture in source.
> The PowerTamer revision was the tip of `dev`. The monitor and recovery source and governing ADRs
> cited here match the pull request's `main` base at `d41af25d5dd939b85781588b50e803b9e15914c8`.
> No tests or hardware trials were run for this report. Microsoft Learn links document the
> public contract and may change. Source links pin full commit SHAs.
> [PR #252](https://github.com/Aristotelesqc/PowerTamer/pull/252) implements the bounded DisplayConfig buffer retry described in section 1.

# Audit comparatif de PowerDisplay et PowerTamer

## Conclusions

- **Le gain le plus concret est de terminer et mesurer le traitement d'un écran perdu.**
  Sur la machine de référence, Windows gardait la cible DisplayPort dans sa topologie mais
  la signalait indisponible, sans `HMONITOR` utilisable. Le bouton physique a permis le retour.
  La clôture par retour exact sur un chemin actif est acceptée dans l'ADR 0019 et portée par
  PowerTamer PR #181, ouverte au moment de l'audit. Le rescannage de PowerDisplay aide quand
  Windows réexpose le transport DDC/CI. Il ne fournit aucun canal de réveil pendant cette perte.
  [Mesure #109][pt-hardware] · [ADR 0019][pt-adr19] · [PR #181][pt-181]
- **Les retries les plus transférables distinguent le transport, le handle et la preuve.**
  PowerDisplay sait arrêter un balayage après invalidation du handle, épargner un retry inutile
  après un refus définitif, et réutiliser la valeur déjà lue. Adapter ce mécanisme autour de
  `0xD6` peut réduire les transactions sur un bus en difficulté, en conservant les règles
  de génération, d'identité et de lecture de retour de PowerTamer.
  [Classifieur Microsoft][ms-errors] · [Tests de sonde][ms-probetests] · [Worker PowerTamer][pt-worker]
- **La lecture de la chaîne MCCS reste exclue.** PowerDisplay la tente aussi avec Maximum
  Compatibility Mode et peut désactiver le module après un arrêt brutal. PowerTamer évite
  l'appel impliqué dans les incidents noyau documentés. La protection porte sur ce chemin précis.
  Les lectures et écritures VCP directes restent soumises au matériel et au pilote.
  [Wrapper Dxva2][ms-native] · [Séquence de compatibilité][ms-caps] · [ADR 0011][pt-adr11] · [Microsoft Learn][ms-win-ddc]

## 1. Découverte, identité et attribution du handle

| Dimension | PowerDisplay au SHA audité | PowerTamer au SHA audité |
| --- | --- | --- |
| Inventaire Windows | `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)`, puis noms de source GDI et chemins de cible via `DisplayConfigGetDeviceInfo`. Trois tentatives au plus en cas de course sur la taille des buffers. Numéro d'affichage dérivé de l'index du chemin. [Inventaire][ms-inventory] | `EnumDisplayMonitors` → `GetMonitorInfoW` → enfants `EnumDisplayDevicesW(EDD_GET_DEVICE_INTERFACE_NAME)`. Les enfants inactifs restent visibles si le `HMONITOR` parent existe encore. La requête DisplayConfig sur les chemins actifs sert à la preuve de connexion, avec une seule tentative par appel au SHA audité. [Découverte][pt-discovery] · [Connexion Win32][pt-ccd] |
| Identité persistée | Chemin de cible sans suffixe de GUID, comparaison insensible à la casse. Le nom WMI est remis dans le même format en retirant son suffixe d'instance. L'identifiant EDID fabricant-produit sert aux exclusions et à la migration. Celle-ci requiert la concordance du modèle et du numéro d'affichage de l'ancienne clé. [Identité][ms-identity] · [Migration][ms-migrator] · [PR #47712][ms-47712] · [PR #47977][ms-47977] | `resource_id` égale le chemin complet d'interface du moniteur, traité comme opaque pour autoriser l'action et comparé sans tenir compte de la casse. Le modèle extrait alimente la table de quirks v0.1. Pour la reprise seulement, l'intention Off peut porter l'identité de l'adaptateur et de la cible, le transport, le modèle et les deux champs de série EDID comme corroboration. [Identité][pt-identity] · [ADR 0012][pt-adr12] |
| Routage et ambiguïté | WMI obtient la priorité si `WmiMonitorBrightness` revendique l'instance exacte. Le reste passe à DDC/CI, même si le type de sortie annonce un panneau interne. En DDC, les cibles sont groupées par nom GDI et l'association des handles physiques aux chemins de même source se fait par index. [Routeurs][ms-manager] · [WMI][ms-wmi] · [Association][ms-bind] | Le chemin d'interface, la source GDI et le compte de handles doivent donner une correspondance non ambiguë. Un clone multi-écrans reste ambigu pour les écritures. Le repli sur connecteur réexamine candidat et handle lors de l'ouverture. Le module Monitors n'a pas de route WMI de réveil. [Identité][pt-identity] · [Ouverture native][pt-ddc] |

**Contre-épreuve, deux panneaux ou deux écrans identiques.** La jointure WMI par identifiant
normalisé distingue deux UID même si le modèle EDID est identique. Elle corrige aussi le cas
où le GPU discret fait annoncer un panneau eDP comme DisplayPort externe. La jointure DDC
par index a une hypothèse plus forte. Le code filtre les handles nuls avant d'indexer la liste
des cibles et ne vérifie pas une identité par handle. Une permutation ou un trou en mode
dupliqué peut donc associer les deux listes différemment. C'est un risque déduit du source,
sans mesure de permutation sur un pilote particulier. Dans PowerTamer, tester la collision en
ordre inverse et avec un handle nul complète le refus d'ambiguïté déjà exercé par les tests.
[Tests d'identité Microsoft][ms-idtests] · [PR #48637][ms-48637] · [Filtrage des handles][ms-phys]
· [Association][ms-bind] · [Tests connecteur PowerTamer][pt-ctests]

**Contre-épreuve, liste partielle.** La variante `TryGetAllMonitorDisplayInfo` de Microsoft rend
un indicateur de complétude. Le chemin de découverte normal appelle la variante qui retourne
seulement la liste. PowerTamer calcule aussi un indicateur dans `enumerate_output_handles` et
l'écarte dans `enumerate_raw_outputs`. Un échec de `GetMonitorInfoW` sur un seul écran peut donc
produire une capture partielle retournée avec succès par ce chemin. C'est un cas à injecter dans
la validation d'ADR 0019. L'absence confirmée doit exiger une énumération suffisante pour
l'instance concernée, même quand les autres écrans sont visibles. La course de taille des buffers
DisplayConfig est un cas distinct. Un retry borné relance une nouvelle acquisition des tailles
avant de traiter le résultat. [Inventaire Microsoft][ms-inventory] · [Découverte PowerTamer][pt-discovery]
· [Énumération DisplayConfig PowerTamer][pt-ccd] · [ADR 0019][pt-adr19]

## 2. Handles, reconnexion et retries

**PowerDisplay conserve les handles d'une découverte à la suivante.** Il met en cache un handle
par ID, remplace la table sous verrou et détruit les handles précédents hors du nouvel ensemble.
La découverte est sérialisée, les pipelines pour des `HMONITOR` distincts sont parallèles et les
appels au sein d'un même pipeline sont séquentiels. Le watcher WinRT des moniteurs et la
notification `GUID_CONSOLE_DISPLAY_STATE` regroupent les événements avant un rescannage, notamment
au passage de l'écran vers On. Les contrôles interactifs sont bloqués pendant le scan. Le chemin
d'opération récupère toutefois un objet moniteur et envoie son handle sans prendre le verrou
de découverte ni acquérir une durée de vie sur ce handle. Une commande déjà engagée pendant
l'échange de table est donc un scénario de handle périmé à tester. Un `CancellationToken`
permet d'arrêter l'attente ou le travail encore en file aux points prévus. Il ne préempte pas
une transaction native synchrone déjà entrée dans le pilote.
[Carte de handles][ms-handles] · [Sérialisation de la découverte][ms-ops] · [Opération][ms-operation] · [Watcher][ms-watcher] · [Contrôleur][ms-runtime]

| Chemin | Budget ou comportement observé | Conséquence |
| --- | --- | --- |
| PowerDisplay, ouverture pendant la découverte | Jusqu'à trois essais, espacés de 200 ms, si l'appel ne retourne aucun lot ou si le lot contient des handles nuls. Le dernier résultat filtré peut servir. | Le retry conserve le `HMONITOR` de cette passe. Un nouvel inventaire après événement permet une nouvelle association. [Ouverture][ms-open] |
| PowerDisplay, chaîne et compatibilité | Jusqu'à trois lectures de chaîne, espacées de 1 s si vide. En mode maximal, la sonde directe prend le relais si la chaîne est inutilisable. Elle cadence les lectures à 100 ms, tente au plus trois fois par code pour les erreurs transitoires et interrompt le balayage si le handle est invalide. Elle exploite ensuite des observations live et des valeurs du cache par ID. | Une absence de réponse peut être temporaire. Un résultat précédemment connu peut garder un contrôle utilisable, y compris après certains refus actuels. Cette valeur reste une preuve historique. [Découverte DDC][ms-caps] · [Sonde][ms-probe] · [Tests de réconciliation][ms-evidencetests] |
| PowerDisplay, commandes courantes | Lecture VCP et écriture VCP en un seul appel sur le handle en cache. Le résultat de `SetVCPFeature` détermine le succès. La PR #48628 permet d'envoyer On à un écran en veille sur un handle encore accessible. | Le retour positif de l'API ne prouve pas le changement physique. Une sortie disparue ne peut pas recevoir On par ce chemin. La PR ouverte #52495 propose la vérification des valeurs continues en mode maximal. La proposition réserve la lecture de vérification aux codes continus `0x10`, `0x12` et `0x62`. [Commandes][ms-runtime] · [PR #48628][ms-48628] · [PR #52495][ms-52495-pr] · [Révision proposée][ms-52495-head] |
| PowerTamer, écritures et reprise | Le backend natif ouvre le handle au besoin et le détruit par RAII. Chaque session d'ouverture de reprise garde son handle le temps des opérations associées. Workers par instance, deux opérations DDC simultanées par défaut, jusqu'à trois tentatives d'écriture courantes avec un intervalle de 500 ms, et suivis ponctuels à +2, +5 et +15 s. | Les suivis utilisent l'identité exacte et leur autorisation est revérifiée. Une reprise par connecteur exige une lecture non-On, un On accepté et une lecture On sur le même handle dans la fenêtre bornée. [Backend][pt-ddc] · [Budgets][pt-budgets] · [Worker][pt-worker] · [Tests des suivis][pt-followups] |

**Propriété des ressources.** La PR Microsoft #49578 ferme des fuites sur des chemins normaux
d'abandon, avant le transfert au gestionnaire. Le source audité laisse deux cas à vérifier
par injection. Le retry d'un lot mêlant handles valides et nuls remplace le résultat intermédiaire
sans libérer explicitement ses handles valides. L'annulation entre l'acquisition et le transfert
peut sortir de la boucle sans garde de nettoyage de tout le lot. Ce sont des observations
statiques. Une garde de lot qui ne cède chaque handle qu'une fois est transposable si PowerTamer
introduit un inventaire natif de plusieurs handles. Le backend actuel refuse un compte physique
autre que un et libère le handle acquis via son garde.
[PR #49578][ms-49578] · [Retry Microsoft][ms-open] · [Boucle Microsoft][ms-bind] · [Garde PowerTamer][pt-ddc]

**Reconnexion.** La PR PowerToys #52432, ouverte, vise les écrans dont DDC devient disponible
après le premier scan et conserve la liste visible pendant le rafraîchissement. Le principe utile
est de garder une représentation stable pour l'utilisateur pendant le délai de stabilisation
et de renouveler la preuve avant chaque I/O. La liste visible ne confère aucune autorisation.
PowerTamer dispose déjà de la fenêtre de suivis ponctuels. Le travail utile consiste à vérifier
qu'un événement pertinent survenu pendant un worker occupé déclenche le prochain examen autorisé,
avec une échéance pour la vérification finale.
[PR #52432][ms-52432-pr] · [Révision proposée][ms-52432-head] · [Suivis PowerTamer][pt-reconcile] · [PR #181][pt-181]

## 3. Plantage de processus, panne noyau et reprise de mutation

PowerDisplay couvre trois moments. Avant DDC, il retire les modèles de sa liste embarquée
(`LTM2C02` et `GSM7714` au SHA) et la première activation depuis Settings demande confirmation.
Pendant le scan, un `discovery.lock` couvre le lot DDC parallèle. Il est publié par fichier
temporaire, `WriteThrough`, flush et renommage. `Dispose` l'enlève en sortie ordinaire et
`ProcessExit` le nettoie en cas de fermeture coopérative. Au prochain démarrage, un verrou
orphelin fait écrire `crash_detected.flag`, désactiver PowerDisplay dans les paramètres,
signaler le Runner puis supprimer le verrou. Le verrou reste disponible pour une reprise de la
séquence si une étape échoue. Cette séquence réduit les boucles de crash après redémarrage.
[Liste embarquée][ms-list] · [Confirmation #48111][ms-48111] · [Marqueur][ms-scope] · [Quarantaine][ms-recover] · [PR #47734][ms-47734] · [PR #48173][ms-48173]

Le garde ne peut pas empêcher le premier bugcheck. L'appel de taille précède l'allocation
du buffer en espace utilisateur. Un parseur robuste, un plafond de taille après cet appel,
un processus dédié ou un délai côté application ne contiennent pas un défaut déjà déclenché
dans le noyau. Le code de découverte poursuit le scan si la création du verrou échoue.
Le marqueur de lot contient la version, le PID et l'heure de début. Il ne permet pas d'attribuer
avec certitude un arrêt brutal à un écran, particulièrement quand plusieurs pipelines travaillent
en parallèle. La documentation publique évoque l'ajout de l'écran fautif à une liste après
crash. La voie auditée désactive le module, tandis que le filtrage lit la liste de modèles
embarquée. Aucun ajout automatique à cette liste n'apparaît dans cette voie.
[Appel de taille][ms-native] · [Portée et repli du marqueur][ms-scope-start] · [Quarantaine][ms-recover]
· [Filtrage][ms-manager] · [Documentation publique][ms-learn]

PowerTamer évite les deux appels de chaîne MCCS. Son journal répond à une autre défaillance,
une écriture Off qui peut avoir atteint le moniteur avant la mort du processus. Il persiste
l'intention avant l'I/O, protège l'accès avec une porte d'écriture, conserve une intention
durable si la persistance du résultat échoue, et réconcilie les journaux au démarrage selon les
règles d'identité, d'appartenance et d'autorisation. Un appel DDC bloqué peut retenir un worker.
Les limites de concurrence et de fermeture bornent l'attente du coordinateur et évitent les
workers en double. Le matériel peut rester indisponible et le journal doit alors conserver
l'obligation. Le cache de préférences de PowerDisplay, publié par sauvegarde différée avec
renommage, peut restaurer des réglages de luminosité, contraste, volume et couleur au démarrage.
Cela permet de réappliquer un choix utilisateur. Un journal d'intentions répond à la question
différente de ce que l'application a pu changer avant son arrêt.
[ADR 0005][pt-adr5] · [Stockage PowerTamer][pt-journal] · [Tests fermeture][pt-shutdown]
· [PR Microsoft #49577][ms-49577] · [PR Microsoft #49629][ms-49629]

### Limites vérifiées de la récupération PowerTamer

- **Transport absent.** Le relevé #109 montre un écran de référence sorti de la liste environ
  1,2 s après Off, une cible indisponible et aucun handle utilisable. La reprise par connecteur
  est alors inapplicable. Si un candidat unique sur le connecteur d'origine est joignable,
  l'ADR 0012 impose le modèle et le transport concordants, le veto de série contradictoire ou
  de jumeau connu et la transition non-On → On vérifiée sur le même handle. Un remplacement
  jusqu'alors inconnu, du même modèle et sans série probante, peut encore passer ces contrôles.
  L'exception autorise uniquement l'écriture On. La commande hors ligne `--restore-owned`
  reste limitée à l'instance exacte. [Mesure #109][pt-hardware] · [ADR 0012][pt-adr12]
- **Retour visible, DDC incertain.** L'ADR 0019 autorise à retirer l'obligation sur réapparition
  de l'instance exacte, après une absence observée, si le chemin frais est actif et disponible,
  que la session locale est autorisée et que l'écriture ou la génération ne sont pas en conflit.
  Une lecture DDC non-On contredit ce constat. La clôture `resolved_by_active_path` ne fournit
  pas une valeur VCP observée et ne compte pas comme preuve d'apprentissage d'un réveil DDC.
  Sur la révision PowerTamer épinglée, `on_display_change` enlève le marqueur d'absence à la redécouverte et
  poursuit la réconciliation. Le chemin de clôture dédié et la notification d'épuisement
  relèvent de l'ADR et de la PR #181 ouverte. [Code de retour actuel][pt-return] · [ADR 0019][pt-adr19]
  · [ADR 0011, apprentissage][pt-adr11] · [PR #181, révision examinée][pt-181-head]
- **Fin d'une tentative.** Au terme de la fenêtre, un résultat inconnu ou ambigu doit conserver
  la trace et s'abstenir d'une alerte de perte. L'absence confirmée doit produire une erreur
  nommée et au plus un ballon par incident et session. Un retour exact dûment établi peut
  libérer cette obligation pour l'updater. Les preuves de terrain restent à recueillir sur le
  build qui porte la PR #181, notamment autour de la dernière échéance et de l'absence de
  clignotement de l'alerte. [ADR 0019][pt-adr19] · [Campagne #109][pt-campaign] · [Issue #179][pt-179]

## 4. Incidents matériels et limites des correctifs Microsoft

| Incident public | Ce que les éléments établissent | Conséquence pour PowerTamer |
| --- | --- | --- |
| LG 27MR400 sur HDMI, #47556, et LG UltraWide `GSM7714` sur USB-C → HDMI, #47968 | Les rapporteurs décrivent des bugchecks 0x139 avec le chemin noyau de lecture des capacités DDC/CI. #47968 est rattachée à #47556. Les protections fusionnées désactivent le module après un arrêt détecté et écartent deux IDs connus. Un mainteneur signale la difficulté d'obtenir le matériel pour valider. Ces PR ne corrigent pas le composant noyau. [#47556][ms-47556] · [#47968][ms-47968] · [Réponse du mainteneur][ms-47556-maintainer] · [PR #48051][ms-48051] | Maintenir l'interdiction des deux appels. Vérifier l'absence d'import et d'appel dans les chemins de découverte des capacités. |
| LG UltraWide, écran noir après reprise, commentaire sur #47556 | Le rapporteur décrit un écran sans image ni OSD malgré des réponses DDC et un état On déclaré. Une coupure de l'alimentation aurait rétabli l'écran. L'attribution à la même cause que le bugcheck est une hypothèse du commentaire. [Signalement][ms-lg-black] | Une réponse `0xD6` On établit l'état VCP déclaré. La qualification du réveil doit aussi observer image et USB lorsque ces propriétés comptent. |
| Samsung Odyssey G7 (`SAM105C`), #50449 | Le rapporteur décrit un écran durablement inerte après Off (Hard). Lorsque les outils Windows n'exposaient plus de cible utilisable, il a retrouvé un canal DDC/CI depuis un autre hôte, en HDMI direct, et rapporte un réveil après On. La seconde anomalie rapportée a une cause indéterminée. La PR #50458 ajoute un veto de `0xD6 = 0x05` par modèle et des restrictions par instance. Son commit de fusion appartient à une lignée distincte du SHA audité et le veto est absent de ce SHA. [#50449][ms-50449] · [Commit de #50458][ms-50458] · [Comparaison des lignées][ms-50458-compare] | La perte du transport peut dépendre du chemin et de l'hôte. Ce retour isolé ne qualifie aucun réveil automatique de PowerTamer. Évaluer la joignabilité réelle et l'effet physique par instance et par transport sous #109 et #178. |
| Acer VG240Y, #47792, et VG240Y S, #51976 | Dans le premier cas, une sélection d'entrée est suivie d'un écran noir, d'un retour à HDMI1 et d'une disparition du contrôle. Le mainteneur interprète les logs comme une perte de liaison et une découverte trop précoce. Le second rapport ouvert décrit un état sélectionné dans l'interface sans basculement physique. [#47792, analyse][ms-47792] · [#51976][ms-51976] | Tester une mutation qui fait disparaître sa propre cible. Conserver séparément réponse API, transport accessible, état lu et effet physique. |
| Écrans détectés par Windows mais absents du flyout, #47300 et #47454, et écran derrière KVM, #52127 | Les premiers rapports montrent que l'identification ou le scan Windows peuvent réussir alors que DDC n'aboutit pas. #52127 reste ouverte malgré le mode maximal. Le rapport KVM ne permet pas d'établir où la transaction est bloquée. [#47300][ms-47300] · [#47454][ms-47454] · [#52127][ms-52127] | Consigner séparément présence Windows, unicité du mapping, ouverture du handle et réponse au VCP. Tester le chemin direct et le chemin via l'intermédiaire. |
| Panneau interne sur GPU discret, #48587 | La PR fusionnée #48637 constate que le même panneau présent dans WMI peut être annoncé comme DisplayPort externe. Elle l'attribue par identité WMI et donne la priorité à cette route. [#48587][ms-48587] · [PR #48637][ms-48637] | Utiliser ce cas pour tester les changements de routage et les limites de `outputTechnology`. La contradiction de transport reste un veto pour le repli de PowerTamer. |
| Luminosité intermittente en compatibilité maximale, #49342, et écritures ignorées sur MSI G244F | Le mainteneur de #49342 rapporte des réponses instables dans les logs. Les PR #49579 et #49596 ajoutent une sonde cadencée et la réutilisation de la valeur déjà lue. Le contributeur de #52495 décrit des écritures qui réussissent côté API sans effet sur le MSI, sur HDMI et DP. La PR de vérification à la lecture est ouverte. [#49342][ms-49342] · [PR #49579][ms-49579] · [PR #49596][ms-49596] · [PR #52495][ms-52495-pr] · [Révision proposée][ms-52495-head] | Ajouter le cas « succès API, valeur inchangée » au test d'intégration de DDC. Un retry applicatif peut faire réussir une transaction ultérieure. Les valeurs de temporisation restent à mesurer pour `0xD6`. |
| Retour RDP, démarrage à froid et fausse alerte de crash | #50949 rapporte un écran absent au retour à la console et visible après un scan manuel. #52280 est clos comme doublon de #48295 et rapporte une course au démarrage. #48169 signale l'alerte récurrente sur v0.100, tandis que #48173 corrige la fenêtre de faux positif lors de la fermeture coopérative. [#50949][ms-50949] · [#52280][ms-52280] · [#48169][ms-48169] · [PR #48173][ms-48173] | Séparer autorisation locale, signal de topologie et disponibilité DDC. Tester console après RDP, ouverture de session à froid et arrêt normal pendant une transaction en cours. |

## 5. Awake et autres références PowerToys

**Awake sépare la demande système de la demande écran.** Le gestionnaire place les changements
dans une file et applique `SetThreadExecutionState` sur un même thread. Il lit l'état initial
via WTS, écoute `SessionSwitch` et recalcule la demande suite aux notifications. La PR fusionnée
#49388 a ajouté une politique qui retire `ES_DISPLAY_REQUIRED` au verrouillage lorsque
`AllowDisplayOffWhileLocked` est activé, valeur par défaut du gestionnaire, tout en conservant
les bits `ES_SYSTEM_REQUIRED | ES_CONTINUOUS` dans l'état demandé. Les tests vérifient le calcul
des bits et la transition de session. Ils attestent ce que le processus demande à Windows.
Microsoft Learn décrit les limites de l'écran verrouillé. L'issue #48965 fournit un scénario S0
pour une qualification sur matériel. Une demande soumise et la durée pendant laquelle Windows
l'honore sont deux observations indépendantes. [Gestionnaire Awake][ms-awake-manager]
· [Calcul des bits][ms-awake-calc] · [Tests de session][ms-awake-tests] · [PR #49388][ms-49388]
· [Documentation Awake][ms-learn-awake] · [Issue #48965][ms-48965]

**Coexistence avec PowerTamer.** Le core tient une requête `PowerRequestSystemRequired` par
handle, observe les bits système et écran et recueille séparément la présence et la configuration
d'Awake. Un état agrégé `ES_DISPLAY_REQUIRED` ne désigne pas le processus qui l'a causé. Le contrat
de `PowerSetRequest` prévoit aussi des limites en Modern Standby sur batterie et lors d'une
veille initiée par l'utilisateur. Tester l'ordre des événements et la concurrence Awake avec
et sans écran maintenu. Mesurer séparément demandes, délai d'extinction écran et état du système,
sur secteur et batterie si disponibles. Vérifier que PowerTamer applique sa politique de
coexistence sans effacer une demande appartenant à Awake. [Backend PowerTamer][pt-awake-native]
· [Détection d'Awake][pt-awake] · [ADR 0004][pt-adr4] · [Contrat PowerSetRequest][ms-set-request]

**FancyZones et Light Switch.** FancyZones offre une deuxième implémentation utile pour
comparer les formes des chemins PnP, des instances WMI et des sorties GDI. Sa possibilité de
conserver un nom d'affichage comme repli sert au placement de fenêtres. Elle ne suffit pas
à choisir un destinataire DDC. Light Switch applique des profils PowerDisplay à la réception
d'événements de thème. C'est un scénario de coexistence à tester quand des profils règlent
la luminosité en parallèle d'une restauration PowerTamer. Une modification externe sur une
propriété gérée doit suivre les règles d'abandon de propriété de l'ADR 0005.
[Inventaire FancyZones][ms-fz] · [Application des profils Light Switch][ms-light]
· [ADR 0005][pt-adr5]

**CLI PowerDisplay.** `list`, `capabilities` et `get` peuvent servir de points de comparaison
pour une collecte séparée. Le client envoie ses requêtes à l'application PowerDisplay via un
tube nommé. Il partage le moteur de découverte et de contrôle de PowerDisplay, avec ses
limites d'accès et d'attribution. Ce chemin ne fournit donc aucune contre-preuve indépendante
lorsqu'une cible n'a pas de handle. Lancer PowerDisplay pour cette comparaison peut lui-même
déclencher la lecture de la chaîne MCCS. Réserver cette comparaison à un protocole matériel
autorisé et isolé des autres écrivains DDC. [Commandes CLI][ms-cli] · [Client IPC][ms-cli-pipe]
· [Découverte DDC][ms-caps]

## 6. Recommandations par bénéfice concret

Le classement privilégie d'abord le retour du poste à un état utilisable, puis le risque
d'agir sur le mauvais écran, puis les gains de fiabilité en usage courant. Les délais Microsoft
sont des valeurs du code de référence. Leur transfert exige une mesure sur les chemins
et les appareils visés.

| Rang | Bénéfice et recommandation | Preuve de réussite |
| --- | --- | --- |
| **1** | **Rétablir un poste utilisable et clore le bon incident.** Qualifier #181 avec la campagne #109/#179 et conserver le refus de réveil par connecteur sans handle utilisable. Garder l'interdiction des appels de chaîne MCCS dans les critères de revue du futur travail ADR 0011. [ADR 0019][pt-adr19] · [Campagne #109][pt-campaign] · [ADR 0011][pt-adr11] | Relever sur une même chronologie l'absence de l'instance, la disponibilité cible, l'ouverture native, l'effet du bouton, le retour sur chemin actif et le sort du journal. Retour précoce ou tardif, expiration et redémarrage produisent chacun le statut correct. Aucun On ne part pour clôturer par chemin actif. Le journal garde l'obligation lorsque la preuve est inconnue. |
| **2** | **Éviter une fausse absence et une écriture au mauvais écran.** Propager la complétude de l'inventaire jusqu'au jugement d'absence, en couvrant les erreurs partielles. Évaluer le retry taille/requête DisplayConfig sur `ERROR_INSUFFICIENT_BUFFER`. Conserver l'ID opaque et le veto d'ambiguïté. Employer le rapprochement WMI uniquement pour l'inventaire si le dimming interne entre dans le périmètre. [Inventaire Microsoft][ms-inventory] · [Découverte PowerTamer][pt-discovery] · [Veto ADR 0012][pt-adr12] | Injecter la disparition d'un enfant, un échec de `GetMonitorInfoW`, une permutation de deux écrans identiques, une reconnexion sur le mauvais port et un changement de taille pendant l'appel natif. Mesurer zéro écriture sur une cible ambiguë et zéro résolution ou alerte déduite d'une capture partielle. |
| **3** | **Réduire les transactions inutiles et les échecs transitoires.** Adapter les catégories de PowerDisplay à la sémantique du worker `0xD6`. Sur handle invalide, fermer et réouvrir après une découverte autorisée. Sur défaut transitoire, utiliser le budget de retry existant et revérifier la génération. Utiliser la lecture faite dans la même opération sans la répéter si elle répond déjà à la question. Séparer lecture courante, cache et valeur inconnue. [Classifieur][ms-errors] · [Sonde][ms-probe] · [PR #49596][ms-49596] · [Tests des suivis][pt-followups] | Dans le backend injecté, vérifier l'ordre et le nombre exact des lectures et écritures pour refus définitif, erreur transitoire, handle mort et changement d'autorisation. Tester aussi le succès natif sans changement d'état. Un refus VCP dans la découverte ne retire ni le droit ni l'obligation d'une reprise déjà autorisée. |
| **4** | **Détecter les régressions du chemin natif avant les essais matériels.** Reprendre les assertions driver-backed de PowerDisplay sur deux écrans, et faire produire au fixture des scénarios `0xD6` propres à PowerTamer. Vérifier le journal, l'identité et les compteurs du pilote, en plus de l'état visible. [PR #51855][ms-51855] · [Fixture PowerDisplay][ms-virtual] · [Tests connecteur PowerTamer][pt-ctests] | L'écriture sur le premier écran laisse le second intact. Départ et retour reproduisent identités et compteurs natifs. Rejet, succès sans effet, retour exact et retour ambigu donnent les bons résultats durables. Un job qui exige le fixture échoue explicitement si celui-ci manque. Les cas HPD, firmware, KVM, USB et S0 restent dans la campagne matérielle. |
| **5** | **Réduire les diagnostics ambigus de keep-awake.** Reprendre les tests purs d'Awake sur état initial et transitions. Vérifier les états inconnus et la coexistence avec les demandes agrégées vues par PowerTamer. [Tests Awake][ms-awake-tests] · [Tests du calcul Awake][ms-awake-calc-tests] · [Observations PowerTamer][pt-awake-native] | Rejouer verrouillage au démarrage, déverrouillage, retour de veille et changement d'alimentation. Un événement ou un bit seul ne donne ni l'identité du titulaire de la requête ni une preuve de réveil matériel. |
| **6** | **Limiter une éventuelle boucle de crash future.** Réutiliser le test de marqueur orphelin et des échecs intermédiaires si une nouvelle I/O a besoin de désactivation durable. Exiger un marqueur publié avant admission du chemin risqué et préserver toute reprise On autorisée. L'inventaire v0.1 évite déjà le déclencheur documenté. [Tests de marqueur][ms-scope-tests] · [Tests de quarantaine][ms-crash-tests] · [ADR 0005][pt-adr5] | Simuler un arrêt de processus à la frontière via un test isolé du noyau. Vérifier l'idempotence et la conservation de l'intention Off. Une erreur d'écriture du marqueur bloque le chemin que ce marqueur devait protéger. |

Les cinq tests virtuels Microsoft observés couvrent l'identité et la luminosité indépendantes,
le hot-plug, la disparition des deux écrans puis leur retour, la luminosité non prise en charge,
et l'absence de faux succès persisté lors du rejet d'une écriture. Le pilote IddCx rend
observables les appels natifs et les transitions de topologie. Les tests de PowerTamer injectent
déjà la disparition, les vérifications bornées, les ambiguïtés et les workers bloqués. L'intérêt
du fixture est de vérifier le passage réel par Windows et le journal pour quelques cas bien
choisis. Le code PowerToys est sous licence MIT. Un emprunt de code doit préserver ses mentions.
[Tests virtuels][ms-virtual] · [Design et périmètre du fixture][ms-design]
· [Tests PowerTamer][pt-lifecycle] · [Licence][ms-license]

Les recommandations de récupération et de qualification s'inscrivent dans #109 et #179.
L'évidence par instance et les variantes d'Off relèvent de #16 et #178. Utiliser le rapport
pour la revue de recherche #244. [Travail sur les moniteurs][pt-16] · [Suivi des variantes Off][pt-178]
· [Mandat #244][pt-244]

[ms-rev]: https://github.com/microsoft/PowerToys/commit/13ce65c1e76bf32f82c92095f1dbbade47567526
[pt-rev]: https://github.com/Aristotelesqc/PowerTamer/commit/feedc7ff4f743cd1a098177daebd60129638ebb4
[ms-inventory]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DisplayConfigInventory.cs#L20-L126
[ms-identity]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Models/MonitorIdentity.cs#L19-L81
[ms-migrator]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/MonitorIdMigrator.cs
[ms-wmi]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/WMI/WmiController.cs#L197-L299
[ms-manager]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/MonitorManager.cs#L138-L205
[ms-ops]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/MonitorManager.cs#L99-L133
[ms-operation]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/MonitorManager.cs#L659-L695
[ms-phys]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/MonitorDiscoveryHelper.cs#L22-L83
[ms-bind]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiController.cs#L718-L857
[ms-native]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiNative.cs#L25-L61
[ms-scope-start]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiController.cs#L208-L248
[ms-caps]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiController.cs#L421-L514
[ms-open]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiController.cs#L648-L702
[ms-runtime]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcCiController.cs#L867-L944
[ms-handles]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/PhysicalMonitorHandleManager.cs
[ms-watcher]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay/Helpers/DisplayChangeWatcher.cs#L203-L365
[ms-probe]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/VcpFeatureProbeService.cs
[ms-errors]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Drivers/DDC/DdcErrorClassifier.cs
[ms-list]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Models/BuiltInMonitorBlacklist.json
[ms-scope]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/CrashDetectionScope.cs
[ms-recover]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib/Services/CrashRecovery.cs
[ms-light]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay/ViewModels/MainViewModel.Settings.cs#L259-L365
[ms-fz]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/fancyzones/FancyZonesLib/MonitorUtils.cpp#L166-L282
[ms-idtests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib.UnitTests/MonitorIdentityTests.cs#L41-L109
[ms-probetests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib.UnitTests/VcpFeatureProbeServiceTests.cs
[ms-evidencetests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib.UnitTests/VcpDiscoveryEvidenceTests.cs#L19-L114
[ms-scope-tests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib.UnitTests/CrashDetectionScopeTests.cs
[ms-crash-tests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Lib.UnitTests/CrashRecoveryTests.cs
[ms-virtual]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.UITests/PowerDisplayVirtualMonitorTests.cs
[ms-design]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/doc/devdocs/modules/powerdisplay/design.md#ui-tests
[ms-license]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/LICENSE
[ms-awake-manager]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/awake/Awake/Core/Manager.cs#L64-L191
[ms-awake-calc]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/awake/Awake/Core/AwakeStateCalculator.cs
[ms-awake-calc-tests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/awake/Awake.UnitTests/AwakeStateCalculatorTests.cs
[ms-awake-tests]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/awake/Awake.UnitTests/SessionStateControllerTests.cs
[ms-win-ddc]: https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-capabilitiesrequestandcapabilitiesreply
[ms-learn]: https://learn.microsoft.com/en-us/windows/powertoys/power-display#before-you-enable-power-display
[ms-learn-awake]: https://learn.microsoft.com/en-us/windows/powertoys/awake#lock-screen-behavior
[ms-set-request]: https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest#remarks
[ms-47556-maintainer]: https://github.com/microsoft/PowerToys/issues/47556#issuecomment-4505498427
[ms-lg-black]: https://github.com/microsoft/PowerToys/issues/47556#issuecomment-4365462785
[ms-47792]: https://github.com/microsoft/PowerToys/issues/47792#issuecomment-4474660897
[ms-52432-head]: https://github.com/microsoft/PowerToys/pull/52432/commits/2c9c3c16de89dc5d90767ee16d686c4089633330
[ms-52495-head]: https://github.com/microsoft/PowerToys/pull/52495/commits/d6f6f13f16d7fb8b269cf04097b186309fd3044c
[pt-adr4]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/docs/adr/0004-tier-state-machine.md
[pt-adr5]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/docs/adr/0005-mutation-journal.md
[pt-adr11]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/docs/adr/0011-monitor-capabilities.md
[pt-adr12]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/docs/adr/0012-connector-scoped-monitor-recovery.md
[pt-adr19]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/docs/adr/0019-monitor-loss-at-return.md
[pt-discovery]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/monitors/discovery.rs#L59-L150
[pt-identity]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/monitors/identity.rs#L52-L162
[pt-ddc]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/monitors/ddc.rs#L114-L296
[pt-ccd]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/monitors/connection/win32.rs#L31-L66
[pt-budgets]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/mod.rs#L25-L43
[pt-worker]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/worker.rs
[pt-reconcile]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/reconcile.rs#L83-L173
[pt-return]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/reconcile.rs#L636-L695
[pt-journal]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/journal/store.rs#L532-L655
[pt-hardware]: https://github.com/Aristotelesqc/PowerTamer/issues/109#issuecomment-7489632399
[pt-campaign]: https://github.com/Aristotelesqc/PowerTamer/issues/109#issuecomment-7641743717
[pt-179]: https://github.com/Aristotelesqc/PowerTamer/issues/179
[pt-181]: https://github.com/Aristotelesqc/PowerTamer/pull/181
[pt-181-head]: https://github.com/Aristotelesqc/PowerTamer/pull/181/commits/fefe4ef149f4527955b30258ef06de3e560e707f
[pt-ctests]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/tests/connector.rs
[pt-followups]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/tests/followups.rs
[pt-shutdown]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/tests/shutdown.rs
[pt-lifecycle]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/workers/tests/lifecycle.rs
[pt-awake-native]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/platform/keep_awake.rs
[pt-awake]: https://github.com/Aristotelesqc/PowerTamer/blob/feedc7ff4f743cd1a098177daebd60129638ebb4/crates/powertamer/src/keep_awake.rs
[ms-47712]: https://github.com/microsoft/PowerToys/commit/95b70555bb5ecd391b51e63888cb327d17251e4a
[ms-47977]: https://github.com/microsoft/PowerToys/commit/f117bfc64e428f745838d24dbd39b5e69cbb0edd
[ms-48628]: https://github.com/microsoft/PowerToys/commit/ff3c1f9252897ab30aa8f118dc88a6e05aa86470
[ms-48637]: https://github.com/microsoft/PowerToys/commit/32ad98a0ddd30eb4fcd1113a599cb7b1c9ac78b2
[ms-49578]: https://github.com/microsoft/PowerToys/commit/32f738bd45e70cbba054a1be97ed46848f29df33
[ms-47734]: https://github.com/microsoft/PowerToys/commit/8e74eb2ba80d6df3dd78ec7aa1fe0df990932fb7
[ms-48173]: https://github.com/microsoft/PowerToys/commit/cd5027fa1a60a4f8679214149a9fdec1b23f962d
[ms-49577]: https://github.com/microsoft/PowerToys/commit/af5665eaa8de68718d330d289baa66a56ac88563
[ms-49629]: https://github.com/microsoft/PowerToys/commit/f4b3dcde03051e49cd8cafbcb5c4b7261466447d
[ms-49579]: https://github.com/microsoft/PowerToys/commit/bc2d09abe8c829e5be5f7530b08a481fc8b5ad0e
[ms-49596]: https://github.com/microsoft/PowerToys/commit/3cb3bdcd34fbd2bdfb5f090d60c91af1cb4e61f0
[ms-49388]: https://github.com/microsoft/PowerToys/commit/0825b72f96075e34c85c87da58820247698c30d0
[ms-48111]: https://github.com/microsoft/PowerToys/commit/f175a9c96ac156233b2d218dd24057a8c9f107ae
[ms-51855]: https://github.com/microsoft/PowerToys/commit/13669b7fb1fffee3c092e29210094f5f695b63ce
[ms-48051]: https://github.com/microsoft/PowerToys/commit/4edfcee87e468b99ed0acdbe620eac48292b5378
[ms-47556]: https://github.com/microsoft/PowerToys/issues/47556
[ms-47968]: https://github.com/microsoft/PowerToys/issues/47968
[ms-51976]: https://github.com/microsoft/PowerToys/issues/51976
[ms-47300]: https://github.com/microsoft/PowerToys/issues/47300
[ms-47454]: https://github.com/microsoft/PowerToys/issues/47454
[ms-52127]: https://github.com/microsoft/PowerToys/issues/52127
[ms-48587]: https://github.com/microsoft/PowerToys/issues/48587
[ms-49342]: https://github.com/microsoft/PowerToys/issues/49342
[ms-50949]: https://github.com/microsoft/PowerToys/issues/50949
[ms-52280]: https://github.com/microsoft/PowerToys/issues/52280
[ms-48169]: https://github.com/microsoft/PowerToys/issues/48169
[ms-48965]: https://github.com/microsoft/PowerToys/issues/48965
[ms-52432-pr]: https://github.com/microsoft/PowerToys/pull/52432
[ms-52495-pr]: https://github.com/microsoft/PowerToys/pull/52495
[ms-50449]: https://github.com/microsoft/PowerToys/issues/50449
[ms-50458]: https://github.com/microsoft/PowerToys/commit/1577816b077edd04405c83eb830dad6a990f6c54
[ms-50458-compare]: https://github.com/microsoft/PowerToys/compare/1577816b077edd04405c83eb830dad6a990f6c54...13ce65c1e76bf32f82c92095f1dbbade47567526
[ms-cli]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Cli/Commands/PowerDisplayRootCommand.cs#L29-L64
[ms-cli-pipe]: https://github.com/microsoft/PowerToys/blob/13ce65c1e76bf32f82c92095f1dbbade47567526/src/modules/powerdisplay/PowerDisplay.Cli/Ipc/CliPipeClient.cs#L45-L73
[pt-16]: https://github.com/Aristotelesqc/PowerTamer/issues/16
[pt-178]: https://github.com/Aristotelesqc/PowerTamer/issues/178
[pt-244]: https://github.com/Aristotelesqc/PowerTamer/issues/244
