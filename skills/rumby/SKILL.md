---
name: rumby
description: Utiliser les outils MCP de Rumby pour rechercher de la musique dans Emby, consulter un titre ou une fiche, préparer des playlists et contrôler la lecture.
---

# Rumby

Utilise les outils MCP du serveur `rumby`. Galaris peut afficher leurs noms avec un préfixe. Repère le serveur Rumby dans les outils disponibles et utilise les schémas exposés pour construire les appels. Si les outils sont indisponibles, indique que Rumby doit être ouvert avec son serveur MCP activé et partagé depuis Galaris Desktop.

## Rechercher dans la bibliothèque Emby

- Appelle `library_search` avec `kind` égal à `track`, `album`, `artist` ou `playlist`. Utilise `query` pour le texte, `artist_id` pour un artiste et `album_id` pour un album. Pour les titres, `genre` et `year` peuvent se combiner avec la recherche. `library_facets` fournit les genres et les années du catalogue.
- Réutilise les identifiants `Id` renvoyés par Rumby. Utilise l’album et l’artiste pour départager les homonymes. Appelle `library_item` pour la fiche et `library_cover` pour l’image. Pagine avec `next_offset` si la demande nécessite davantage de résultats.

## Créer ou modifier une playlist

- Constitue la sélection à partir de la bibliothèque. Crée la playlist Emby avec `playlist_edit`, `action: create`, son `name` et les `track_ids` dans l’ordre voulu. Utilise l’identifiant de playlist renvoyé pour les ajouts avec `action: append`. Chaque appel accepte jusqu’à 100 identifiants de titres.
- Lis les entrées avec `library_search` et `playlist_id`. Pour retirer des entrées, transmets leurs `PlaylistItemId` dans `entry_ids` avec `action: remove`. Pour en déplacer une, utilise `action: move`, `entry_id` et le nouvel `index`, à partir de zéro. Relis la playlist après une écriture dont le résultat est incertain, avant de la répéter.

## Voir et piloter le lecteur

- `player_status` indique le morceau, l’état de la lecture, la position en secondes, la vue et les réglages aléatoire et répétition. `player_show` ouvre une vue de Rumby. Appelle `player_play` avec le `kind` et l’`id` de l’élément à lire. Lire un album, un artiste ou une playlist remplace la file d’attente courante. Après une erreur au résultat incertain, vérifie le titre et l’état via `player_status` avant de retenter la lecture.
- `player_queue` lit les titres à venir et `player_enqueue` les ajoute à la fin. Utilise `player_control` pour la pause, la reprise, l’arrêt, le titre suivant ou précédent et le déplacement en secondes. Le mode aléatoire utilise `shuffle` avec `enabled`. La répétition utilise `repeat` avec `mode` égal à `off`, `all` ou `one`.
