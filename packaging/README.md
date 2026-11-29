# Construire les paquets Rumby

## Debian

Compiler en release avec Rust 1.97.1 ou plus récent, dans Debian 13 pour obtenir un binaire compatible avec sa glibc. Puis générer le paquet depuis la racine du projet.

```sh
cargo build --release --locked --features desktop
packaging/debian/build.sh target/release/rumby
```

Le script utilise `dpkg-deb`, `strip`, `objdump` et `readelf`. Il écrit le paquet sous `dist/`. Pour une construction en conteneur, monter un dossier de travail et passer son chemin dans `TMPDIR` et `CARGO_TARGET_DIR`.

## Windows x64

Depuis Linux, préparer MinGW-w64, NSIS, `strings` (GNU Binutils) et la cible Rust `x86_64-pc-windows-gnu`. Télécharger, vérifier et extraire l’archive Windows x64 « release full » pour inclure `libsoxr`. Transmettre au script le dossier qui contient `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `LICENSE` et `README.txt`. Le script vérifie que `ffmpeg.exe` a été compilé avec `libsoxr`. [Archives FFmpeg de Gyan.dev](https://www.gyan.dev/ffmpeg/builds/)

Le premier paquet Rumby 0.1.0 utilisait `ffmpeg-9.1-essentials_build` avec le SHA-256 `b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`.

```sh
rustup target add x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CARGO_PROFILE_RELEASE_STRIP=symbols
packaging/windows/build.sh /chemin/vers/ffmpeg-full_build
```

L’installateur est écrit sous `dist/`. FFmpeg et FFprobe sont des exécutables distincts, livrés avec les mentions de leur distribution. Le pilote ASIO x64 vient du fabricant du périphérique et s’installe indépendamment.
