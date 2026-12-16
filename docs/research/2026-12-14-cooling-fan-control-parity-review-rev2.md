> **Provenance.** GPT-6.2, ChatGPT PowerTamer conversation, 2026-12-14/15.
> Review of Revision 2 before the targeted Revision 2.1 prompt. Original French text transcribed
> into Markdown; interactive charts and diagrams are represented by their captions, data or
> textual equivalents. Chat-specific citation markers are not portable; explicit source URLs
> are retained. Historical non-normative review, not a newly verified specification.
> See [Revision 2.1 prompt](2026-12-14-cooling-fan-control-parity-prompt-rev2.1.md).
> Revision 2 itself is not included in this PR.

# Revue GPT-6.2 de la révision 2

Cette deuxième version est nettement supérieure à la première. Gemini a bien exploité le contexte que nous lui avons fourni et a fait un véritable travail de révision, plutôt que de simplement adapter le vocabulaire de son rapport.

**Je considère maintenant ce rapport suffisamment pertinent pour devenir une référence de recherche importante de PowerTamer.** Je demanderais néanmoins une dernière série de corrections ciblées avant son intégration définitive par Claude. Il subsiste quelques incohérences techniques, dont une assez importante concernant le backend Fan Control.

## 1. Évaluation générale

| Dimension | Évaluation |
|---|---|
| Alignement avec l'architecture PowerTamer | Très bon |
| Respect des priorités P0/P1/P2 | Très bon |
| Inventaire fonctionnel de Fan Control | Très bon |
| Exploitation des prototypes Codex et Neon | Très bon |
| Formalisation mathématique | Bonne, avec quelques corrections |
| Recherche sur LibreHardwareMonitor | Très pertinente |
| Sécurité matérielle | Bonne, mais incomplète sur certains points |
| Traçabilité des sources | Améliorée, encore perfectible |
| Utilité pour l'implémentation de #121 | Élevée |

J'apprécie particulièrement la distinction entre `[FACT]`, `[OBS]`, `[INF]`, `[HYP]`, `[REC]` et `[AMEND]`. C'est exactement le niveau de discipline épistémique qu'il faut pour un document qui servira ensuite à des agents de développement.

Gemini indique aussi explicitement les trois commits de référence et reconnaît n'avoir consulté que notre dossier de contexte, sans prétendre avoir inspecté le dépôt complet.

## 2. Les découvertes les plus importantes

### A. L'intégration de LibreHardwareMonitor dans un processus isolé

C'est probablement l'apport architectural le plus important de cette deuxième recherche.

Gemini a approfondi la piste que je lui avais suggérée : charger la DLL NativeAOT dans un processus Rust distinct et supervisé plutôt que directement dans le core résident.

Il a notamment découvert une contrainte que nous n'avions pas explicitement considérée : **une bibliothèque NativeAOT ne peut pas être déchargée normalement avec `FreeLibrary`.** J'ai confirmé cette limitation dans la documentation officielle de Microsoft.

Architecture à privilégier si #125 réussit :

```mermaid
flowchart TD
    C["PowerTamer Core: politiques, profils, moteur Cooling, journal"] <-->|"IPC borné, supervision, watchdog"| H["Processus Rust isolé: rôle matériel de powertamer.exe"]
    H --> L["LibreHardwareMonitor NativeAOT: DLL, interface C ABI"]
    L --> P["PawnIO: accès matériel qualifié"]
```

Le processus peut être arrêté et recréé sans redémarrer le core principal. La récupération matérielle demeure toutefois soumise au journal et aux mécanismes de sécurité.

Autre découverte : LibreHardwareMonitor intègre désormais HAWK, un autre pilote matériel. Gemini recommande de vérifier que l'utilisation de LHM n'entraîne pas l'installation implicite d'un pilote que nous n'aurions pas autorisé. L'intégration de HAWK est effectivement documentée dans le dépôt upstream.

Cela enrichit considérablement le mandat de [#125](https://github.com/Aristotelesqc/PowerTamer/issues/125).

Je conserverais cependant le caractère expérimental de NativeAOT. L'incompatibilité de certaines fonctions COM et de certains chemins de `System.Management` est documentée, mais elle ne démontre pas encore que notre sous-ensemble fonctionnel de LHM sera impossible à compiler.

### B. Le moteur mathématique de capteurs

Gemini a très bien compris l'intérêt de ce que Codex avait développé. Il propose maintenant un véritable moteur générique de capteurs dérivés, réutilisable indépendamment de Cooling.

Il a également approfondi le problème de l'échantillonnage irrégulier.

Voici un de ses exemples, dont j'ai vérifié le calcul :

- Moyenne pondérée par le temps : 48 °C, (40 × 8 + 80 × 2) / 10.
- Moyenne naïve des quatre valeurs retenues : 60 °C, (40 + 40 + 80 + 80) / 4.

*La fréquence d'acquisition des échantillons ne doit pas fausser leur poids dans une moyenne temporelle.*

La méthode ZOH (*Zero-Order Hold*) prévue par notre ADR 0015 permet précisément de résoudre ce problème.

Mais Gemini va maintenant plus loin : il propose de reconstruire une chronologie commune pour des capteurs qui ne sont pas nécessairement échantillonnés simultanément, afin de calculer correctement les agrégations spatiales et temporelles de Codex.

C'est une excellente base pour #121.

### C. L'interpolation des courbes

J'ai exécuté indépendamment son exemple d'interpolation avec SciPy. Les résultats numériques de son tableau sont exacts, aux arrondis près.

Comparaison des trois interpolations (valeurs recalculées indépendamment à partir des quatre points du rapport) :

| Température (°C) | Linéaire (%) | PCHIP (%) | Spline cubique naturelle (%) |
|---:|---:|---:|---:|
| 45 | 0 | 0 | 0 |
| 45,5 | 15 | 18,53 | 15,40 |
| 46 | 30 | 30 | 30 |
| 48 | 32,86 | 36,10 | 73,75 |
| 50 | 35,71 | 40,05 | 96,47 |
| 55 | 42,86 | 44,72 | 90,37 |
| 60 | 50 | 50 | 50 |
| 70 | 75 | 71,65 | 39,85 |
| 80 | 100 | 100 | 100 |

À 70 °C, la spline cubique naturelle descend à 39,85 % alors que la température continue d'augmenter.

La méthode PCHIP conserve la forme monotone de la courbe. Elle offre donc la souplesse graphique recherchée dans les deux prototypes, sans les oscillations introduites par une spline cubique classique. Cette propriété est également documentée par SciPy.

Je suis favorable à son amendement A4.

### D. Les plages de résonance acoustique

Gemini a également trouvé un véritable problème d'ordre des opérations dans le moteur.

Supposons que le ventilateur fonctionne à 41 %, que la hausse maximale soit de 8 points par cycle et que nous voulions éviter la plage de 48 à 54 %.

- Ordre incorrect (évitement de la résonance → limitation de vitesse) : la consigne est d'abord déplacée à 55 %, puis ramenée à 49 % par la limitation de vitesse. Le ventilateur se retrouve précisément dans la plage qu'on voulait éviter.
- Ordre proposé (limitation de vitesse → évitement de la résonance) : la consigne passe à 49 %, puis le moteur saute la plage interdite pour atteindre 55 %.

L'amendement proposé est pertinent, mais il faudra formaliser cette exception à la limitation de vitesse, les contraintes de quantification matérielle et la priorité absolue des mécanismes thermiques.

---

## 3. Les erreurs importantes qui subsistent

### 3.1. Le backend Fan Control ne respecte pas encore notre contrat de sécurité

C'est ma principale réserve.

La section 5.2.D du rapport discute de la capacité à traduire les profils PowerTamer en configurations Fan Control. Mais Gemini a omis une exigence fondamentale de l'[ADR 0015 §5](https://github.com/Aristotelesqc/PowerTamer/blob/80596022f6eb37c92134e54917a47b55711a6199/docs/adr/0015-fans.md#5-ownership-privilege-and-recovery), que je viens de relire intégralement.

**Chaque contrôle délégué à Fan Control doit incorporer une courbe de sécurité thermique autonome.**

Autrement dit :

$$D_{\text{final}}=\max(D_{\text{utilisateur}},D_{\text{sécurité}})$$

Cette courbe doit continuer à fonctionner même lorsque PowerTamer cesse de fonctionner, tant que Fan Control continue son exécution.

Illustration conceptuelle, avec des températures et consignes fictives :

| Température (°C) | Courbe utilisateur (%) | Courbe de sécurité (%) | Demande effective (%) |
|---:|---:|---:|---:|
| 30 | 20 | 15 | 20 |
| 50 | 25 | 15 | 25 |
| 65 | 35 | 20 | 35 |
| 75 | 40 | 40 | 40 |
| 85 | 45 | 85 | 85 |
| 95 | 50 | 100 | 100 |

L'ADR exige aussi le maintien des planchers de sécurité validés et le refus de déléguer les contrôles dont les garanties ne peuvent être représentées dans la configuration Fan Control.

Il faut donc revoir toute la matrice de représentabilité. Un type de courbe peut être syntaxiquement représentable dans le JSON de Fan Control sans être sémantiquement compatible avec nos garanties.

C'est particulièrement important pour les moyennes temporelles, les capteurs manquants, les commandes manuelles et les arrêts à zéro RPM.

### 3.2. La télémétrie NVML ne garantit pas une véritable mesure tachymétrique

Gemini présente `nvmlDeviceGetFanSpeedRPM` comme une source de RPM.

C'est correct, mais il omet une nuance critique de la documentation NVIDIA : la valeur retournée correspond à la vitesse prévue, et peut différer de la vitesse physique si le ventilateur est bloqué.

J'ai vérifié directement la documentation NVML R620. Le même avertissement s'applique à `nvmlDeviceGetFanSpeed_v2`.

Cela signifie que nous ne pouvons pas automatiquement utiliser ces fonctions comme preuve indépendante :

- du démarrage physique d'un ventilateur ;
- de l'absence de blocage mécanique ;
- de la réussite d'un étalonnage ;
- de la vitesse réellement observée.

Cette distinction est essentielle pour #123.

En revanche, Gemini a bien identifié une nouveauté intéressante de NVML R620 : `NVML_TEMPERATURE_GPU_MAX`, qui correspond à la température de la partie la plus chaude du GPU. J'ai également confirmé son existence. Sa disponibilité sur chaque carte reste à vérifier.

### 3.3. La simulation de la moyenne ZOH comporte un cas limite

Le pseudocode de Gemini interrompt l'évaluation historique lorsqu'un échantillon est acquis à l'instant courant :

```rust
if t_acq >= t_now {
    break;
}
```

Il vérifie également l'expiration ainsi :

```rust
if seg_end > t_exp {
    return Err(InvalidReason::ExpiredGap);
}
```

Le calcul de l'intégrale est raisonnable. Mais il manque une validation distincte de la fraîcheur à l'instant courant.

Un historique peut avoir été parfaitement valide pendant les dix dernières secondes alors qu'un capteur vient tout juste de devenir indisponible. Le moteur ne doit pas pour autant produire une lecture autoritative fraîche utilisable par Cooling.

Notre ADR précise qu'une lecture **à son instant d'expiration ou après celui-ci** est inutilisable.

Il faut donc tester séparément la couverture historique, la validité actuelle et l'expiration du résultat dérivé.

### 3.4. La non-commutativité est formulée trop généralement

Gemini écrit essentiellement que la présence d'une opération non linéaire implique que l'ordre spatial/temporel change le résultat.

C'est faux en général.

Par exemple :

$$\max_t\left(\max_j T_{j,t}\right)=\max_j\left(\max_t T_{j,t}\right)$$

Le maximum des maxima reste identique, peu importe l'ordre des deux opérations, pour des données complètes sur le même domaine.

Cela n'invalide absolument pas les exemples de Codex. La moyenne des pics et le pic des moyennes donnent effectivement des résultats différents.

Il faut simplement préciser **quelles compositions commutent, lesquelles ne commutent pas et sous quelles hypothèses**. Ce serait même utile pour optimiser le futur moteur.

### 3.5. La courbe Auto demeure insuffisamment qualifiée

La proposition de Gemini est intéressante et il la présente correctement comme une reconstruction indépendante, plutôt que comme l'algorithme propriétaire exact de Fan Control.

Mais il faudrait encore étudier :

- La stabilité et les oscillations autour de la température cible.
- Les transitions entre les différentes zones.
- La vitesse initiale lorsque le moteur démarre sous forte charge.
- La réponse aux changements brusques de puissance.
- La conservation ou la réinitialisation de l'équilibre appris.
- Le comportement lorsque les ventilateurs atteignent leur limite maximale sans parvenir à maintenir la température cible.

Je ne transformerais pas encore son algorithme en spécification normative. Il mérite une simulation thermique avec inertie, délais et perturbations avant d'être adopté.

### 3.6. Les affirmations de performance restent spéculatives

Gemini annonce notamment un coût inférieur à 10 microsecondes par cycle pour certaines évaluations de capteurs.

Il ne fournit toutefois pas le benchmark Rust permettant de reproduire ce résultat.

La même réserve s'applique à certaines estimations de mémoire, de taille des bibliothèques NativeAOT et de temps de démarrage.

Ces valeurs peuvent servir d'hypothèses de départ, mais elles doivent être identifiées comme telles jusqu'à ce qu'on dispose de mesures reproductibles.

---

## 4. Mon verdict sur les amendements proposés

| Amendement | Proposition | Verdict |
|---|---|---|
| **A1** | RPM estimé par calibration | Favorable |
| **A2** | Plages acoustiques à éviter | Favorable, contraintes à préciser |
| **A3** | Moteur générique de capteurs composables | Très favorable |
| **A4** | Interpolation PCHIP optionnelle | Favorable |
| **A5a** | Assouplissement des contraintes de commande manuelle | À approfondir |
| **A5b** | Courbe Auto adaptative | Favorable au concept, recherche supplémentaire requise |

Je séparerais A5 en deux amendements indépendants. Il n'y a pas de véritable lien architectural entre les conditions d'autorisation d'une commande manuelle et l'implémentation d'une courbe adaptative.

Concernant A3, je suis favorable à la séparation logique des moteurs. Je ne déciderais pas encore qu'ils nécessitent deux nouvelles crates Cargo. Cela relève davantage de l'organisation future du code que d'une décision fondamentale d'architecture.

## 5. Ce que je changerais dans sa conception du moteur mathématique

Gemini propose notamment un type Rust `SpatialTemporal` comprenant un paramètre `order`, avec les valeurs `TimeFirst` et `SpaceFirst`.

C'est essentiellement une généralisation de ce que Codex avait réalisé. Mais je crois qu'on pourrait encore améliorer cette idée.

Plutôt que de créer une structure spécialisée pour chaque combinaison d'opérations, je préférerais que chaque opération puisse constituer un nœud typé et composable du graphe.

Exemple d'expression composée :

```mermaid
flowchart TD
    CPU["Capteurs CPU individuels"] --> N["TopN(4): sélection des quatre cœurs les plus chauds"]
    N --> M["Mean: réduction spatiale"]
    M --> T["TimeAverage(10 s): moyenne temporelle"]
    T --> R["Résultat CPU"]
    R --> MAX["Maximum"]
    GPU["Température GPU"] --> MAX
    MAX --> C["Capteur personnalisé: réutilisable dans Cooling, Monitoring et les règles"]
```

Cela nous donnerait potentiellement un moteur beaucoup plus expressif, sans avoir à introduire un véritable langage de programmation.

L'interface pourrait présenter des presets simples aux utilisateurs ordinaires, tout en permettant une composition plus poussée à ceux qui en ont besoin.

Il faudrait cependant que le système de types distingue les collections de mesures, les valeurs scalaires, les unités et les opérations temporelles. Sinon, la flexibilité deviendrait rapidement une source de configurations incohérentes.

C'est une piste que j'aimerais voir approfondie avant le développement de #121.

## 6. Ce que je ferais maintenant

Je ne commanderais pas un troisième Deep Research complet. Nous sommes rendus au stade où le coût marginal d'une nouvelle recherche générale devient moins intéressant.

Je demanderais plutôt à Gemini une **révision 2.1 ciblée** sur les erreurs relevées ci-dessus, avec trois exigences supplémentaires :

- Fournir les scripts exécutables ayant servi à valider les fixtures numériques A à H.
- Remplacer les références groupées par des liens précis associés aux affirmations qu'elles soutiennent.
- Identifier clairement les propositions qui nécessitent une validation empirique avant de pouvoir devenir des décisions architecturales.

Ensuite, Claude pourra intégrer le rapport original révisé, l'associer aux issues pertinentes et consigner les amendements proposés sans les accepter automatiquement.

Je maintiendrais entièrement notre décision de mettre Cooling sur pause. Ce rapport est désormais suffisamment riche pour que le futur agent responsable de #121 ne reparte pas de zéro.

**L'objectif immédiat demeure la convergence de #276 et #285, suivie d'un retour aux priorités du backend.**

Pour cette revue, j'ai relu le rapport complet, vérifié l'ADR 0015 directement dans le dépôt, consulté plusieurs sources primaires externes et recalculé indépendamment l'exemple PCHIP. Je n'ai pas reproduit l'intégralité des fixtures A à H, effectué de tests matériels ou vérifié exhaustivement toutes les affirmations de compatibilité et de licence. Aucune modification n'a été apportée à GitHub.
