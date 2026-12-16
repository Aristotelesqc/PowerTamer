> **Provenance.** GPT-6.2, ChatGPT PowerTamer conversation, 2026-12-14/15.
> Original proposed prompt for Revision 2, transcribed from the writing block in the conversation.
> The exact text submitted to Gemini is not independently available; this is the text supplied to the owner.
> Companion context: [curated repository handoff](2026-12-14-cooling-fan-control-parity-context.md).
> Non-normative research input. No ADR or priority changes.

# Prompt for Revision 2 (original French)

J'aimerais que tu réalises une deuxième itération approfondie de ton rapport **« Recreating Fan Control 1:1 in Rust with a Tauri/Svelte UI (Keeping LibreHardwareMonitor) »**.

Lors de ta première recherche, tu n'avais pas accès au dépôt GitHub de PowerTamer, notamment à l'issue #121 et à nos décisions architecturales. GPT-6.2, qui dispose de cet accès, a depuis analysé ton rapport, vérifié plusieurs de tes découvertes et préparé le dossier de contexte ci-joint à partir des véritables données du dépôt.

Lis intégralement ce dossier avant de poursuivre tes recherches.

## 1. Recontextualisation architecturale

Ton premier rapport proposait essentiellement une architecture autonome de remplacement de Fan Control. Or, Cooling est un module d'une application beaucoup plus vaste, dont une partie importante de l'architecture est déjà définie et implémentée.

Il faut donc adapter tes recherches à PowerTamer, notamment :

- Son core Rust résident dans la session utilisateur, sans Windows Service LocalSystem.
- Son modèle d'élévation et de récupération des mutations matérielles.
- Sa couche de collecte partagée et adaptative.
- Son système de profils et de méta-profils.
- Ses contrats IPC existants.
- Ses deux backends Cooling prévus : délégation à Fan Control dans un premier temps, puis contrôle matériel natif.
- Sa stratégie NativeAOT pour LibreHardwareMonitor.
- Ses environnements mock de conformité et d'exploration.
- Son interface Tauri/Svelte et sa bibliothèque de composants graphiques.

Les ADR acceptées constituent les décisions architecturales actuelles. Tu peux les critiquer et proposer des amendements si tes recherches le justifient, mais tu ne dois pas présumer que tes propositions remplacent les décisions existantes.

Je veux une analyse indépendante et critique. Ne considère pas non plus les suggestions de GPT-6.2 comme nécessairement justes.

## 2. Approfondissement de la recherche fonctionnelle et algorithmique

La parité fonctionnelle avec Fan Control demeure un objectif, mais elle constitue un minimum souhaité, pas un plafond.

Approfondis notamment :

- Tous les types de courbes et de capteurs personnalisés.
- Les algorithmes d'hystérésis, de temporisation, d'interpolation et de contrôle adaptatif.
- La courbe Auto et ses comportements dynamiques.
- Les mécanismes d'étalonnage et d'appairage.
- Les Avoid Points et la gestion des résonances acoustiques.
- Les différentes formes de commande en RPM.
- Les dépendances entre capteurs, courbes et contrôleurs.
- Les contraintes de sécurité et les comportements en cas de données manquantes.
- Les particularités des différents fournisseurs matériels.

Pour chaque algorithme, distingue clairement :

1. Le comportement officiellement documenté de Fan Control.
2. Le comportement attesté par des notes de version ou les interventions de son développeur.
3. Les observations empiriques reproductibles.
4. Les détails internes inconnus.
5. L'algorithme que tu proposes pour PowerTamer.

Ne présente pas une reconstruction plausible comme une reproduction exacte de l'algorithme propriétaire.

Lorsque possible, fournis des équations, du pseudocode, des invariants, des cas limites et des jeux de données synthétiques avec résultats attendus, exploitables dans des tests unitaires Rust avec une horloge virtuelle.

## 3. Exploitation des prototypes existants

Deux agents ont déjà développé des prototypes Cooling distincts dans les PR #276 et #285.

Le premier, réalisé par Codex puis amélioré par GPT-6.2, contient notamment une ébauche intéressante de moteur mathématique permettant de composer des opérations temporelles et spatiales sur les capteurs.

Le second, réalisé par Neon dans Antigravity, propose une architecture graphique plus élaborée ainsi qu'un modèle dynamique utilisant des identifiants stables et une gestion des dépendances.

Le dossier contient des extraits de leurs implémentations.

Je souhaite à terme récupérer leurs meilleures idées et porter la logique métier pertinente vers le véritable moteur Rust de PowerTamer (#121).

Accorde une attention particulière à la composition mathématique des capteurs, notamment :

- Les agrégations entre plusieurs capteurs.
- La sélection des N cœurs les plus chauds.
- Les agrégations temporelles.
- L'ordre d'application des opérations temporelles et spatiales.
- Les graphes d'expressions composables et typées.
- Les historiques avec échantillonnage irrégulier.
- La gestion de la fraîcheur, des données manquantes et des changements de définition.
- L'efficacité computationnelle et les limites de mémoire.

Ces fonctionnalités peuvent dépasser ce que Fan Control offre actuellement. Je veux explorer leur potentiel, pas les éliminer au nom de la parité.

Évalue aussi les parties des prototypes qui peuvent être portées directement en Rust, celles qui nécessitent une refactorisation et celles qui doivent être abandonnées.

## 4. Recherche matérielle et isolation des défaillances

Reprends ta comparaison des stratégies d'intégration de LibreHardwareMonitor en tenant compte de l'ADR 0015 et de l'issue #125.

Compare notamment :

- Une DLL NativeAOT chargée directement.
- Une DLL NativeAOT hébergée dans un processus Rust isolé et supervisé.
- Un sidecar C# avec runtime embarqué ou installé.
- L'hébergement du CLR dans un processus Rust.

Analyse leurs implications en matière de compatibilité, de maintenance, d'isolation des crashs, de blocage des pilotes, de récupération, de consommation de ressources, de distribution et de licences.

Approfondis également les risques associés à PawnIO, aux mutex matériels partagés, aux conflits avec d'autres logiciels, aux transitions de veille et aux API GPU.

Nous privilégions actuellement NVML pour NVIDIA. Si d'autres API permettent des fonctionnalités indispensables que NVML ne couvre pas, documente-les et justifie les compromis.

## 5. Sécurité et différences volontaires avec Fan Control

La parité ne signifie pas que nous devons reproduire les comportements problématiques de Fan Control.

Examine particulièrement les divergences entre ton premier rapport et notre ADR 0015 concernant :

- La tolérance aux capteurs manquants.
- Les moyennes temporelles avec historiques incomplets.
- Les commandes RPM estimées par rapport aux véritables commandes RPM.
- L'ordre des opérations dans le pipeline de contrôle.
- Les mécanismes de Force Apply et les conflits d'autorité.
- La récupération après crash ou blocage d'un processus.
- Les limites de sécurité, l'arrêt des ventilateurs et leur redémarrage.
- La calibration et les assistants impliquant des écritures matérielles.

Détermine quelles divergences constituent des améliorations volontaires de PowerTamer, lesquelles pourraient limiter inutilement ses fonctionnalités et lesquelles justifieraient de revoir nos décisions.

Ne considère jamais un panic hook ou une routine de nettoyage à l'arrêt comme une garantie suffisante de récupération après crash.

## 6. Architecture du moteur et interfaces

Propose une architecture détaillée du moteur Rust pur de #121, compatible avec les décisions actuelles.

Le moteur doit être indépendant du matériel, déterministe et testable avec une horloge virtuelle. La logique de calcul ne doit pas être dupliquée dans le frontend ou les mocks.

Explore notamment la possibilité de construire un moteur générique de capteurs dérivés qui puisse éventuellement être réutilisé par d'autres modules de PowerTamer.

Distingue la logique métier autoritative des interactions purement graphiques, qui peuvent légitimement demeurer dans le frontend.

Fournis des schémas architecturaux, des propositions de types Rust, des interfaces, des structures de données et une stratégie de tests. Évite toutefois de figer prématurément des contrats dont la conception nécessite encore des recherches.

## 7. Feuille de route adaptée à PowerTamer

Cooling est actuellement un chantier P2. Nous prévoyons de consolider les deux prototypes graphiques existants, puis de mettre temporairement son développement sur pause afin de revenir aux priorités P0 et P1.

Ta recherche doit préparer sa reprise future, et non déclencher immédiatement une réorganisation du projet.

Propose une séquence d'implémentation qui respecte les infrastructures existantes et leurs dépendances, notamment :

- Le moteur Rust pur.
- La couche de collecte partagée.
- Les profils et méta-profils.
- Les contrats IPC.
- Le mock de conformité utilisant le véritable moteur.
- L'intégration dans l'application réelle avec observation sans écritures matérielles.
- Le backend Fan Control.
- Les adaptateurs matériels natifs et leur qualification progressive.

Associe tes recommandations aux issues existantes. Identifie les nouvelles tâches ou les amendements aux ADR qui seraient réellement nécessaires.

## 8. Livrable attendu

Produis une **révision complète, autonome et consolidée du rapport original, en anglais**, suffisamment rigoureuse pour être intégrée ultérieurement dans `docs/research/` de PowerTamer.

Conserve et approfondis les découvertes utiles du premier rapport. Ne réduis pas cette deuxième itération à une simple liste de corrections.

Inclue également :

- Un historique des changements depuis la première version.
- Une matrice exhaustive de parité fonctionnelle.
- Une matrice des divergences avec les ADR actuelles.
- Les amendements architecturaux proposés, distincts des décisions acceptées.
- Les questions ouvertes et les hypothèses restant à vérifier.
- Les références précises aux sources primaires, versions, commits et dates lorsque disponibles.
- Une distinction explicite entre faits établis, observations, inférences, hypothèses et recommandations.

Le rapport fera ensuite l'objet d'une revue indépendante avant son intégration documentaire par Claude. Il servira notamment de référence à Neon lorsque nous reprendrons l'implémentation de #121.

Privilégie la profondeur, l'exactitude et l'utilité technique à la concision.
