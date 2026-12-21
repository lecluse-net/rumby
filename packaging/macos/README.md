# Rumby pour Mac

Le DMG universel de Rumby 1.0.1 contient une application pour Intel et Apple Silicon à partir de macOS 12. Ouvre le DMG, glisse Rumby dans Applications et installe FFmpeg et FFprobe avec `brew install ffmpeg`. La séparation vocale nécessite également ONNX Runtime. L’application est signée localement et sans notarisation Apple. La lecture audio et l’ouverture de la fenêtre restent à valider sur un Mac.

## Créer le DMG

1. Sur le Mac, installer les [outils de développement Apple](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) avec `xcode-select --install`, puis [Rust stable](https://rustup.rs/).
2. Installer FFmpeg et FFprobe, par exemple avec `brew install ffmpeg`. Prévoir une sortie audio connectée pour le test de lecture.
3. Ouvrir le dossier du dépôt Rumby dans Terminal et lancer la commande suivante.

```bash
bash packaging/macos/build.command
```

Le script compile pour l’architecture du Mac, crée l’icône, signe localement Rumby.app et vérifie la signature. Il fait analyser puis lire une piste silencieuse au lecteur. Il place ensuite le DMG dans `dist` avec une empreinte SHA-256. Ouvrir le DMG et glisser Rumby vers Applications. La cible minimale de compilation choisie est macOS 12.

Par défaut, le Mac de destination doit lui aussi avoir FFmpeg et FFprobe. Rumby recherche les outils dans l’application puis dans les emplacements Homebrew habituels. Pour les intégrer, définir `FFMPEG_DIR` sur un répertoire contenant les deux exécutables autonomes compatibles avec le Mac cible et leur fichier `LICENSE`. Vérifier les conditions de redistribution de la distribution choisie.

La séparation instrumentale utilise ONNX Runtime 1.22 ou ultérieur. Pour l’intégrer, définir `ORT_DIR` sur le dossier extrait de la distribution pour Mac, contenant `lib/libonnxruntime.dylib`, `LICENSE` et `ThirdPartyNotices.txt`. Rumby recherche également la bibliothèque dans les dossiers Homebrew.

La signature par défaut est ad hoc pour les essais locaux. Le script accepte une identité de signature via `CODESIGN_IDENTITY`. La notarisation pour distribution publique reste à effectuer séparément.

## Contrôles sur Mac

- Ouvrir un dossier depuis Réglages, scanner deux morceaux et lancer la lecture. Vérifier la pause, la reprise, la recherche temporelle et le passage au titre suivant.
- Dans les réglages audio, sélectionner une sortie Core Audio puis revenir à la sortie par défaut. Tester avec une piste en 44,1 kHz et une en 48 kHz. Le mixeur de macOS peut convertir la fréquence.
- Passer au mini-lecteur, en modifier la largeur et utiliser F deux fois. Vérifier le retour au lecteur standard et la largeur du mini-lecteur au prochain lancement.
- Ouvrir le karaoké et vérifier la fermeture de la fenêtre détachée.

Le portage conserve les raccourcis dans l’application. Les touches multimédias globales de macOS ne sont pas encore intégrées. Les réglages sont dans `~/Library/Application Support/rumby` et les caches dans `~/Library/Caches/rumby`.
