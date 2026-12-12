# Prompt de recherche — audit comparatif de PowerDisplay et PowerTamer

Le mandat d'origine demande un audit comparatif adversarial de Microsoft PowerDisplay et
PowerTamer. Étudier les différences entre leurs mécanismes de découverte et d'identification,
leurs stratégies de gestion des handles, de reconnexion et de retry, leurs protections contre
les crashs, les problèmes matériels documentés dans les issues et PR de Microsoft, les
algorithmes et tests réutilisables, les limites de PowerDisplay au regard des garanties de
récupération de PowerTamer et les autres références pertinentes de PowerToys, notamment Awake.

Examiner le code à des révisions Git épinglées. Suivre les chemins réels de découverte,
d'écriture et de reprise. Pour chaque hypothèse déterminante, chercher le cas de panne
ou d'ambiguïté qui la met en défaut. Indiquer la portée des preuves tirées du code, des
tests inspectés, des incidents rapportés, des décisions acceptées et des propositions
encore ouvertes. Conserver uniquement les informations matérielles utiles à l'analyse,
sans données d'identification propres à une machine.

Rédiger le rapport en français dans `docs/research/`, avec sa provenance et les notes
de vérification en anglais. Appuyer les affirmations sur des permaliens de source et
classer les recommandations selon leur bénéfice concret. Lier chaque recommandation
à un résultat vérifiable.
