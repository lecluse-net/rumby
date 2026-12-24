# Rumby

Rumby lit les fichiers locaux et les bibliothèques Emby, Jellyfin, Plex et Navidrome dans les formats décodés par le FFmpeg installé. Il détecte le format avec FFprobe, décode avec FFmpeg et transmet le PCM à la sortie audio choisie. Les originaux Emby prennent en charge les accès HTTP par plages, notamment pour les fichiers M4A dont l’index est en fin de fichier.

Pour les fichiers locaux et Emby, Rumby attend une demi-seconde de son décodé avant de démarrer, ou la fin du morceau si elle arrive plus tôt. Il prépare ensuite jusqu’à dix secondes de son en mémoire (file limitée à 32 Mio) pour absorber les ralentissements passagers du processeur ou du réseau. Si cette réserve s’épuise, la lecture peut encore marquer une pause. Après une coupure temporaire, Rumby tente de reprendre le flux Emby à l’octet suivant sans changer de morceau.

## Langue de l’interface

Dans **Réglages → Général → Langue de l’interface**, le choix par défaut **Langue du système** suit la langue de Windows, Linux ou macOS à chaque démarrage. Si aucune des 20 langues disponibles ne correspond, Rumby utilise l’anglais.

Choisis une langue pour la prévisualiser immédiatement. **Enregistrer les réglages** conserve ton choix pour les prochains démarrages et **Annuler** restaure le réglage précédent.

Les icônes **Aide** (?) et **À propos** (i) se trouvent à droite de **Réglages**. **F1** ouvre l’aide depuis le lecteur. **Échap** ferme la fenêtre d’aide.

## Réunir plusieurs sources

Si aucune source n’est configurée, Rumby ouvre directement **Réglages → Sources musicales** au démarrage. Une source désactivée reste configurée.

Ouvre **Réglages → Sources musicales**, puis **Ajouter une source**. Donne un nom distinct à chaque serveur, dossier ou station. Enregistre les réglages pour lancer la lecture des catalogues en arrière-plan.

À chaque lancement, Rumby synchronise les sources activées une par une, en commençant par le serveur Emby sélectionné, puis dans l’ordre des réglages. Il respecte les dossiers choisis et scanne à nouveau les dossiers locaux. Le bouton **Synchro** à côté de **Réglages** et **Actualiser les catalogues** dans les réglages relancent la même opération. Survole l’indicateur de progression pour suivre la synchronisation. En cas d’erreur, Rumby passe à la source suivante. Survole **À vérifier** pour consulter les erreurs.

Pour suspendre une source, décoche **Source activée** puis enregistre les réglages. Ses morceaux quittent la bibliothèque et la file de lecture. Les identifiants, les données indexées et les références dans les playlists locales sont conservés pour la réactivation.

| Source | Réglages |
| --- | --- |
| Emby | Adresse du serveur ou de son interface web, clé ou jeton et éventuellement nom ou identifiant du compte. Chaque serveur a ses propres dossiers et playlists. |
| Jellyfin | Adresse de base de l’API, clé ou jeton et éventuellement identifiant utilisateur. Ajoute le chemin de base si le serveur en utilise un. |
| Plex | Adresse directe de Plex Media Server et jeton `X-Plex-Token`. Rumby parcourt les bibliothèques de musique et demande les fichiers originaux. |
| Navidrome et OpenSubsonic | Adresse de base sans `/rest`. Avec une clé API, laisse le champ utilisateur vide. Pour les serveurs qui acceptent un mot de passe, renseigne les deux champs. Le serveur doit accepter `search3` avec une recherche vide et un décalage par page. |
| Dossier local | Choisis un dossier ou saisis son chemin absolu. Rumby lit les tags avec FFprobe et utilise le nom du fichier si le titre manque. |

Privilégie HTTPS. Les identifiants sont enregistrés dans le fichier privé `settings.json`, sans chiffrement. OpenSubsonic transmet les paramètres d’authentification dans la requête, qui peut figurer dans les journaux du serveur. Privilégie une clé dédiée. Modifier une adresse efface le jeton du formulaire.

Pour un **dossier local**, sélectionne la source à gauche et lance **Scanner le dossier** au centre. Rumby parcourt les sous-dossiers, récupère les pochettes intégrées ou présentes dans le dossier et ignore les fichiers inchangés aux scans suivants.

Après le scan, saisis un contact (e-mail ou URL) puis clique sur **Compléter les données manquantes** pour lancer la recherche en ligne. Rumby transmet les titres, artistes et albums disponibles à MusicBrainz et utilise les identifiants de parution pour rechercher les pochettes sur Cover Art Archive. Le contact figure dans l’en-tête des requêtes. Les résultats sont enregistrés dans SQLite. Rumby ne transmet aucun fichier audio et ne modifie pas les originaux.

Dans le catalogue SQLite existant, la colonne `tracks.source` identifie la source de chaque piste. La clé associe la source et l’identifiant du morceau. Un même fichier peut donc figurer dans deux dossiers indexés indépendamment. Au premier lancement après la mise à jour, Rumby reprend la connexion Emby existante dans la liste des sources et conserve le même fichier SQLite, même si tu retires ensuite ce serveur. Une nouvelle installation utilise `catalog.sqlite3` pour l’index commun.

La **Bibliothèque** réunit les titres, artistes et albums de tous les catalogues configurés. Double-clique sur un titre pour le lire ou utilise le clic droit pour le mettre en file d’attente.

Dans **Playlists**, crée une playlist locale. Dans la bibliothèque, utilise le clic droit puis **Ajouter à une playlist locale** pour y ajouter des morceaux. Les playlists locales sont enregistrées dans `mixes.json`. Les références indisponibles restent enregistrées.

### Partager une playlist entre plusieurs PC avec Emby

Si tes PC utilisent la même bibliothèque, ouvre la playlist locale dans **Playlists** puis clique sur **Copier sur Emby…**. Vérifie le serveur, le nom et le nombre de titres, puis clique sur **Créer sur Emby**. Sur les autres PC, utilise **Actualiser les catalogues** dans les réglages ou attends la prochaine synchronisation. La playlist est visible selon les droits de chaque compte Emby.

La copie est indépendante. Pour que tes prochaines modifications soient visibles sur les autres PC, modifie la playlist Emby. Tu peux aussi copier les favoris, l’historique ou le contenu actuel d’une playlist intelligente. Rumby envoie les titres du serveur actif dans l’ordre de la playlist et conserve la première occurrence de chaque titre.

Pour transférer une liste par fichier, attends le chargement du catalogue Emby puis utilise ces commandes dans **Playlists**.

- **Exporter en M3U…** enregistre la playlist ouverte en UTF-8, dans son ordre d’origine, avec les répétitions. La playlist doit contenir uniquement des titres du serveur Emby actif. Le fichier contient les identifiants des morceaux et les chemins fournis par le serveur, sans jeton de connexion. Si Emby masque un chemin, seul Rumby peut retrouver le titre correspondant avec sa référence `emby://audio/…`.
- **Importer un M3U…** accepte les fichiers `.m3u` et `.m3u8` en UTF-8. Sélectionne la même bibliothèque sur le PC de destination. Rumby recherche les identifiants ou les chemins absolus dans les dossiers synchronisés et indique combien de titres il a retrouvés. **Créer en local** conserve les répétitions. **Créer sur Emby** crée directement une nouvelle playlist sur le serveur. Les entrées non reconnues sont ignorées.

## Installer Rumby

- **macOS 12 ou ultérieur · Intel et Apple Silicon** — ouvre `Rumby-1.0.3-macos-universal.dmg` et glisse Rumby dans Applications. Installe FFmpeg et FFprobe avec `brew install ffmpeg` avant la première lecture. L’application utilise Core Audio et porte une signature ad hoc sans notarisation Apple. [Installation et compilation sur Mac](packaging/macos/README.md).
- **Windows 10 ou 11 x64** — ouvre `Rumby-1.0.3-windows-x64-setup.exe`. L’installateur ajoute Rumby au menu Démarrer pour ton compte et inclut FFmpeg et FFprobe. L’installateur est fourni sans signature Authenticode.
- **Debian 13 amd64** — installe le paquet `rumby_1.0.3-1_amd64.deb`. Il ajoute Rumby au menu des applications et déclare ses dépendances PipeWire, FFmpeg et KDE.

```bash
sudo apt install ./dist/1.0.3/rumby_1.0.3-1_amd64.deb
```

### Sortie audio sous Windows

Dans **Réglages → Général → Sortie audio**, choisis le mode, le périphérique et la fréquence.

L’interface Windows privilégie **WASAPI exclusif** et la fréquence **Automatique · maximum du périphérique**. Rumby teste les fréquences annoncées par le périphérique et les fréquences usuelles, puis retient la plus élevée acceptée pour les canaux à jouer. À cette fréquence, il privilégie le PCM entier 32 bits, puis 24 bits. Les pistes déjà à la fréquence retenue contournent le rééchantillonneur. La sortie ajoute un dither triangulaire uniquement lorsqu’elle doit réduire la précision du PCM entier. Les choix **Fréquence source** et les fréquences fixes, dont 192 kHz, sont disponibles.

- **WASAPI partagé** utilise le moteur audio Windows et permet d’écouter d’autres applications en même temps. En mode automatique, Rumby prend comme cible la fréquence du mixeur Windows.
- **WASAPI exclusif** réserve le périphérique pendant la lecture. La fréquence demandée doit être acceptée par le périphérique.
- **ASIO** utilise un pilote ASIO x64 fourni par le fabricant. Le mode automatique teste les fréquences usuelles auprès du pilote et prend la plus élevée acceptée. **Bit-perfect PCM · fréquence source** demande la fréquence du morceau et conserve sa résolution PCM si le pilote l’accepte, sans rééchantillonnage ni réduction de précision dans Rumby. Une sortie incapable de respecter les paramètres provoque une erreur. Une fréquence fixe différente est obtenue par rééchantillonnage avec FFmpeg. Les canaux PCM sont envoyés aux premières sorties du pilote.

Quand Rumby change la fréquence, il privilégie SoXR à une précision de 33 bits. Il est inclus dans les nouveaux installateurs Windows. Avec un ancien FFmpeg sans SoXR, Rumby utilise le rééchantillonneur FFmpeg SWR avec un filtre Kaiser de 256 coefficients. Les deux chemins calculent en double précision avec une marge de 4 dB pour réduire le risque d’écrêtage.

Sous Windows, les réglages sont dans `%APPDATA%\rumby` et le cache dans `%LOCALAPPDATA%\rumby`. Le MCP reste identifiable sous le nom `rumby` et communique avec le lecteur par un canal nommé réservé au compte Windows courant. Les commandes multimédia passent par l’intégration système de Windows.

Les scripts de reproduction des paquets se trouvent dans [packaging](packaging/README.md).

## Ouvrir l’interface sous KDE

L’interface de bureau nécessite Rust 1.92 ou plus récent, OpenGL, `pw-dump` et `kdialog`. Dans la session KDE, lancer `start.sh` depuis le dossier Rumby :

```bash
./start.sh
```

Le lanceur utilise la version optimisée de Rumby. La première compilation peut prendre quelques minutes. Pour déboguer l’interface, lance `cargo run --locked --features desktop -- gui`. Le décodage JPEG et la préparation des textures restent optimisés en mode développement.

Le premier lancement télécharge les dépendances Cargo si nécessaire. Pour ajouter un serveur Emby, ouvrir **Réglages → Sources musicales → Ajouter une source → Emby**. Renseigner son adresse, le jeton et, si nécessaire, le nom du compte ou son identifiant Emby, puis choisir **Enregistrer les réglages**. Rumby accepte l’adresse du serveur ou celle de son interface web. Les réglages, jeton compris, sont stockés dans `~/.config/rumby/settings.json` (ou sous `$XDG_CONFIG_HOME`), dans un fichier lisible uniquement par l’utilisateur. L’interface affiche uniquement les sources enregistrées. Les variables d’environnement de la ligne de commande ne créent aucune entrée.

## Apparence

Dans **Réglages → Apparence**, clique sur une vignette pour prévisualiser le thème dans Rumby. **Enregistrer les réglages** garde le choix au prochain lancement. **Annuler** rétablit le thème enregistré. La collection comprend 16 thèmes, dont **Rumby** et les deux variantes **Sombre système** et **Clair système**. Sous KDE, ces variantes reprennent la palette Qt active pour sa luminosité et la palette Breeze pour l’autre variante. Le texte de l’interface utilise 14 points logiques, avec la mise à l’échelle de l’écran.

Les autres thèmes s’appuient sur les palettes [Solarized](https://ethanschoonover.com/solarized/), [Nord](https://www.nordtheme.com/docs/colors-and-palettes/), [Dracula](https://draculatheme.com/contribute), [Gruvbox](https://github.com/morhetz/gruvbox), [Catppuccin](https://catppuccin.com/palette/), [Tokyo Night](https://github.com/tokyo-night/tokyo-night-vscode-theme), [One Dark](https://github.com/atom/one-dark-syntax), [Rosé Pine](https://rosepinetheme.com/palette/), [GitHub](https://github.com/primer/github-vscode-theme) et [Flexoki](https://stephango.com/flexoki).

## Réglages de lecture

Dans **Réglages → Général → Lecture**, la lecture sans interruption est activée par défaut. Rumby prépare le prochain titre pendant les douze dernières secondes du morceau. Lorsque le prochain titre est connu, prêt à temps et compatible avec la sortie PCM en cours, les deux morceaux utilisent le même flux audio. Le lecteur reprend la procédure habituelle si le format change, si le chargement prend trop de temps ou si le tirage aléatoire reste à faire.

**ReplayGain** utilise les données de gain fournies à FFmpeg par le morceau ou l’album. Un titre sans ces données garde son niveau initial. L’**égaliseur** propose dix bandes de 31 Hz à 16 kHz, réglables de −12 à +12 dB, et quatre préréglages. Une amplification réduit aussi le niveau global pour limiter la saturation. Ces deux traitements sont désactivés par défaut. Pour une lecture bit-perfect, laisse-les désactivés.

## Playlists personnelles et fenêtres

- **Favoris** et **Historique** restent en tête de la colonne de gauche de **Playlists**, même vides. Dans les deux modes du lecteur, clique sur l’icône de playlist dans la barre de lecture. Coche ou décoche **Favoris**, ajoute le titre à la **File d’attente** ou choisis une playlist modifiable. La liste défile sous ces deux premières actions. Un clic droit sur une sélection permet aussi de l’ajouter aux favoris. L’historique conserve les 500 dernières écoutes, de la plus récente à la plus ancienne.
- Dans **Playlists**, clique sur **＋ Playlist intelligente**, donne un nom et combine les critères artiste, album, genre, favoris et écoutes récentes. Clique sur **Enregistrer**. La playlist apparaît dans la même colonne et se met à jour à partir des sources actives. Sélectionne-la puis clique sur **Modifier les critères** pour l’ajuster.
- Ces données restent dans `listening.json`, à côté des réglages. Elles ne modifient ni les morceaux ni les playlists des serveurs. Effacer l’historique de cette vue conserve la pile du bouton Précédent.
- Le bouton **Mini-lecteur**, juste à droite de **Réglages**, réduit la fenêtre du lecteur et la garde au premier plan. À droite de la pochette, le titre et l’artiste surmontent les commandes. Le temps écoulé et la durée totale encadrent la barre de lecture. Clique sur l’icône en haut à droite pour revenir au lecteur standard. Rumby mémorise le dernier mode utilisé. Le mini-lecteur garde une hauteur fixe. Rumby mémorise sa largeur et les dimensions du lecteur standard, y compris au démarrage. Depuis le mini-lecteur, la touche **F** ouvre le lecteur standard en plein écran.
- Dans **Réglages → Apparence**, choisis **Couleurs de la pochette** pour adapter les couleurs du lecteur au titre en cours.
- Dans **Réglages → Karaoké**, active **Ouvrir le karaoké dans une fenêtre séparée**. Enregistre, ouvre le karaoké, déplace sa fenêtre sur le second écran puis appuie sur **F**. Les commandes restent accessibles sur le premier écran.

## Bibliothèque et commandes

Rumby synchronise automatiquement le catalogue et les playlists dans SQLite sous `~/.cache/rumby` (ou `$XDG_CACHE_HOME`). Au lancement suivant, le catalogue local s’affiche pendant la connexion à Emby. La première importation des pochettes continue en arrière-plan. Rumby utilise les photos et métadonnées d’Emby, les tags des fichiers et, si Emby ne fournit pas de pochette d’album, celle d’une de ses pistes. Il actualise le catalogue à intervalles de quinze minutes après la fin de la synchronisation précédente. Le bouton **Actualiser les catalogues** dans les réglages permet de déclencher une mise à jour.

Dans **Réglages → Sources musicales**, sélectionne le serveur Emby souhaité. Clique sur **Choisir les dossiers** si nécessaire. Sous **Dossiers à synchroniser**, décoche **Synchroniser toute la bibliothèque Emby**, puis coche les bibliothèques ou sous-dossiers à importer. Chaque dossier coché inclut ses descendants. **Enregistrer les réglages** relance la synchronisation avec ce choix. La bibliothèque, le MCP et le contenu affiché des playlists suivent le périmètre enregistré pour ce compte.

La barre latérale regroupe les artistes, albums, genres et années dans des listes repliables. Les listes d’artistes et d’albums ont leur propre recherche. Un clic sur un artiste ouvre sa présentation et sa discographie en grille. Chaque bloc affiche la pochette, le titre et l’année de l’album. Les albums d’un artiste sont triés par année par défaut. Le menu **Tri**, à côté de **Albums** et **Titres**, permet de passer au tri par nom. Rumby mémorise ce choix pour toutes les fiches artistes. Un clic sur un album ouvre sa fiche et ses titres. Dans **Bibliothèque**, les vues **Artistes** et **Albums** proposent la même grille que la discographie. **Titres** garde le tableau. Sur une fiche artiste, glisse la séparation sous la description pour partager la hauteur avec les albums ou les titres. Un double-clic sur une pochette ou une photo ouvre une fenêtre indépendante. La pochette **À l’écoute** suit la largeur de la colonne de droite. Glisse le séparateur au-dessus de **Paroles** pour répartir la hauteur entre les deux zones. Rumby mémorise cette proportion.

Rumby lit les paroles intégrées aux MP3 (ID3), aux FLAC et aux fichiers Ogg Vorbis ou Opus. Il privilégie les paroles horodatées quand elles sont disponibles. Pour les titres Emby, le flux reçu doit contenir les métadonnées du fichier.

**Raccourcis clavier** — Dans le lecteur et en mode karaoké, **Espace** lance la lecture ou la met en pause. **Page ↑** passe au morceau suivant et **Page ↓** revient au morceau précédent de l’historique. **F** active ou quitte le plein écran. **K** ouvre ou ferme le karaoké lorsqu’un morceau est chargé. Ces raccourcis restent inactifs pendant la saisie de texte.

Le bouton **Karaoké**, à droite de **Paroles**, superpose le texte en grand à la fenêtre. La scène conserve le format 16:9 pour garder les proportions des décors et des effets. En plein écran, des bandes noires occupent l’espace restant si nécessaire. Le karaoké reste sombre en fenêtre comme en plein écran et reprend les couleurs du thème du lecteur. Toutes les lignes défilent et la ligne synchronisée est mise en évidence. Les paroles sans repères défilent selon l’avancement du morceau quand sa durée est connue. Un défilement manuel décale ce suivi pour le morceau en cours. Les commandes de lecture se trouvent en haut à droite, avant **Ambiance du karaoké**, **Plein écran** et **Fermer**. Entre les deux vumètres à aiguilles, cliquez sur la forme d’onde ou faites glisser le curseur pour avancer ou revenir en arrière, comme dans le lecteur. En fenêtre comme en plein écran, le pointeur disparaît après une seconde d’immobilité et réapparaît dès que la souris bouge.

Dans le karaoké, clique sur l’icône aux trois lumières pour choisir une ambiance parmi les 22 proposées. Ce choix reste actif pendant la session, y compris au changement de morceau. Sélectionne **Selon la configuration** pour retrouver le mode enregistré. Fermer le karaoké rétablit aussi ce mode.

Dans **Réglages → Karaoké**, un aperçu animé permet de choisir parmi 22 ambiances. Par défaut, Rumby lit le genre du morceau. Les quatre modes s’affichent ensemble. Cliquez sur un thème pour activer **Ambiance fixe**. Une coche indique le thème choisi. Vous pouvez aussi choisir **Aléatoire par morceau**, **Selon le genre** ou **Sans image de fond**. Les réglages permettent de moduler l’intensité des effets, la réaction aux basses et de réduire les mouvements rapides.

Les 22 ambiances s’appuient sur un [catalogue embarqué de 2 877 genres et variantes](assets/ambiances/genres.txt). Les expressions complètes priment sur les mots isolés. Ainsi, le métal symphonique reprend la scène métal et des couleurs du classique. Si le genre manque ou reste inconnu, Rumby consulte son [répertoire local de 1 222 noms et variantes d’artistes](assets/ambiances/artists.txt). Par exemple, un titre de Rammstein sans genre utilise Métal, tandis qu’un titre du même groupe marqué « Soundtrack » utilise Musique de film. Sans correspondance, les effets suivent le tempo et l’énergie du morceau. Cette détection fonctionne hors ligne.

Les [15 décors illustrés](assets/ambiances/README.md), dont la cathédrale, complètent sept ambiances entièrement animées. Sur grand écran compatible, les textures UHD reconstruites avec Real-ESRGAN sont chargées à la demande. Les petites fenêtres utilisent des images plus légères.

Les jets latéraux accompagnent 24 décors animés. Rumby varie le décor d’ouverture et garde en mémoire les décors déjà passés. Chaque décor reste en place entre 1 min 57 s et 2 min 33 s si le morceau se poursuit, avec un fondu de trois secondes. Les spectacles de drones suivent leur propre durée. Les morceaux calmes peuvent faire apparaître des lanternes, des lucioles ou une pluie de pétales. Les éclairs, comètes, feux d’artifice et traversées à grande vitesse sont réservés aux morceaux rapides ou énergiques.

Les 160 drones dessinent 56 figures en trois dimensions réparties en huit chorégraphies. Aux deux spectacles d’origine s’ajoutent six séries autour de la musique, de la mer, du voyage, de la nature, des symboles et de la géométrie. Chaque spectacle dure 3 min 30 s si le titre se poursuit. Les déplacements durent 15 secondes, suivis d’une rotation lente de la figure. Des vagues colorées traversent la flotte pendant le vol. Une fois la figure formée, deux flux lumineux parcourent son contour en sens opposés. Le tempo règle la vitesse des vagues sans accélérer le vol. Cinq à sept autres décors séparent deux spectacles.

Dans les 15 décors illustrés, les éclairages suivent les sources visibles dans chaque image. Les bougies vacillent, les lampes s’intensifient, les guirlandes s’allument en cascade et les néons répondent aux basses et aux aigus. Sur la scène rock, chaque lentille émet son propre faisceau. Seules les têtes mobiles pivotent. La puissance des sources suit la stéréo. Les basses élargissent les faisceaux et les aigus font ressortir des rayons fins sur des projecteurs distincts. Quatre jets de fumée jaillissent en deux salves sur les attaques de basse et se dispersent dans les faisceaux colorés. La réduction des effets rapides conserve la brume et désactive les jets. En mode métal, la fumée monte au-dessus des coulées. En mode cinéma, les rayons du couchant traversent la vallée, les fenêtres du château s’illuminent et les cascades et le lac scintillent au rythme du morceau. Dans l’ambiance Chanson française, le phare de la tour Eiffel tourne derrière le réverbère et le feuillage. Dans la cathédrale, des nappes de brume dérivent horizontalement en montant le long des piliers. Sur chaque canal stéréo, les graves animent les bougies et les reflets au sol, les aigus éclairent les vitraux et la rosace. Les réglages d’intensité et de réduction des effets rapides s’appliquent à ces éclairages.

En mode **Sans image de fond**, six jeux de lumière se relaient toutes les 48 pulsations, avec un fondu sur les trois dernières. Les éventails violets, les lasers croisés, le plafond géométrique, les contre-jours ambrés, les rideaux de lumière et les rosaces au sol traversent une brume animée. Les basses élargissent les faisceaux et les aigus font ressortir les projecteurs de chaque côté. Le rock et le métal conservent aussi leurs rampes de scène.

Sur la piste, les danseurs restent visibles pendant les passages calmes et les changements de décor. Les danseurs marquent les coups de basse en fléchissant les genoux. Quand les frappes sont régulières, leur cadence prend le dessus sur le tempo indiqué dans le fichier. Les changements d’allure et d’amplitude s’étalent sur une à trois secondes. Pendant un break, les danseurs se balancent doucement sur quatre temps. Quand les basses reviennent, ils passent à un pas tous les deux temps, puis marquent chaque pulsation. Les grands gestes peuvent s’étaler sur plusieurs temps et chaque bras ralentit indépendamment si le mouvement devient trop brusque. En disco, les danseurs pointent l’index en diagonale, ramènent la main vers la hanche opposée et font des moulinets avec les avant-bras. Ils alternent aussi pas latéraux, touches de pied et mouvements d’épaules inspirés du [Dougie](https://commons.wikimedia.org/wiki/File:Doing_the_Dougie_(animated).gif). Les pieds restent fixes pendant les appuis. Le centre s’atténue derrière les paroles. Quand les drones arrivent, un éclairage bas maintient les silhouettes visibles.

Pour la **techno** et la **trance**, Rumby ajoute une scène de festival avec des arches lumineuses et un soleil mécanique. Les lasers se resserrent au fil de la montée puis s’ouvrent avec des gerbes d’étincelles toutes les 32 pulsations. Choisis **Selon le genre** ou **Sans image de fond** pour la détection automatique, ou sélectionne **Techno** pour essayer la scène sur un autre morceau. Les ambiances douces et le réglage **Réduire les effets rapides** conservent les éclairages plus calmes, sans foule.

Rumby utilise le genre et l’année du catalogue Emby ou des tags intégrés (ID3, FLAC et Ogg). La disco, le funk, l’électro et la pop rapide activent une piste de danse aux dalles de verre rétroéclairées. Des vagues, des damiers et des carrés concentriques s’y succèdent toutes les 24 pulsations, avec un fondu sur la dernière. Pour le classique, des jeux de lumière animent les vitraux et les reflets d’une nef gothique. Dans les décors sans image, le sol occupe le tiers inférieur de la scène. La palette privilégie les tons chauds avant 1980, les néons de 1980 à 1999, puis les tons cyan et rose. Le tempo indiqué dans les tags règle la vitesse des effets. À défaut, Rumby estime le tempo à partir des intervalles entre coups de basse.

Sans paroles, le décor central passe à pleine intensité. Quand les paroles apparaissent, seul le centre s’estompe. Les côtés gardent toute leur intensité. Avec des paroles synchronisées, deux lumières dorées annoncent la première ligne et les reprises après un long intervalle entre deux lignes. **Plein écran** étend le karaoké jusqu’aux bords de l’écran, sans cadre, avec la même transparence qu’en fenêtre. En mode fenêtré, le karaoké conserve son cadre centré. **Échap** ferme la surcouche.

Un clic sélectionne la ligne d’un titre et un double-clic lance la lecture. Au changement de morceau, la liste affichée sélectionne et centre le titre s’il y figure. Le défilement manuel reprend ensuite normalement. Le clic droit permet de mettre un titre, un album ou un artiste en file d’attente. Rumby joue ces ajouts dans leur ordre, puis reprend la liste en cours de lecture. Clique sur un en-tête pour trier le tableau. Le clic droit sur un en-tête permet de choisir les champs visibles. Glisse les séparateurs pour ajuster leurs proportions. Rumby garde ces choix séparément pour la bibliothèque, les fiches artistes, les albums, les playlists et la file d’attente, ainsi que la taille de la fenêtre. Les icônes de la barre de lecture activent la lecture aléatoire ou passent de la répétition de la liste à celle du titre. Le codec, la fréquence, le débit et le BPM disponible s’affichent sous la pochette. Le mode aléatoire et le mode de répétition sont enregistrés à chaque changement. Rumby reprend automatiquement le dernier morceau à la position enregistrée à la fermeture, avec la liste qu’il jouait et les ajouts manuels en attente. Sans session à reprendre, Rumby ouvre **Bibliothèque** et attend ton choix.

Les filtres actifs s’affichent en haut de la liste. **← Bibliothèque** ou **← Playlist** rétablit la liste complète. Sur la fiche d’un album ouvert depuis un artiste, **← Artiste** ramène à sa discographie. En aléatoire, Rumby tire le prochain titre dans la sélection affichée au moment du changement de morceau. Dans une playlist Emby, le menu **Filtrer** propose les artistes, albums, genres et années présents dans la playlist. La barre de recherche agit sur la playlist ouverte.

Dans **Playlists**, tu peux créer, renommer et supprimer les playlists Emby selon tes droits. Le clic droit sur un titre, un album ou un artiste ouvre **Ajouter à une playlist**, avec une entrée par playlist modifiable. **Ajouter à une nouvelle playlist…** ouvre un champ pour la nommer et y ajoute la sélection. Dans une playlist ouverte, le clic droit sur une piste permet aussi de la déplacer ou de la retirer. Les playlists de type fichier restent disponibles pour la lecture.

Sous KDE, les touches multimédia contrôlent la lecture de Rumby même quand sa fenêtre est en arrière-plan. Elles permettent de passer au morceau suivant ou précédent, de mettre la lecture en pause ou de l’arrêter.

**Ctrl+O** ouvre un fichier audio local. On peut aussi déposer des fichiers sur la fenêtre. La fenêtre **Réglages** permet de choisir la fréquence et le périphérique PipeWire. **Enregistrer les réglages** applique les changements audio au morceau en cours. Rumby garde la sortie active pendant la pause et entre les morceaux compatibles avec la même fréquence. **Arrêter** libère la sortie.

## Connecter un agent à Rumby

Dans **Réglages → Serveur MCP**, coche **Activer le serveur MCP au démarrage**. Rumby démarre aussitôt le serveur `rumby` dans l’application et mémorise ce choix.

- **Enregistrer la configuration MCP…** propose le fichier `rumby.mcp.json`. Importe-le dans **Galaris Desktop → MCP locaux → Importer une configuration**. Le fichier indique le chemin du binaire Rumby et la commande stdio `mcp`.
- **Télécharger le skill…** propose le fichier `rumby.md`. Importe-le dans la bibliothèque des compétences Galaris pour guider les agents sur les outils de recherche, de playlist et de lecture de Rumby.

Les agents lancés sous le même compte que Rumby accèdent à la fenêtre par un socket Unix privé sous Linux et macOS ou par un canal nommé privé sous Windows. Garde Rumby ouvert pour utiliser les outils.

- `library_search`, `library_facets`, `library_item` et `library_cover` donnent accès au catalogue, aux genres, aux années, aux fiches et aux images d’Emby. Passe `kind: "playlist"` pour lister les playlists et `playlist_id` pour lister leurs titres. La recherche renvoie `next_offset` tant qu’il reste des résultats.
- `playlist_edit` crée une playlist audio sur Emby avec `action: "create"` ou change son contenu. La suppression d’une playlist entière se fait dans l’interface de Rumby. Passe les `Id` des titres pour les ajouter et les `PlaylistItemId` des entrées pour les déplacer ou les retirer. Les écritures suivent les droits du compte Emby configuré.
- `player_status` indique le morceau actif et la vue affichée. `player_show` ouvre la bibliothèque ou ses grilles `artists` et `albums`, une fiche artiste ou album, une playlist ou la file d’attente.
- `player_play`, `player_control`, `player_queue` et `player_enqueue` pilotent la lecture, la position, la file, le hasard et la répétition. `library_sync` déclenche la synchronisation du catalogue.

## Lancer une piste

Prévoir Rust 1.88 ou plus récent, `pw-play` (testé avec PipeWire 1.6.8), FFmpeg et FFprobe, avec `libsoxr` pour le rééchantillonnage, ainsi que `curl` pour Emby. Les commandes s’exécutent depuis la racine du projet, dans un terminal de la session KDE.

```bash
wpctl status --name
cargo run --locked -- file '/chemin/vers/titre.m4a'
```

Pour Emby, renseigner l’URL de base de l’API, éventuellement avec `/emby` selon le serveur. La commande `read` saisit un jeton de session Emby ou une clé API sans l’inscrire dans l’historique du shell. Utiliser l’identifiant Emby de la piste.

```bash
export EMBY_URL='http://emby.local:8096'
read -rsp 'Jeton Emby : ' EMBY_TOKEN && printf '\n'
export EMBY_TOKEN
cargo run --locked -- emby 12345 --rate 192000
```

`--target NOM` choisit une sortie par nom de nœud ou numéro de série PipeWire. Sur la machine de référence, la sortie se nomme `alsa_output.usb-Focusrite_Clarett__2Pre_00006637-00.pro-output-0`. `--inspect` affiche les formats et quitte avant d’ouvrir le flux audio.

## Vérifier les fréquences

- Sans `--rate`, le lecteur demande la fréquence source. Il utilise du PCM entier 16 bits pour les sources jusqu’à 16 bits et un conteneur entier 32 bits pour les résolutions supérieures ou les codecs à résolution non intrinsèque.
- Avec `--rate 192000`, le lecteur utilise du PCM entier 32 bits. Si la fréquence de la source diffère, Rumby la convertit avec SoXR à une précision de 33 bits et applique une marge de 4 dB pour réduire le risque d’écrêtage des crêtes interpolées.
- Par défaut, le lecteur demande à PipeWire de désactiver le rééchantillonnage sur son flux. Si le graphe ne peut pas suivre la fréquence demandée, `--shared` autorise PipeWire à adapter le flux et demande une qualité de rééchantillonnage de 14.

Pendant la lecture, `pw-top` montre le format et la fréquence négociés. Pour la Clarett de cette machine, `/proc/asound/C2Pre/pcm0p/sub0/hw_params` donne les paramètres PCM ouverts par le pilote. La concordance des fréquences est un premier contrôle. La validation bit-perfect demande une comparaison des échantillons sur un point de capture numérique identifié.

[Plan de Rumby](PLAN.md)

## Mode instrumental

Dans le panneau **Paroles**, clique sur **Instrumental** pour retirer le chant du titre courant (fichier local ou Emby). La lecture continue pendant la préparation. Une fois le FLAC stéréo à 44,1 kHz prêt, Rumby reprend à la position courante. Pour écouter le résultat depuis le début, mets la lecture en pause au début du titre avant de lancer la préparation. Changer de titre annule le calcul et rétablit le mode original.

Sous Windows, si le chargement du moteur échoue, installe le [redistribuable Microsoft Visual C++ x64](https://aka.ms/vs/17/release/vc_redist.x64.exe).

Le calcul utilise le processeur et nécessite ONNX Runtime 1.22 ou ultérieur, inclus dans les paquets Debian et Windows 1.0.3. Pour une compilation locale, installe la bibliothèque séparément. Si nécessaire, définis `ORT_DYLIB_PATH` avec le chemin absolu de la bibliothèque partagée (`libonnxruntime.so` ou `onnxruntime.dll`) avant de lancer Rumby. Au premier usage, Rumby télécharge [UVR-MDX-NET-Inst_HQ_3](https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_3.onnx) avec curl et vérifie son SHA-256. La séparation reste locale.

Les accompagnements sont réutilisés à la prochaine activation. Ils restent sur disque sans limite automatique. Pour libérer de l’espace, supprime les fichiers FLAC du dossier `$XDG_CACHE_HOME/rumby/instrumental` (par défaut `~/.cache/rumby/instrumental`) ou `%LOCALAPPDATA%\rumby\instrumental` sous Windows. Les originaux restent intacts.
