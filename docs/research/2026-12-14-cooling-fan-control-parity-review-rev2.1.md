> **Provenance.** GPT-6.2, ChatGPT PowerTamer conversation, 2026-12-14/15.
> Independent review of Gemini 4 Neon's Revision 2.1. French original transcribed into Markdown;
> interactive diagrams and charts converted to text and data tables, and chat-only citation
> markers omitted. Historical, non-normative research. The reported computations were performed
> during the original review, not rerun during this archival operation. The original scratch
> scripts are not archived here. See the separate reconciliation note for later corrections,
> particularly the orientation of fixture B4.

# Revue GPT-6.2 de la révision 2.1

C'est la meilleure version du rapport jusqu'ici, et je crois qu'on commence à atteindre le point où il faut arrêter de l'enrichir pour simplement le conserver comme référence de recherche.

Neon a pris au sérieux nos objections. Il a notamment remis en question ses propres propositions de la version précédente, ce qui est plus intéressant qu'une simple série de corrections.

**J'ai extrait et exécuté indépendamment les deux scripts Python fournis dans les annexes.** Le premier s'exécute sans erreur et toutes les assertions présentes passent. Le second reproduit exactement les 30 résultats de simulation thermique annoncés dans le rapport, soit cinq stratégies de contrôle sur six scénarios de charge.

J'ai néanmoins trouvé quelques écarts entre ce que les scripts prétendent vérifier et ce qu'ils vérifient réellement, ainsi que certains cas limites qui restent problématiques.

## 1. Résultat de la revue précédente

| Sujet | Révision 2.1 | Mon évaluation |
|---|---|---|
| Sécurité autonome du backend Fan Control | Compilateur avec validation en cinq étapes | Amélioration majeure, encore quelques réserves |
| Télémétrie NVML | Distinction entre cinq catégories de mesures | Excellent |
| Moyenne ZOH | Séparation entre validité historique et fraîcheur actuelle | Bonne solution |
| Commutativité mathématique | Matrice de propriétés algébriques | Bonne, une erreur numérique subsiste |
| Capteurs composables | DAG typé hybride | Excellente direction |
| Courbe Auto | Cinq algorithmes comparés par simulation | Contribution originale importante |
| Avoid Regions | Résolution des contraintes sur une grille quantifiée | Plus robuste, mais incomplète |
| NativeAOT | Supervision réciproque et récupération interprocessus | Très pertinent |
| Performances | Classification selon le niveau de preuve | Nettement mieux |
| Gouvernance des ADR | Distinction entre amendements, enregistrements et choix d'implémentation | Bonne |
| Reproductibilité | Deux scripts Python exécutables | Résultats partiellement vérifiés |

Le rapport conserve explicitement son caractère non normatif et respecte notre décision de mettre Cooling sur pause.

## 2. Les contributions originales de Neon

### A. Le moteur de capteurs mathématiques prend une forme beaucoup plus convaincante

Je suis particulièrement satisfait de cette partie. Neon a abandonné son modèle spécialisé `SpatialTemporal` au profit d'une architecture hybride composée de nœuds élémentaires typés.

Il a aussi fait un choix judicieux sur le plan ergonomique : proposer des presets accessibles et un éditeur séquentiel pour les utilisateurs avancés, plutôt qu'un éditeur de graphe visuel complexe ou un langage d'expressions textuelles.

Maquette conceptuelle basée sur la proposition de Neon :

```text
Custom sensor
Name: CPU thermal load
Preset: Hottest CPU cores

CPU core temperatures (24 inputs)
    → Select hottest cores: 6
    → Spatial average: Mean
    → Time average: 10 s
    + Add operation

Computed temperature: 64.2 °C
24 sources · Complete coverage
```

C'est exactement le genre de fonctionnalité qui pourrait permettre à PowerTamer de dépasser Fan Control sans rendre son utilisation ordinaire plus compliquée.

Je suis aussi d'accord avec sa décision de commencer par un module Rust interne, bien isolé, plutôt que de créer immédiatement une nouvelle crate.

### B. La distinction entre températures absolues et différences de température

Neon soulève un problème mathématique très pertinent.

Additionner deux températures absolues en Celsius ne possède pas la même signification physique qu'additionner deux puissances en watts.

| Expression | Signification physique |
|---|---|
| Moyenne de 40 °C et 60 °C = 50 °C | Valide |
| Maximum de 40 °C et 60 °C = 60 °C | Valide |
| 60 °C − 40 °C = Δ20 °C | Valide |
| 40 °C + Δ5 °C = 45 °C | Valide |
| 40 °C + 60 °C = 100 °C | Dépend arbitrairement de l'échelle |
| 40 °C × 1,1 = 44 °C | Dépend arbitrairement de l'échelle |

Cette réflexion justifie un système de types qui connaît la nature physique des données manipulées, au-delà de leur simple unité d'affichage.

**Une réserve toutefois :** l'ADR 0015 autorise actuellement la somme de mesures de même quantité et unité. Interdire la somme de températures absolues serait donc une modification normative, et pas simplement l'enregistrement d'un nouveau type de capteur.

### C. La simulation comparative des courbes Auto

C'est la partie où Neon a le plus dépassé nos demandes initiales.

Il a créé un modèle thermique synthétique comprenant une capacité thermique, une puissance dissipée, une température ambiante, une efficacité de refroidissement non linéaire et une inertie des ventilateurs. Il a ensuite comparé cinq stratégies adaptatives.

Voici les résultats que j'ai reproduits en exécutant son script :

*Comparaison des stratégies Auto (données du graphique interactif original).*

| Scénario | S1 Discrete | S2 EMA | S3 PI | S4 Trim | S4b Hystérésis |
|---|---:|---:|---:|---:|---:|
| Charge constante, max °C | 80,32 | 77,92 | 80,22 | 75,45 | 75,54 |
| Courte pointe, max °C | 57,71 | 57,44 | 57,71 | 57,31 | 57,41 |
| Gaming oscillant, max °C | 83,04 | 77,76 | 82,45 | 77,09 | 77,56 |
| Démarrage sous charge, max °C | 82,96 | 79,92 | 81,81 | 76,29 | 76,80 |
| Saturation thermique, max °C | 92,33 | 86,18 | 86,47 | 82,61 | 82,66 |
| Bruit et cadence irrégulière, max °C | 79,33 | 76,51 | 79,00 | 75,08 | 75,58 |
| Charge constante, variation cumulée | 147 | 134,2 | 117,7 | 90,3 | 95,1 |
| Courte pointe, variation cumulée | 0 | 18,3 | 0 | 27,7 | 19,9 |
| Gaming oscillant, variation cumulée | 120,4 | 86,7 | 118,4 | 210,5 | 249,4 |
| Démarrage sous charge, variation cumulée | 87 | 84 | 91,3 | 65,2 | 80,2 |
| Saturation thermique, variation cumulée | 110,4 | 109,8 | 113 | 120,3 | 125,2 |
| Bruit et cadence irrégulière, variation cumulée | 137,2 | 62,7 | 85,3 | 102,4 | 68,1 |
| Charge constante, inversions | 1 | 1 | 1 | 3 | 19 |
| Courte pointe, inversions | 0 | 1 | 0 | 1 | 1 |
| Gaming oscillant, inversions | 7 | 9 | 7 | 9 | 15 |
| Démarrage sous charge, inversions | 1 | 1 | 1 | 1 | 1 |
| Saturation thermique, inversions | 1 | 1 | 1 | 1 | 5 |
| Bruit et cadence irrégulière, inversions | 32 | 3 | 14 | 34 | 9 |

*Résultats du modèle synthétique de Neon, reproduits indépendamment. Les variations de consigne constituent un indicateur indirect du comportement acoustique, et non une mesure du bruit réel. Variation cumulée en points de pourcentage.*

Son premier algorithme, S1, se révèle effectivement moins intéressant que les autres. Il a eu le mérite de le rejeter lui-même après expérimentation.

---

## 3. J'ai poussé son expérimentation un peu plus loin

Il manque selon moi un groupe témoin dans sa simulation : **une courbe de ventilation classique, sans aucune adaptation.**

Comment savoir si son système adaptatif apporte réellement quelque chose si on ne le compare qu'à d'autres systèmes adaptatifs ?

J'ai donc repris son script et retiré le mécanisme d'ajustement adaptatif de S4b, tout en conservant sa courbe de base, son filtrage EMA et son hystérésis.

Les résultats sont intéressants.

| Scénario | S4b adaptatif | S4b sans adaptation |
|---|---:|---:|
| Charge constante | 75,54 °C | **75,37 °C** |
| Courte pointe | 57,41 °C | 57,41 °C |
| Gaming oscillant | 77,56 °C | **76,84 °C** |
| Démarrage sous charge | **76,80 °C** | 77,81 °C |
| Saturation thermique | **82,66 °C** | 84,51 °C |
| Bruit et cadence irrégulière | 75,58 °C | **73,54 °C** |

Effet de l'adaptation sur les variations de vitesse (variation cumulée en points de pourcentage) :

| Scénario | Adaptatif | Sans adaptation |
|---|---:|---:|
| Constante | 95,1 | 76,7 |
| Pointe | 19,9 | 19,9 |
| Gaming | 249,4 | 208,9 |
| Démarrage | 80,2 | 52,2 |
| Saturation | 125,2 | 118,9 |
| Bruit | 68,1 | 60,4 |

*Ma propre expérimentation, avec les mêmes paramètres thermiques et les mêmes scénarios que Neon.*

La courbe classique produit moins de variations de vitesse dans cinq scénarios sur six, avec égalité dans le sixième.

Cela ne prouve pas qu'elle soit intrinsèquement supérieure. Une température plus élevée à vitesse moyenne plus faible peut être un résultat souhaitable. Or, Neon ne mesure pas la vitesse moyenne, le bruit, l'énergie consommée ou la durée passée au-dessus de la température cible.

Mais cela démontre que **la valeur ajoutée du mécanisme adaptatif n'est pas encore établie**.

Je suis donc encore plus favorable à sa recommandation de différer Auto. Lorsque nous reprendrons cette recherche, il faudra comparer plusieurs algorithmes à de bonnes courbes classiques, sur plusieurs modèles thermiques et avec des métriques plus complètes.

## 4. Les erreurs résiduelles que j'ai identifiées

### 4.1. Les scripts ne vérifient pas toutes les fixtures annoncées

Le rapport affirme que l'annexe A permet de reproduire l'ensemble des fixtures numériques.

En réalité, j'ai inspecté les 25 assertions Python présentes dans le script.

| Groupe | Vérifié par le script fourni |
|---|---|
| A : moyennes ZOH | Oui |
| B : propriétés algébriques | Non |
| C : hystérésis | Non |
| D : courbes Trigger | Non |
| E : simulations Auto | Couvert autrement par l'annexe B |
| F : interpolation | Partiellement |
| G : calibration RPM | Non |
| H1–H8 : contraintes acoustiques | Oui |
| H : pipeline complet sur 12 cycles | Non |
| H_EXT : transitions de sécurité | Non |

Les assertions présentes passent effectivement toutes. Mais le message final `ALL REV 2.1 REFERENCE FIXTURE ASSERTIONS PASSED` donne une impression de couverture supérieure à la réalité.

Il faudrait compléter les tests ou corriger la déclaration de couverture.

### 4.2. La fixture B4 contient une erreur numérique

Neon utilise cette matrice :

| Instant | Capteur 1 | Capteur 2 | Capteur 3 |
|---|---:|---:|---:|
| t₁ | 80 | 20 | 20 |
| t₂ | 20 | 80 | 20 |
| t₃ | 50 | 50 | 50 |

Il annonce que le maximum des minima spatiaux vaut 20.

En réalité :

$$\max(20,20,50)=50$$

Et le minimum des maxima temporels vaut également :

$$\min(80,80,50)=50$$

Sa fixture B4 produit donc **50 contre 50**, et non 20 contre 50.

L'inégalité mathématique qu'il veut démontrer reste correcte. Il lui faut simplement un autre contre-exemple. C'est d'ailleurs une erreur que les assertions manquantes du groupe B auraient détectée.

### 4.3. Le solveur acoustique échoue lorsque la grille matérielle est vide

J'ai soumis son solveur à un cas supplémentaire :

- Plancher de sécurité : 52,2 %.
- Maximum admissible : 52,8 %.
- Résolution matérielle : 1 point de pourcentage.

Aucune consigne entière n'est admissible. 52 % est trop faible et 53 % est trop élevé.

Son code retourne pourtant :

```text
(52.8, 'FALLBACK_DEGENERATE_GRID')
```

Cette valeur ne peut pas être représentée par le matériel.

Le moteur devrait plutôt retourner une absence de commande admissible, accompagnée d'une demande de récupération appropriée.

Il faut distinguer deux situations :

| Situation | Comportement |
|---|---|
| Aucune consigne acoustiquement admissible | Ignorer la préférence acoustique |
| Aucune consigne matériellement et thermiquement admissible | Déclencher le chemin de sécurité qualifié |

Cette distinction est fondamentale.

### 4.4. Un problème de traduction Rust dans la moyenne ZOH

Le nouveau pseudocode Rust emploie :

```rust
let t_start = MonoNanos(t_now.0.saturating_sub(window_ns));
```

Si l'horloge virtuelle vaut 5 secondes et que la fenêtre souhaitée en vaut 10, `saturating_sub` ramène le début de fenêtre à zéro.

Le moteur pourrait alors intégrer seulement 5 secondes de données, puis diviser le résultat par 10 secondes et déclarer la fenêtre valide.

Il faut utiliser une soustraction vérifiée, ou démontrer que l'origine de l'horloge rend systématiquement ce cas impossible.

Le script Python ne comporte pas ce défaut précis. C'est donc un exemple où une référence mathématique correcte ne garantit pas que sa transcription en Rust le soit.

### 4.5. Le backend Fan Control nécessite encore une validation de bout en bout

La nouvelle proposition est beaucoup plus solide. J'aime notamment l'idée de traduire une commande manuelle par une courbe Flat protégée par une courbe Mix, plutôt que d'activer directement le mode manuel de Fan Control.

Mais son exemple JSON conserve des paramètres tels que `SelectedCommandStepUp: 8.0`.

Si cette limitation intervient après le calcul du maximum de la courbe utilisateur et de la courbe de sécurité, elle pourrait retarder l'application d'une consigne thermique urgente.

Le même problème peut se produire avec les offsets, les limites maximales ou d'autres transformations appliquées après la courbe Mix.

L'invariant à vérifier est donc que **la sortie finale de Fan Control respecte la sécurité**, pas seulement que sa courbe intermédiaire représente le maximum des deux demandes.

Je ferais de cette vérification une condition explicite de qualification dans #122.

### 4.6. La récupération matérielle demeure parfois trop simplifiée

Dans les fixtures H et H_EXT, Neon utilise directement une consigne de sécurité de 85 % après une défaillance.

Notre ADR 0015 demande en priorité un retour au mode automatique vérifié. La consigne de refroidissement élevée constitue une solution de repli lorsque ce mode est indisponible et que l'autorité matérielle est encore vérifiée.

Les fixtures devraient donc distinguer la **décision de récupération** de sa traduction en commande matérielle.

Ce détail importe lorsqu'on implémentera le moteur Rust : le moteur ne doit jamais présumer qu'il possède encore l'autorité nécessaire pour envoyer une commande.

---

## 5. Mon évaluation finale des propositions architecturales

| Proposition | Verdict |
|---|---|
| A1 : RPM estimé par calibration | À conserver |
| A2 : Solveur acoustique quantifié | À conserver, corriger les cas impossibles |
| A3 : DAG de capteurs typés | À conserver, excellente base |
| A4 : Interpolation PCHIP | À conserver |
| A5a : Validité des entrées en commande manuelle | À examiner lors de la reprise |
| A5b : Contrôle adaptatif Auto | À conserver comme recherche expérimentale |
| A6 : Niveaux de confiance tachymétrique | Très pertinent, à qualifier |
| NativeAOT dans un processus isolé | Architecture privilégiée si #125 réussit |
| Module Rust interne avant extraction en crate | D'accord |
| Compilateur de profils Fan Control | D'accord, sous réserve de qualification complète |

Je voudrais également préserver une distinction dans le moteur de capteurs : un changement de population physique, comme l'apparition ou la disparition d'un capteur, doit invalider les historiques concernés. En revanche, le simple changement de classement des cœurs les plus chauds dans un Top-N ne doit évidemment pas réinitialiser la moyenne temporelle calculée en aval.

Ce serait à préciser lors de l'implémentation du DAG.

## 6. Je crois qu'on peut arrêter la recherche ici

On a maintenant un document d'une richesse assez exceptionnelle pour un module qui demeure P2.

Pour donner une idée de sa progression :

| Version | Taille arrondie | Contenu |
|---|---:|---|
| Revision 1 | 43 Ko | Inventaire et architecture autonome |
| Revision 2 | 92 Ko | Alignement PowerTamer et formalisation |
| Revision 2.1 | 134 Ko | Mathématiques, simulations et vérification |

Je ne commanderais pas de Revision 3. Les corrections résiduelles sont désormais suffisamment localisées pour être consignées dans une revue compagnon par Claude.

Je lui demanderais de préserver le rapport 2.1, d'intégrer notre dernière revue séparément, d'enrichir les issues existantes et de consigner les amendements potentiels à l'ADR 0015 sans les adopter prématurément.

Ensuite, on termine la convergence des PR #276 et #285 et on met effectivement Cooling sur pause.

Lorsque nous reprendrons #121, nous aurons déjà :

- Une architecture normative.
- Une recherche fonctionnelle et matérielle approfondie.
- Deux prototypes graphiques consolidés.
- Une première conception du moteur mathématique.
- Des scripts de référence et des simulations reproductibles.
- Une revue indépendante des problèmes résiduels.

C'est amplement suffisant pour commencer à coder le moment venu.

**Périmètre de ma vérification :** j'ai exécuté les deux scripts originaux, inspecté leur couverture, testé des cas limites supplémentaires et réalisé ma propre comparaison avec une courbe non adaptative. Je n'ai pas effectué de nouvelle vérification exhaustive des sources matérielles, des API Windows ou des licences. Je n'ai rien modifié dans le dépôt.
