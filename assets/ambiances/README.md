# Décors du karaoké

La cathédrale est issue de l’image originale `assets/cathedral.png`. Les 14 autres images ont été générées avec l’outil intégré imagegen. Les JPEG sans suffixe conservent les dimensions de génération de 1 672 × 941 pixels. Les versions `-4k.jpg` ont été reconstruites avec Real-ESRGAN x2plus à partir des PNG originaux, puis ajustées de 3 344 × 1 882 à 3 840 × 2 160 avec Lanczos. Les essais de génération directe avec `image_generate` ont produit des images plus petites et ne sont pas inclus.

## Catalogues hors ligne

Le fichier `genres.txt` couvre les 2 232 genres de la table `genre` de l’export public MusicBrainz du 16 décembre 2026 (`20261216-002810`, données principales sous CC0), complétés par des synonymes, traductions et mots-clés. Les associations aux ambiances sont des choix de Rumby. Les genres proches peuvent partager une scène, par exemple la makina et la techno. Les libellés génériques comme « Instrumental » et « Vocal » ont aussi une ambiance par défaut, respectivement Ambient et Soul.

Le fichier `artists.txt` regroupe une sélection éditoriale de noms d’artistes et de variantes. Chaque nom a une seule ambiance indicative. L’identification utilise le crédit complet avant de chercher le premier artiste d’une collaboration. Le genre reconnu du morceau reste prioritaire. Les homonymes peuvent donc partager une ambiance lorsque le fichier ne précise aucun genre.

Chaque ligne suit le format `Identifiant:nom|autre nom`. Un identifiant de thème peut occuper plusieurs lignes. Les espaces, tirets, accents latins courants et différences de casse sont neutralisés pour la recherche. Les clés doivent être uniques dans chaque fichier après normalisation. Les deux fichiers sont intégrés à la compilation, sans dépendance au répertoire d’export. Le test `every_catalog_entry_resolves_to_its_declared_theme` vérifie le classement et les effectifs des deux listes.

## Prompts de génération

Chacune des 14 nouvelles illustrations utilise le texte commun suivant avec le sujet correspondant à la place de `{scene}`.

> Create one ultra-wide cinematic 16:9 full bleed digital matte painting, detailed realistic yet stylized concert backdrop, lush atmospheric deep shadows with rich luminous edges and dramatic depth. Symmetric wide establishing shot at audience eye height. {scene}. Keep middle third dark, spacious, quieter for overlaid song lyrics, concentrate details on both sides, floor or foreground starts two thirds down. No text or lettering, no logos, no humans, no typography or borders. High definition, 4K detail.

| Fichier | Sujet |
| --- | --- |
| rock.jpg | Outdoor rock festival stage at dusk nestled in a rugged mountain valley with banks of orange stadium lights, towering steel scaffolds at extreme sides, blue smoke against distant silhouette of peaks beyond an empty dark deck, open center |
| metal.jpg | Epic heavy metal stage inside a vast black steel foundry, massive gothic ironwork, molten lava pouring down blast furnaces on both edges, red sparks and black volcanic smoky space, dramatic dark metallic floor |
| blues.jpg | Blues roadhouse wooden bar by the Mississippi, battered hollowbody electric guitar on left, harmonica and amp, vintage blue neon trim, pool of amber light, rainy windows and jukebox at right |
| soul.jpg | Lush elegant art deco soul theater with curving golden illuminated bands against purple velvet, orchestral balconies, vintage silver microphone far left, polished dark stage |
| rap.jpg | New York hip hop rooftop at night, gigantic skyline in distant blue haze, brick parapets with abstract paint splashes, violet fluorescent strips on edges, wet pavement, water tower on right |
| reggae.jpg | Tropical Jamaican beach sunset under palm trees framing both sides, turquoise ocean, glowing lanterns on wooden decking and golden clouds, tranquil island silhouette |
| latin.jpg | Cuban salsa courtyard at blue hour in old Havana with colorful colonial balconies, glowing festoon lights above, congas on the left, flowers and arches, reflective cobbles |
| country.jpg | Country western timber barn with huge open doors onto a dusty Monument Valley sunset, ropes and warm light bulbs, acoustic guitar leaning on hay bales, rustic wood floor |
| folk.jpg | Enchanted woodland clearing in twilight, old mossy trees framing deep blue misty pine forest, acoustic folk guitar and tiny campfire on left, many golden fireflies |
| chanson.jpg | Romantic Paris at night seen from a Montmartre cabaret terrace, Eiffel tower at far right, amber gas street lamps, red awning, wrought iron railings, accordion on cafe chair at left, dreamy blue city lights |
| cinema.jpg | Epic cinematic fantasy landscape at twilight, waterfalls tumbling down colossal cliffs on both sides, castle on a high rock spur at right, golden clouds and deep atmospheric perspective, still lake reflections |
| world.jpg | Desert open air music festival at night, golden dunes under stars, geometric patterned fabric canopy and hanging pierced brass lanterns on sides, distant dark cobalt mountains, hand drums on the right, richly woven rugs |
| darkwave.jpg | Dark gothic castle on the high right cliff, silver full moon upper left above bare twisted trees, black ravens, violet foggy lake, gothic stone arches on edges, flickering candles |
| jazz.jpg | Intimate 1950s jazz club, warm amber sconces, brick walls, deep burgundy velvet drapes and tiny candlelit tables framing an empty stage, gleaming brass saxophone on stand at far left, grand piano at right, hazy indigo velvet rear curtain |
