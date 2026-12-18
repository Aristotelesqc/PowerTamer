> **Provenance.** GPT-6.2, ChatGPT PowerTamer conversation, 2026-12-14/15.
> Independent review of Gemini's initial Fan Control research report, before the Revision 2 prompt.
> Original French response transcribed into Markdown; interactive visuals are represented by their
> captions, data or textual equivalents. Original chat-specific citation markers are not portable;
> explicit source URLs from the response are retained. This is historical, non-normative research,
> not a newly verified specification. See [Revision 2 prompt](2026-12-14-cooling-fan-control-parity-prompt-rev2.md).
> The initial report is not included in this PR.

# Revue GPT-6.2 du rapport initial

J'ai lu le rapport au complet. Il est intéressant, notamment pour son inventaire des fonctionnalités de Fan Control, des algorithmes de refroidissement et des particularités matérielles. Mais il y a un problème de fond : **Gemini a conçu une architecture de remplacement de Fan Control presque à partir de zéro, plutôt qu'une implémentation adaptée à PowerTamer.**

Il le reconnaît d'ailleurs dans son introduction : il n'a pas réussi à accéder à l'issue #121. Il n'avait donc manifestement pas connaissance de l'ADR 0015 ni de plusieurs autres décisions structurantes du projet.

Je ne lui donnerais pas le statut de spécification technique. Je l'intégrerais plutôt comme **rapport de recherche externe à soumettre à une revue critique**, puis j'en extrairais les découvertes qui enrichissent réellement notre architecture.

Et il y en a plusieurs qui valent la peine d'être conservées.

## 1. Les véritables apports du rapport

J'ai contre-vérifié une partie de l'inventaire avec la documentation officielle de Fan Control, ses notes de version et les interventions de son développeur sur GitHub.

Gemini a effectivement identifié plusieurs fonctionnalités qui méritent d'être ajoutées explicitement à notre backlog.

| Fonctionnalité | État dans PowerTamer | Recommandation |
|---|---|---|
| Courbe Auto adaptative | Absente de l'ADR 0015 | Ajouter à #121 |
| Capteur provenant d'un fichier `.sensor` | Non spécifié | Ajouter aux fournisseurs de données |
| Capteur avec offset absolu ou proportionnel | Non spécifié | Ajouter au moteur de capteurs dérivés |
| Calibration Avoid Points | Non spécifié | Ajouter à #121 |
| Appairage automatique des ventilateurs | Partiellement couvert | Préciser le fonctionnement |
| Identification physique des ventilateurs | Non détaillée | Ajouter au parcours de configuration |
| Appairage None / Default / Custom | Non détaillé | Récupérer le concept |
| Offset proportionnel des courbes Sync | Non spécifié | Ajouter à #121 |
| Lecture HWiNFO Shared Memory | Non prévue explicitement | Évaluer dans la couche de collecte |
| Plugins de capteurs et de contrôle | Non prévu explicitement | Backlog à long terme |
| Gestion des conflits SMBus, EC et ISA | Partiellement couverte | Approfondir avant #125 |
| Fournisseurs AMD ADLX et Intel IGCL | Pas dans le périmètre immédiat de Cooling | Backlog matériel |

Ces découvertes sont pertinentes pour notre objectif de parité fonctionnelle. La documentation officielle confirme notamment les sept types de courbes, les quatre types de capteurs personnalisés et les différentes méthodes d'étalonnage.

### La courbe Auto

C'est probablement la plus importante omission fonctionnelle de notre ADR actuelle.

*Illustration conceptuelle de la transition vers le contrôle adaptatif. Les paliers dépendent de l'historique et de la tendance thermique, pas seulement de la température instantanée.*

Plutôt que de simplement associer une température à une vitesse, cette courbe cherche progressivement la vitesse minimale permettant de maintenir une température cible sous charge constante.

Elle augmente plus rapidement la ventilation qu'elle ne la diminue. Fan Control documente effectivement un pas réduit de moitié et un délai doublé lors du refroidissement.

C'est une fonctionnalité particulièrement intéressante pour PowerTamer, compte tenu de notre objectif plus large de gestion thermique, acoustique et énergétique.

### Les Avoid Points

Autre excellente découverte. Fan Control permet d'éviter les régimes de fonctionnement produisant des vibrations ou des résonances acoustiques.

*Exemple fictif de deux plages acoustiques indésirables.*

Je préférerais même concevoir des intervalles interdits plutôt que des points isolés, avec une hystérésis aux frontières pour éviter les oscillations. Les contraintes de sécurité thermique conserveraient toujours la priorité sur ces préférences acoustiques.

---

## 2. Les contradictions architecturales majeures

C'est ici que le rapport doit être corrigé avant de pouvoir servir de référence à nos agents.

| Sujet | Gemini | PowerTamer |
|---|---|---|
| Processus résident | Windows Service LocalSystem, Session 0 | Core résident dans la session utilisateur |
| Élévation | Service privilégié permanent | Rôles élevés activés selon les besoins, ADR 0007 |
| LibreHardwareMonitor | Sidecar C# avec runtime .NET | Prototype NativeAOT sans runtime .NET, ADR 0015 |
| Premier backend | Implémentation matérielle native | Délégation à Fan Control existant |
| NVIDIA | NVAPI | NVML en priorité |
| Collecte | Boucle matérielle fixe à 1 Hz | Couche partagée avec demande adaptative, ADR 0013 |
| IPC | Nouvelles commandes spécialisées | Contrats et protocole existants, ADR 0006 |
| Profils | Nouveau ProfileStore Cooling | Système de profils et méta-profils, ADR 0014 |
| Tray | Résident Tauri | Tray du core Rust existant |
| Interface | Reproduction fonctionnelle 1:1 | Design propre à PowerTamer |
| Ordre de développement | Matériel avant moteur | Moteur pur indépendant du matériel |

Gemini propose ces changements dans les sections 2, 3 et 6 de son rapport.

Nos décisions sont consignées dans les [ADR existantes](https://github.com/Aristotelesqc/PowerTamer/tree/dev/docs/adr).

Il ne faut surtout pas demander à Claude d'adapter automatiquement les ADR au rapport de Gemini. Cela reviendrait à remettre en question une bonne partie de l'architecture de PowerTamer sur la base d'une recherche qui n'a pas eu accès à son architecture.

### Le cas particulier de LibreHardwareMonitor

Je ne rejetterais toutefois pas la proposition du sidecar C# sans examen.

Son principal avantage est réel sur le plan architectural : l'isolation des défaillances. Une DLL NativeAOT chargée dans un processus partage son domaine de défaillance, tandis qu'un processus distinct peut être supervisé et redémarré.

Cela donne en réalité quatre options :

| Approche | Isolation des crashs | Runtime .NET | Verdict |
|---|---|---|---|
| DLL NativeAOT dans le core | Non | Non | Risque pour le core |
| DLL NativeAOT dans un helper isolé | Oui | Non | À explorer |
| Sidecar C# classique | Oui | Oui, installé ou embarqué | Solution de repli possible, nécessitant une décision |
| CLR intégré au core | Non | Oui | Peu intéressant |

La deuxième option est particulièrement intéressante et insuffisamment explorée par Gemini. Elle combine potentiellement les avantages de notre décision initiale et ceux de son rapport, sous réserve que NativeAOT fonctionne avec LHM.

Il faudrait enrichir [#125](https://github.com/Aristotelesqc/PowerTamer/issues/125) avec cette comparaison, sans changer prématurément la décision.

---

## 3. Certaines propositions de Gemini sont moins robustes que notre ADR

C'est peut-être le résultat le plus rassurant de cette comparaison : nous avons déjà réfléchi à plusieurs cas limites que le rapport traite trop sommairement.

### Capteurs manquants et moyennes temporelles

| Situation | Gemini / comportement de Fan Control | ADR 0015 |
|---|---|---|
| Capteur manquant dans un maximum | Ignoré | Résultat invalide |
| Historique temporel incomplet | Moyenne des valeurs disponibles | Couverture complète exigée |
| Échantillonnage irrégulier | Moyenne des échantillons | Pondération par la durée |
| Expiration | Principalement `Option<f32>` | Horodatage, expiration, validité et provenance |
| Soustraction | Nombre arbitraire d'opérandes | Exactement deux, ordonnés |

J'ai confirmé que Fan Control a effectivement introduit la tolérance aux valeurs nulles dans certaines opérations.

Mais reproduire ce comportement sans distinction pourrait être dangereux.

Prenons un capteur personnalisé calculant le maximum du CPU et du GPU.

| Donnée | Valeur |
|---|---|
| CPU | 42 °C |
| GPU | Indisponible (dernière lecture : 91 °C) |
| Maximum ignorant les valeurs nulles | 42 °C. Risque de réduction injustifiée du refroidissement. |
| Maximum strict de PowerTamer | Invalide. Déclenchement du comportement de sécurité qualifié. |

Je conserverais nos règles strictes par défaut. Une politique de tolérance aux données manquantes pourrait éventuellement être configurable pour certains usages de monitoring, mais ne devrait jamais neutraliser les entrées thermiques obligatoires d'un contrôle.

### Force Apply

Gemini propose de réécrire systématiquement la consigne à chaque cycle pour reprendre le contrôle lorsqu'un autre logiciel intervient.

Je suis fortement opposé à cette approche dans PowerTamer.

Notre philosophie de coexistence avec Process Lasso, iCUE, Fan Control et les autres logiciels repose sur la notion d'autorité et de propriété des ressources. Une guerre d'écritures matérielles va directement à l'encontre de cette philosophie.

Il faut détecter le conflit, identifier sa provenance lorsque possible et céder le contrôle conformément aux ADR.

### Récupération après crash

Gemini présente les panic hooks et les appels `SetDefault()` à l'arrêt comme une protection contre les ventilateurs bloqués.

C'est insuffisant.

Un processus tué brutalement, bloqué dans un appel de pilote ou victime d'une violation d'accès peut ne jamais exécuter son code de nettoyage.

Notre ADR 0015 prévoit déjà une qualification des mécanismes de récupération, une surveillance du processus responsable et des conditions de sécurité propres aux adaptateurs matériels.

De même, une déconnexion de l'interface pendant un étalonnage devrait déclencher un abandon sécurisé, mais pas une restauration aveugle d'une ancienne consigne sans revérifier l'autorité et les conditions thermiques actuelles.

---

## 4. La gestion des RPM : une découverte qui mérite une vraie discussion

Gemini affirme que Fan Control ne régule pas activement les RPM. Il utilise une table de correspondance entre la vitesse souhaitée et la puissance appliquée.

J'ai retrouvé la confirmation directement auprès de Rem0o dans sa [discussion #2333](https://github.com/Rem0o/FanControl.Releases/discussions/2333). Il explique utiliser un accès direct à un tableau en complexité O(1), sans boucle PID, et estime obtenir une précision d'environ ±50 RPM pour un ventilateur de 1 500 RPM correctement étalonné.

Cela mérite d'être intégré à nos recherches parce que notre ADR 0015 distingue actuellement la véritable commande RPM d'une approximation par conversion.

Je proposerais de distinguer trois modes :

| Mode | Fonctionnement | Avantage |
|---|---|---|
| Duty (%) | Commande directe en pourcentage | Simple et prévisible |
| RPM estimé | Conversion RPM → duty par étalonnage | Parité Fan Control, faible coût |
| RPM régulé | Commande RPM native ou boucle de rétroaction qualifiée | Précision accrue lorsque nécessaire |

Courbe d'étalonnage illustrative :

| Commande (%) | RPM |
|---:|---:|
| 20 | 400 |
| 30 | 520 |
| 40 | 720 |
| 50 | 900 |
| 60 | 1050 |
| 70 | 1220 |
| 80 | 1360 |
| 100 | 1500 |

Une consigne de 900 RPM correspond ici à une commande estimée de 50 %. La vitesse observée pourrait néanmoins être différente.

L'interface devrait clairement distinguer ces modes pour ne pas promettre une précision que le matériel ne permet pas.

Cela nécessiterait probablement un amendement ciblé à ADR 0015.

---

## 5. Ce qui manque encore au rapport

Malgré son titre *Recreating Fan Control 1:1*, le rapport ne constitue pas une spécification algorithmique exhaustive.

Il manque notamment :

- Des références précises et systématiques aux sources primaires.
- Des scénarios de test avec entrées et résultats attendus.
- Une définition rigoureuse de l'algorithme Auto, notamment de l'estimation de la tendance thermique.
- Une analyse de la complexité et de la consommation mémoire des graphes de dépendances.
- La gestion des changements de configuration pendant l'évaluation.
- La composition des opérations spatiales et temporelles imaginée par Codex.
- Une analyse des interactions avec les profils, les paliers et la gestion énergétique de PowerTamer.
- La distinction entre comportement officiellement documenté, observation empirique et proposition d'implémentation.

Par exemple, l'existence de la courbe Auto est confirmée par la documentation officielle. En revanche, celle-ci ne suffit pas à reconstituer exactement chaque détail de l'algorithme interne.

Il faut donc éviter de présenter des inférences plausibles comme des mathématiques exactes de Fan Control.

Et surtout, **je veux conserver les capteurs mathématiques avancés de Codex**, même s'ils dépassent la parité avec Fan Control. Le rapport de Gemini ne doit pas devenir un plafond fonctionnel pour PowerTamer.

---

## 6. Comment je demanderais à Claude d'intégrer ce rapport

Compte tenu de notre décision de mettre Cooling sur pause, je limiterais le travail documentaire à ceci :

| Destination | Travail |
|---|---|
| `docs/research/` | Conserver le rapport original de Gemini, avec provenance et limitations explicites |
| Rapport de revue séparé | Documenter les divergences avec PowerTamer et les vérifications externes |
| [#121](https://github.com/Aristotelesqc/PowerTamer/issues/121) | Enrichir l'inventaire fonctionnel du futur moteur |
| [#122](https://github.com/Aristotelesqc/PowerTamer/issues/122) | Documenter les divergences sémantiques à gérer dans la traduction des profils Fan Control |
| [#125](https://github.com/Aristotelesqc/PowerTamer/issues/125) | Enrichir la comparaison NativeAOT / sidecar et les risques matériels |
| [#127](https://github.com/Aristotelesqc/PowerTamer/issues/127) | Consigner les fonctionnalités graphiques futures |
| ADR 0015 | Préparer les amendements nécessaires, sans modifier silencieusement les décisions acceptées |

Conformément à nos conventions documentaires, je préserverais le rapport original de Gemini et placerais les corrections dans un document compagnon.

## 7. Est-ce que cela change le mandat immédiat de Neon ?

Très peu, finalement.

Je maintiendrais notre décision de réconcilier #276 et #285, puis de mettre Cooling sur pause.

Neon n'a pas besoin d'implémenter maintenant la courbe Auto, les plugins, HWiNFO, les assistants d'identification ou les Avoid Points simplement parce que Gemini vient de les documenter.

Il doit terminer la convergence du travail existant. Les nouvelles découvertes vont dans le backlog.

```mermaid
flowchart TD
    C["Claude: Consolidation de la recherche et du backlog"] --> P["Cooling: pause du développement"]
    N["Neon: convergence #276 et #285"] --> P
    P --> R["Retour aux priorités P0 et P1"]
    R --> F["Reprise future de #121: ADR 0015 enrichie + recherche Gemini + modèles Codex et Neon → moteur Rust canonique"]
```

## Verdict global

Le rapport de Gemini est une bonne recherche sur Fan Control, mais une proposition architecturale mal contextualisée pour PowerTamer.

Sa principale valeur réside dans l'inventaire fonctionnel, les particularités matérielles, les références aux problèmes rencontrés en production et les comportements à reproduire ou à améliorer.

Je trouve d'ailleurs encourageant que notre ADR 0015, écrite avant cette recherche, soit déjà plus rigoureuse sur plusieurs aspects fondamentaux du moteur et de sa sécurité.

**Nous disposons maintenant de trois matériaux complémentaires pour le futur développement de Cooling :**

| Source | Apport |
|---|---|
| Codex | Prototype algorithmique, composition mathématique et tests |
| Neon | Architecture graphique, objets dynamiques et dépendances |
| Gemini | Inventaire fonctionnel de Fan Control et recherche matérielle |

Le tout devra rester subordonné à l'architecture canonique de PowerTamer.

Je n'ai rien modifié sur GitHub. J'ai effectué des contre-vérifications externes ciblées, notamment sur les courbes Auto, la calibration RPM et les capteurs personnalisés, mais pas encore un audit exhaustif de toutes les affirmations matérielles, des licences ou des API du rapport.
