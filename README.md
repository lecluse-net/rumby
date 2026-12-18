# Rumby

Rumby lit les flux audio originaux d’Emby et les fichiers locaux dans les formats décodés par le FFmpeg installé. Il détecte le format avec FFprobe, décode avec FFmpeg et transmet le PCM à la sortie audio choisie. Les originaux Emby prennent en charge les accès HTTP par plages, notamment pour les fichiers M4A dont l’index est en fin de fichier.

Pour les fichiers locaux et Emby, Rumby attend une demi-seconde de son décodé avant de démarrer, ou la fin du morceau si elle arrive plus tôt. Il prépare ensuite jusqu’à dix secondes de son en mémoire (file limitée à 32 Mio) pour absorber les ralentissements passagers du processeur ou du réseau. Si cette réserve s’épuise, la lecture peut encore marquer une pause. Après une coupure temporaire, Rumby tente de reprendre le flux Emby à l’octet suivant sans changer de morceau.

## Installer Rumby

- **Windows 10 ou 11 x64** — ouvre `Rumby-0.1.4-windows-x64-setup.exe`. L’installateur ajoute Rumby au menu Démarrer pour ton compte et inclut FFmpeg et FFprobe. L’installateur est fourni sans signature Authenticode.
- **Debian 13 amd64** — installe le paquet `rumby_0.1.4-1_amd64.deb`. Il ajoute Rumby au menu des applications et déclare ses dépendances PipeWire, FFmpeg et KDE.

```bash
sudo apt install ./dist/rumby_0.1.4-1_amd64.deb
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

Le premier lancement télécharge les dépendances Cargo si nécessaire. Dans **Réglages**, renseigner l’adresse du serveur Emby, le jeton et, si nécessaire, le nom du compte ou son identifiant Emby, puis choisir **Enregistrer et connecter Emby**. Rumby accepte l’adresse du serveur ou celle de son interface web. Les réglages, jeton compris, sont stockés dans `~/.config/rumby/settings.json` (ou sous `$XDG_CONFIG_HOME`), dans un fichier lisible uniquement par l’utilisateur. Les variables `EMBY_URL`, `EMBY_TOKEN` et `EMBY_USER_ID` ont priorité au lancement.

## Apparence

Dans **Réglages → Apparence**, clique sur une vignette pour prévisualiser le thème dans Rumby. **Enregistrer les réglages** garde le choix au prochain lancement. **Annuler** rétablit le thème enregistré. La collection comprend 16 thèmes, dont **Rumby** et les deux variantes **Sombre système** et **Clair système**. Sous KDE, ces variantes reprennent la palette Qt active pour sa luminosité et la palette Breeze pour l’autre variante. Le texte de l’interface utilise 14 points logiques, avec la mise à l’échelle de l’écran.

Les autres thèmes s’appuient sur les palettes [Solarized](https://ethanschoonover.com/solarized/), [Nord](https://www.nordtheme.com/docs/colors-and-palettes/), [Dracula](https://draculatheme.com/contribute), [Gruvbox](https://github.com/morhetz/gruvbox), [Catppuccin](https://catppuccin.com/palette/), [Tokyo Night](https://github.com/tokyo-night/tokyo-night-vscode-theme), [One Dark](https://github.com/atom/one-dark-syntax), [Rosé Pine](https://rosepinetheme.com/palette/), [GitHub](https://github.com/primer/github-vscode-theme) et [Flexoki](https://stephango.com/flexoki).

## Bibliothèque et commandes

Rumby synchronise automatiquement le catalogue et les playlists dans SQLite sous `~/.cache/rumby` (ou `$XDG_CACHE_HOME`). Au lancement suivant, le catalogue local s’affiche pendant la connexion à Emby. La première importation des pochettes continue en arrière-plan. Rumby utilise les photos et métadonnées d’Emby, les tags des fichiers et, si Emby ne fournit pas de pochette d’album, celle d’une de ses pistes. Il actualise le catalogue à intervalles de quinze minutes après la fin de la synchronisation précédente. Le bouton **Synchroniser** permet de déclencher une mise à jour.

Dans **Réglages → Serveur Emby → Dossiers à synchroniser**, décoche **Synchroniser toute la bibliothèque Emby**, puis coche les bibliothèques ou sous-dossiers à importer. Chaque dossier coché inclut ses descendants. **Enregistrer les réglages** relance la synchronisation avec ce choix. La bibliothèque, le MCP et le contenu affiché des playlists suivent le périmètre enregistré pour ce compte.

La barre latérale regroupe les artistes, albums, genres et années dans des listes repliables. Les listes d’artistes et d’albums ont leur propre recherche. Un clic sur un artiste ouvre sa présentation et sa discographie en grille. Chaque bloc affiche la pochette, le titre et l’année de l’album. Les albums d’un artiste sont triés par année par défaut. Le menu **Tri**, à côté de **Albums** et **Titres**, permet de passer au tri par nom. Rumby mémorise ce choix pour toutes les fiches artistes. Un clic sur un album ouvre sa fiche et ses titres. Dans **Bibliothèque**, les vues **Artistes** et **Albums** proposent la même grille que la discographie. **Titres** garde le tableau. Sur une fiche artiste, glisse la séparation sous la description pour partager la hauteur avec les albums ou les titres. Un double-clic sur une pochette ou une photo ouvre une fenêtre indépendante. La pochette **À l’écoute** suit la largeur de la colonne de droite. Glisse le séparateur au-dessus de **Paroles** pour répartir la hauteur entre les deux zones. Rumby mémorise cette proportion.

Le bouton **Karaoké**, à droite de **Paroles**, superpose le texte en grand à la fenêtre. Toutes les lignes défilent et la ligne synchronisée est mise en évidence. Les paroles sans repères défilent selon l’avancement du morceau quand sa durée est connue. Un défilement manuel décale ce suivi pour le morceau en cours. Les lumières et le vumètre s’animent pendant la lecture. **Plein écran** agrandit toute la fenêtre de Rumby. **Échap** ferme la surcouche.

Un clic sélectionne la ligne d’un titre et un double-clic lance la lecture. Au changement de morceau, la liste affichée sélectionne et centre le titre s’il y figure. Le défilement manuel reprend ensuite normalement. Le clic droit permet de mettre un titre, un album ou un artiste en file d’attente. Rumby joue ces ajouts dans leur ordre, puis reprend la liste en cours de lecture. Clique sur un en-tête pour trier le tableau. Le clic droit sur un en-tête permet de choisir les champs visibles. Glisse les séparateurs pour ajuster leurs proportions. Rumby garde ces choix séparément pour la bibliothèque, les fiches artistes, les albums, les playlists et la file d’attente, ainsi que la taille de la fenêtre. Les icônes de la barre de lecture activent la lecture aléatoire ou passent de la répétition de la liste à celle du titre. Le codec, la fréquence, le débit et le BPM disponible s’affichent sous la pochette. Le mode aléatoire et le mode de répétition sont enregistrés à chaque changement. Rumby reprend automatiquement le dernier morceau à la position enregistrée à la fermeture, avec la liste qu’il jouait et les ajouts manuels en attente. Lorsqu’il n’y a pas de session à reprendre, la lecture démarre avec les titres Emby disponibles.

Les filtres actifs s’affichent en haut de la liste. **← Bibliothèque** ou **← Playlist** rétablit la liste complète. Sur la fiche d’un album ouvert depuis un artiste, **← Artiste** ramène à sa discographie. En aléatoire, Rumby tire le prochain titre dans la sélection affichée au moment du changement de morceau. Dans une playlist Emby, le menu **Filtrer** propose les artistes, albums, genres et années présents dans la playlist. La barre de recherche agit sur la playlist ouverte.

Dans **Playlists**, tu peux créer, renommer et supprimer les playlists Emby selon tes droits. Le clic droit sur un titre, un album ou un artiste ouvre **Ajouter à une playlist**, avec une entrée par playlist modifiable. **Ajouter à une nouvelle playlist…** ouvre un champ pour la nommer et y ajoute la sélection. Dans une playlist ouverte, le clic droit sur une piste permet aussi de la déplacer ou de la retirer. Les playlists de type fichier restent disponibles pour la lecture.

Sous KDE, les touches multimédia contrôlent la lecture de Rumby même quand sa fenêtre est en arrière-plan. Elles permettent de passer au morceau suivant ou précédent, de mettre la lecture en pause ou de l’arrêter.

**Ctrl+O** ouvre un fichier audio local. On peut aussi déposer des fichiers sur la fenêtre. La fenêtre **Réglages** permet de choisir la fréquence et le périphérique PipeWire. **Enregistrer les réglages** applique les changements audio au morceau en cours. Rumby garde la sortie active pendant la pause et entre les morceaux compatibles avec la même fréquence. **Arrêter** libère la sortie.

## Connecter un agent à Rumby

Dans **Réglages → Serveur MCP**, coche **Activer le serveur MCP au démarrage**. Rumby démarre aussitôt le serveur `rumby` dans l’application et mémorise ce choix.

- **Enregistrer la configuration MCP…** propose le fichier `rumby.mcp.json`. Importe-le dans **Galaris Desktop → MCP locaux → Importer une configuration**. Le fichier indique le chemin du binaire Rumby et la commande stdio `mcp`.
- **Télécharger le skill…** propose le fichier `rumby.md`. Importe-le dans la bibliothèque des compétences Galaris pour guider les agents sur les outils de recherche, de playlist et de lecture de Rumby.

Les agents lancés sous le même compte que Rumby accèdent à la fenêtre par un socket Unix privé sous Linux ou par un canal nommé privé sous Windows. Garde Rumby ouvert pour utiliser les outils.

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

Le calcul utilise le processeur et nécessite ONNX Runtime 1.22 ou ultérieur, inclus dans les paquets Debian et Windows 0.1.4. Pour une compilation locale, installe la bibliothèque séparément. Si nécessaire, définis `ORT_DYLIB_PATH` avec le chemin absolu de la bibliothèque partagée (`libonnxruntime.so` ou `onnxruntime.dll`) avant de lancer Rumby. Au premier usage, Rumby télécharge [UVR-MDX-NET-Inst_HQ_3](https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_3.onnx) avec curl et vérifie son SHA-256. La séparation reste locale.

Les accompagnements sont réutilisés à la prochaine activation. Ils restent sur disque sans limite automatique. Pour libérer de l’espace, supprime les fichiers FLAC du dossier `$XDG_CACHE_HOME/rumby/instrumental` (par défaut `~/.cache/rumby/instrumental`) ou `%LOCALAPPDATA%\rumby\instrumental` sous Windows. Les originaux restent intacts.
