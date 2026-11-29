# Plan de Rumby

## Objectif

Rumby est un lecteur de musique personnel en Rust pour KDE et Windows, avec Emby comme catalogue et source des fichiers audio. La priorité est la lecture sur la **Focusrite Clarett+ 2Pre USB sous Linux via PipeWire natif**, avec deux modes au choix, **bit-perfect** ou **fréquence fixe avec rééchantillonnage de haute qualité**. Le lecteur et sa télécommande MCP fonctionnent sur le réseau local, même lorsque la connexion Internet est coupée.

## Bibliothèque et interface

- Se connecter à une instance Emby locale avec un compte utilisateur. Récupérer les artistes, albums, pistes, pochettes et playlists. Charger progressivement les listes et les images pour garder l’interface fluide sur la collection actuelle, de l’ordre de 64 000 pistes si elle est intégralement indexée dans Emby.
- Utiliser les tags et les pochettes intégrés aux fichiers. Désactiver les fournisseurs de métadonnées en ligne pour la bibliothèque musicale Emby. Récupérer le fichier original via la lecture directe et vérifier que le flux permet de se déplacer dans la piste. Si la lecture directe échoue, afficher la cause à l’utilisateur.
- Lire les paroles intégrées. Utiliser celles qu’Emby expose lorsqu’elles sont complètes, avec lecture des tags du fichier original en repli. Afficher le texte simple et suivre la position de lecture pour les paroles horodatées. Vérifier les formats de tags présents dans la collection sur des fichiers représentatifs.
- Construire une interface inspirée de la disposition de Rhythmbox. Prévoir un navigateur **Artistes**, un navigateur **Albums**, une grande liste centrale pour les pistes ou la file de lecture, la pochette du morceau en cours et un volet **Paroles**. Permettre la recherche et le passage rapide de la bibliothèque à la file d’attente.
- Afficher le périphérique sélectionné, le format source, le format négocié par le flux et l’état du rééchantillonnage. Exemple d’affichage pour le flux `FLAC 16 bits / 44,1 kHz → PipeWire 24 bits / 192 kHz · rééchantillonné`. Afficher séparément la fréquence du graphe PipeWire et le format du périphérique quand on peut les observer. Afficher « format matériel non confirmé » quand cette mesure manque.

Rumby utilise l’API Emby pour parcourir la bibliothèque et lire les fichiers audio. [Documentation musicale Emby](https://emby.media/support/articles/Music-Naming.html) · [API de lecture directe](https://dev.emby.media/doc/restapi/Audio-Streaming.html)

## Sorties et modes audio

| Mode | Traitement | Comportement de la sortie |
| --- | --- | --- |
| **Bit-perfect** | Décoder le fichier dans sa résolution native. Désactiver le rééchantillonnage, le volume logiciel, ReplayGain, l’égalisation et les fondus. Conserver tous les bits utiles, même si le pilote demande un conteneur PCM plus large. | Demander la fréquence native de chaque piste. Sur PipeWire, vérifier que le flux, le graphe et la Clarett fonctionnent à cette fréquence et que le chemin audio préserve les échantillons. Si la sortie est indisponible ou que le format ne peut pas être confirmé, afficher la cause. |
| **Fréquence fixe** | Rééchantillonner en local vers la fréquence choisie avec **SoX Resampler (`libsoxr`), profil Very High Quality**. Contourner le rééchantillonneur quand la fréquence source correspond à la cible, quelle que soit la résolution du fichier. | Choisir une fréquence et un format de sortie stables pour la session. Sur PipeWire, vérifier que le graphe et la Clarett suivent la fréquence cible pour éviter un second rééchantillonnage. Garder le flux actif entre les pistes, lors d’un saut et en pause. Libérer le flux à l’arrêt. |

Le mode fixe propose **192 kHz** et laisse choisir une autre fréquence exposée par le périphérique. La Clarett annonce **44,1, 48, 88,2, 96, 176,4 et 192 kHz**, jusqu’à 24 bits utiles. Le changement de fréquence cible ou de mode déclenche une reconfiguration explicite. Pendant une pause ou un temps d’attente réseau, maintenir l’horloge de l’interface en envoyant du silence si la sortie l’exige. [Spécifications de la Clarett+ 2Pre](https://userguides.focusrite.com/hc/en-gb/articles/18577812159250-Clarett-2Pre-technical-specifications) · [Documentation du rééchantillonneur FFmpeg](https://ffmpeg.org/ffmpeg-resampler.html)

| Plateforme | Sorties prévues |
| --- | --- |
| **KDE / Linux** | **PipeWire natif** par défaut pour les deux modes, avec sélection explicite de la Clarett et vérification du routage stéréo. **PulseAudio** en option de compatibilité pour la lecture partagée. |
| **Windows** | **WASAPI exclusif** et **Focusrite USB ASIO** comme sorties sélectionnables. Vérifier les mêmes modes et les changements de fréquence avec le pilote constructeur. |

Le support des commandes de mixage et de routage de la Clarett+ 2Pre est intégré au noyau Linux depuis la version 6.7. Avec PipeWire, une fréquence suggérée par le lecteur peut être retenue lorsque les périphériques sont au repos et que le serveur l’autorise. Tester les changements de fréquence avec et sans un autre flux actif, puis vérifier la reprise après débranchement. [Noyau Linux 6.7](https://lkml.iu.edu/hypermail/linux/kernel/2311.0/01478.html) · [Propriétés PipeWire](https://docs.pipewire.org/page_man_pipewire-props_7.html) · [Mesures avec `pw-top`](https://docs.pipewire.org/page_man_pw-top_1.html) · [WASAPI exclusif](https://learn.microsoft.com/windows/win32/coreaudio/device-formats) · [Pilote Focusrite USB ASIO](https://userguides.focusrite.com/hc/en-gb/articles/21546814707474-Getting-Started-with-your-Clarett-2Pre)

## Architecture à valider

Développer le lecteur et son serveur MCP en **Rust**, avec **Cargo**. L’interface de bureau utilise **egui** sur KDE. Le port Windows reste à valider.

- **Client Emby** pour s’authentifier, parcourir le catalogue et ouvrir les originaux en lecture seule.
- **Contrôleur de lecture** propriétaire du morceau en cours, de la position et de la file. Les commandes de l’interface graphique et du serveur MCP passent par ce contrôleur dans le même ordre et reçoivent l’état actualisé de la même session.
- **Moteur audio** avec un contrat explicite sur le format demandé, le format négocié et les traitements appliqués. Prototyper d’abord en Rust avec un FLAC original fourni par Emby et un flux PCM natif PipeWire. Vérifier la négociation du format, les transitions, puis intégrer `libsoxr` pour le mode à fréquence fixe. Garder le décodage et les sorties propres à chaque plateforme derrière la même interface de lecture.

[API de flux PipeWire](https://docs.pipewire.org/group__pw__stream.html)

## Serveur MCP intégré

Le lecteur expose un point MCP **Streamable HTTP authentifié**. L’écoute se fait sur la machine locale par défaut. L’utilisateur peut activer l’accès depuis son LAN sur l’interface réseau choisie. Utiliser une authentification locale compatible avec le client retenu et contrôler l’en-tête `Origin` selon la spécification MCP. [Transport MCP Streamable HTTP](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2026-07-28/basic/transports/streamable-http.mdx)

| Fonction | Actions prévues |
| --- | --- |
| **Parcourir la bibliothèque** | Rechercher les artistes, albums et titres. Lister les playlists Emby et leurs pistes. Paginer les listes et renvoyer les identifiants Emby utiles pour sélectionner une piste. |
| **Consulter la session** | Obtenir le morceau et la position en cours, l’état lecture ou pause, la file d’attente et les morceaux suivants. |
| **Piloter la lecture** | Lancer un titre ou une entrée de la file, mettre en pause, reprendre, arrêter, passer au suivant ou au précédent et se déplacer dans la piste. |
| **Gérer la file d’attente** | Ajouter un titre, un album ou une playlist, puis déplacer ou retirer des entrées. Les commandes de file s’appliquent à la session de lecture. |

Le client distant pilote la machine qui héberge le lecteur et la Clarett. Le flux audio d’Emby est lu sur cette machine. Les commandes utilisent les identifiants du catalogue ou de la file d’attente.

## Paquets et installateur

| Plateforme | Livrable |
| --- | --- |
| **Debian et dérivées** | Un paquet `.deb` versionné pour chaque cible retenue. Déclarer les dépendances d’exécution, installer une entrée dans le menu KDE et fournir, si nécessaire, un lot de dépendances pour l’installation hors ligne sur la distribution cible. |
| **Windows** | Un installateur autonome `Setup.exe` avec les bibliothèques graphiques, audio et d’exécution nécessaires, une entrée dans le menu Démarrer et un désinstalleur. La sortie ASIO utilise le pilote Focusrite USB installé sur la machine. |

Tester les deux livrables sur des systèmes propres, sans environnement de développement, avec Internet coupé et le LAN actif. Vérifier l’installation, le lancement depuis le menu, la lecture depuis Emby, la mise à niveau avec conservation des réglages et la désinstallation. Consigner les versions de systèmes et les architectures effectivement testées.

## Étapes et critères de validation

1. **Valider l’audio PipeWire sous Linux.** Lire des FLAC d’origine depuis Emby dans l’ordre **44,1 → 96 → 192 → 44,1 kHz** avec des sources 16 et 24 bits. Relever les formats du flux et de la Clarett ainsi que la fréquence du graphe à chaque piste. Vérifier le routage stéréo et répéter le test pendant qu’une autre application joue du son. Comparer les échantillons à la source au point de capture numérique accessible et consigner ce point avec les résultats.
2. **Valider la fréquence fixe.** Rejouer la séquence à 192 kHz. Vérifier que le flux PipeWire reste actif et que la Clarett reste ouverte à la même fréquence lors de l’enchaînement automatique, d’un saut manuel et d’une pause. Répéter à une autre fréquence cible, vérifier le contournement du rééchantillonneur pour une piste déjà à la cible et écouter les transitions pour repérer les coupures ou clics. Vérifier les erreurs de périphérique occupé, de format refusé et le retour à la lecture après reconnexion USB.
3. **Livrer le lecteur KDE.** Vérifier la navigation artiste et album, la pochette, les paroles intégrées simples et horodatées, la recherche et la file. Tester la lecture, la recherche et le MCP avec la connexion Internet coupée et le LAN actif. Depuis un second appareil, consulter le morceau en cours, en lancer un autre et vérifier que l’interface graphique reflète les changements de file. Confirmer que les sauts de piste via MCP gardent le flux actif en mode fixe.
4. **Porter et tester sous Windows.** Rejouer la même série avec WASAPI exclusif et Focusrite USB ASIO. Vérifier le périphérique sélectionné, le format de sortie dans les deux modes et les transitions.
5. **Valider les installations.** Produire et tester le paquet `.deb` avec la première version KDE, puis l’installateur `.exe` avec la version Windows.

Ordre de grandeur pour une personne disposant du serveur Emby et de la Clarett sur les deux plateformes. Prévoir **environ 3 à 5 semaines pour la première version KDE**, puis **5 à 7 semaines au total avec Windows et ASIO**. Cette estimation inclut quelques jours consacrés à la fréquence fixe. Le premier essai sur le matériel permettra d’affiner le délai et de choisir le moteur audio.
