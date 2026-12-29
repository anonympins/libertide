# Feuille de route des fonctionnalités pour la version 1.0.0

Ce document détaille les chantiers fonctionnels, architecturaux et ergonomiques prioritaires pour amener Libertide de la version 0.9.9 à la version de référence 1.0.0 de production.

---

## 1. Copilote vocal temps réel de bout en bout à latence ultra-faible

### Objectif
Unification du pipeline audio local (Whisper streaming $\to$ LLM local token par token $\to$ Piper VITS par paquets continus) afin de réduire la latence perçue d'échange conversationnel en dessous de 250 ms.

### Spécifications
- **Pipeline continu sans découpage de phrases** : streaming direct des tokens générés par `llama-cpp-2` vers les buffers phonétiques de synthèse vocale sans attendre la ponctuation de fin de phrase.
- **AEC adaptatif et barge-in vocal matériel** : suppression en temps réel du son synthétisé réinjecté dans le microphone, permettant à l'utilisateur de couper l'assistant d'un simple murmure même à fort volume haut-parleur.
- **Gestion des micros-pauses respiratoires** : réajustement dynamique du VAD (Voice Activity Detection) tenant compte des rythmes ventilatoires spécifiques des utilisateurs sous assistance respiratoire.

---

## 2. Contrôle par micro-mouvements faciaux et suivi de tête à 6 degrés de liberté

### Objectif
Offrir une alternative et un complément au regard (eye-tracking) pour les utilisateurs atteints de pathologies oculomotrices ou de fatigue oculaire rapide.

### Spécifications
- **Suivi de tête 6-DOF (Head-Tracking) par webcam RGB** : estimation en temps réel du lacet, tangage et roulis de la tête combinée à la translation spatiale $(X, Y, Z)$ pour déplacer le curseur sans bouger les yeux.
- **Déclencheurs par expressions faciales (Facial Gestures Click)** :
  - Clignement prolongé unilatéral (clin d'œil gauche pour clic gauche, droit pour clic droit).
  - Haussement de sourcils ou ouverture de bouche calibrée comme contacteur virtuel instantané.
- **Fusion sensorielle regard et posture** : stabilisation conjointe du regard L2CS-Net et des coordonnées de la tête pour éliminer les dérives posturales lors de sessions prolongées.

---

## 3. Mode kiosque et gestion multi-profils pour établissements de santé

### Objectif
Permettre le déploiement sécurisé de Libertide dans les hôpitaux, centres de rééducation, MAS, EHPAD et écoles spécialisées sans risque de déconfiguration accidentelle.

### Spécifications
- **Mode résident restreint (Kiosk Mode)** : verrouillage de l'interface de réglages sensibles (fournisseurs LLM, paramètres système, clés API) derrière un code PIN soignant ou une authentification physique.
- **Bascule instantanée de profil par clé USB ou carte NFC** : détection à chaud de profils `.vault` portables, chargeant instantanément la calibration du regard, la voix préférée, le mode contacteur et les alias domotiques sans redémarrer l'application.
- **Journal d'ergonomie et d'autonomie local** : métriques d'usage anonymisées 100% locales (temps d'interaction, nombre d'actions effectuées en autonomie, niveau d'effort estimé) exportables en PDF pour les bilans d'ergothérapie.

---

## 4. Intégration native des protocoles hospitaliers BACnet et Matter

### Objectif
Rendre le contrôle de la chambre et du lit médicalisé universel sans exiger une installation Home Assistant préexistante.

### Spécifications
- **Client BACnet/IP natif en Rust** : lecture et écriture directe sur les objets BACnet (`BinaryOutput`, `AnalogValue`) pour la climatisation de chambre hospitalière, les appels malades et les éclairages d'établissements.
- **Compatibilité Matter / Thread locale** : découverte mDNS et commande directe d'actionneurs domotiques compatibles Matter sans passerelle cloud.
- **Scénarios médicaux d'urgence automatisés** : protocole de détection de détresse (immobilité anormale prolongée, mots-clés d'alerte, déconnexion respiratoire) déclenchant l'ouverture immédiate des volets, l'allumage des lumières et l'envoi d'un télégramme KNX/BACnet d'urgence infirmière.

---

## 5. Enregistreur de macros visuelles par démonstration guidée par VLM

### Objectif
Permettre à un aidant ou à l'utilisateur d'enregistrer une tâche complexe sur une application quelconque (ex: envoyer un e-mail type, commander un trajet, ouvrir une visioconférence) et de la rejouer de manière fiable.

### Spécifications
- **Enregistrement par démonstration guidée** : capture des étapes clés avec photo de zone et intention sémantique au moment du clic ou de la saisie.
- **Rejeu résilient par VLM grounding** : si l'interface cible change de résolution, déplace ses boutons ou met à jour sa charte graphique, le modèle visuel retrouve les composants par analogie sémantique et compense les décalages géométriques.
- **Validation pas à pas vocale** : possibilité d'exécuter la macro étape par étape avec confirmation par contacteur ou mot de passe vocal.

---

## 6. Audit automatisé de conformité WCAG 2.2 niveau AAA et télémétrie locale

### Objectif
Garantir et certifier que l'application respecte en tout point les critères d'accessibilité les plus stricts au monde (WCAG 2.2 AAA).

### Spécifications
- **Vérificateur de contraste en continu** : analyse automatique de la luminance relative entre fond et texte sur tous les thèmes visuels, garantissant un ratio supérieur à $7:1$ pour le texte normal et $4.5:1$ pour les grands titres.
- **Contrôle des zones tactiles minimales** : application stricte de la règle des $44 \times 44$ px (et $50 \times 50$ px pour les boutons majeurs) sur tous les composants sans chevauchement de cibles.
- **Inspecteur d'ordre de tabulation et d'arbre d'accessibilité** : outil intégré d'auto-diagnostic vérifiant que chaque élément de l'interface dispose d'un nom accessible (`WidgetInfo`), d'un rôle clair et d'une prise de focus énoncée par le narrateur.

---

## 7. Synchronisation locale sécurisée sans cloud pour fauteuil et tablette

### Objectif
Assurer la continuité d'utilisation entre le poste de travail fixe, la tablette montée sur fauteuil roulant électrique et le smartphone de l'aidant sans transit par Internet.

### Spécifications
- **Maillage local P2P chiffré (mDNS + TLS/Noise protocol)** : détection mutuelle automatique des instances de Libertide sur le réseau local ou Wi-Fi direct.
- **Partage de presse-papier et d'annonces vocales** : transmission instantanée du texte dicté ou des sous-titres en direct depuis l'ordinateur vers la tablette de fauteuil ou le terminal portable.
- **Contrôle distant de secours pour aidant** : possibilité pour l'auxiliaire de vie d'assister la navigation ou d'ajuster un réglage à distance depuis un simple navigateur web local sans interrompre la session de l'utilisateur.

---

## 8. Simulateur d'accessibilité et banc de validation synthétique

### Objectif
Fournir à l'équipe de développement et aux testeurs une suite de tests automatisés simulant les handicaps physiques afin de prévenir toute régression avant la sortie 1.0.0.

### Spécifications
- **Générateur synthétique de tremblements et spasmes** : injection logicielle de bruit brownien et de sauts balistiques simulant la maladie de Parkinson et l'athétose pour valider les filtres biomecaniques (`steady_click`, `spasm_shock_guard`).
- **Simulateur de signaux EEG / EMG par LSL** : flux de données biquad simulé injectant des contractions et des clignements oculaires pour éprouver la robustesse des seuils de déclenchement.
- **Émulateur d'accès mono-contacteur à timing variable** : validation automatisée de l'arbre de navigation et de la sélection par badges avec des pressions de switch simulées et des temps de réaction irréguliers.

---

## Matrice de synthèse vers la 1.0.0

| Chantier | Domaine | Priorité | Dépendances principales |
| :--- | :--- | :--- | :--- |
| **Copilote vocal continu** | Audio / LLM / TTS | P0 | `audio.rs`, `local_llm.rs`, `tts.rs` |
| **Head-tracking & gestes faciaux** | Vision / Moteur | P0 | `eyetracking.rs`, `nokhwa`, ONNX |
| **Mode kiosque & multi-profils** | Sécurité / Santé | P1 | `fs_util.rs`, `app_settings.rs` |
| **Support BACnet/IP & Matter** | Domotique | P1 | `home_automation.rs`, socket UDP |
| **Macros visuelles par VLM** | Automatisation | P1 | `local_llm.rs`, `commands.rs` |
| **Audit WCAG 2.2 AAA in-app** | Ergonomie | P0 | `theme.rs`, `overlay.rs` |
| **Synchronisation P2P locale** | Réseau sécurisé | P2 | WebSocket TLS, mDNS |
| **Banc de simulation de handicap** | Qualité / Tests | P0 | `keyboard_hook.rs`, `tests/` |

---

## Critères de sortie pour la version 1.0.0

1. **Zéro crash et tolérance absolue aux fautes** : aucune panique possible sur le message pump de l'interface ou les drivers matériels (audio, caméra, réseau).
2. **Parité fonctionnelle complète entre Windows, macOS et Linux** : couverture de toutes les fonctionnalités sur les trois systèmes sans module exclusif manquant.
3. **Autonomie énergétique** : consommation inférieure à 2% de CPU en veille et limitation automatique du rafraîchissement à 4 FPS sur batterie.
4. **Protection stricte de la vie privée** : fonctionnement vérifié à 100% avec le câble réseau débranché en utilisant les modèles locaux (Llama, Whisper, Piper, L2CS-Net).