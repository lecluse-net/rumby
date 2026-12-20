# Construire les paquets Rumby

## macOS

[Créer et tester le DMG sur Mac Intel ou Apple Silicon](macos/README.md).

## Debian

Compiler en release avec Rust 1.97.1 ou plus récent, dans Debian 13 pour obtenir un binaire compatible avec sa glibc. Puis générer le paquet depuis la racine du projet.

```sh
export ORT_DIR=/chemin/vers/onnxruntime-linux-x64-1.22.0
cargo build --release --locked --features desktop
packaging/debian/build.sh target/release/rumby
```

Le script utilise `dpkg-deb`, `strip`, `objdump` et `readelf`. Il écrit le paquet sous `dist/`. Pour une construction en conteneur, monter un dossier de travail et passer son chemin dans `TMPDIR` et `CARGO_TARGET_DIR`.

## Windows x64

Depuis Linux, préparer MinGW-w64, NSIS, `strings` (GNU Binutils) et la cible Rust `x86_64-pc-windows-gnu`. Télécharger, vérifier et extraire l’archive Windows x64 « release full » pour inclure `libsoxr`. Transmettre au script le dossier qui contient `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `LICENSE` et `README.txt`. Le script vérifie que `ffmpeg.exe` a été compilé avec `libsoxr`. [Archives FFmpeg de Gyan.dev](https://www.gyan.dev/ffmpeg/builds/)

Le premier paquet Rumby 0.1.0 utilisait `ffmpeg-9.1-essentials_build` avec le SHA-256 `b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`.

```sh
export ORT_DIR=/chemin/vers/onnxruntime-win-x64-1.22.0
rustup target add x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CARGO_PROFILE_RELEASE_STRIP=symbols
packaging/windows/build.sh /chemin/vers/ffmpeg-full_build
```

L’installateur est écrit sous `dist/`. FFmpeg et FFprobe sont des exécutables distincts, livrés avec les mentions de leur distribution. Le pilote ASIO x64 vient du fabricant du périphérique et s’installe indépendamment.

## ONNX Runtime

Extraire l’archive CPU de [Microsoft ONNX Runtime 1.22.0](https://github.com/microsoft/onnxruntime/releases/tag/v1.22.0) pour chaque cible. Les scripts lisent dans `ORT_DIR` la bibliothèque, sa licence et les mentions tierces. Empreintes SHA-256 des archives utilisées pour Rumby 0.1.4 :

```text
8344d55f93d5bc5021ce342db50f62079daf39aaafb5d311a451846228be49b3  onnxruntime-linux-x64-1.22.0.tgz
174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da  onnxruntime-win-x64-1.22.0.zip
```
