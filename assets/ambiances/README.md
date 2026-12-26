# Karaoke backgrounds

[Using karaoke](../../docs/karaoke.md)

The cathedral uses the original artwork in `assets/cathedral.png`. The other 14 illustrations were generated with the built-in imagegen tool. The standard JPEGs retain the original 1,672 × 941 dimensions. For the `-4k.jpg` versions, the original PNGs were upscaled to 3,344 × 1,882 with Real-ESRGAN x2plus and resized to 3,840 × 2,160 with Lanczos. Direct generation trials with `image_generate` produced smaller images and are excluded.

## Offline catalogs

The genre catalog, `genres.txt`, covers the 2,232 genres in the MusicBrainz public export dated December 16, 2026 (`20261216-002810`, CC0 core data), supplemented with synonyms, translations, and keywords. Rumby assigns the themes. Related genres such as makina and techno can share a scene. Generic labels also have defaults, including Ambient for instrumental and Soul for vocal.

The artist catalog, `artists.txt`, is a curated set of artist names and aliases. Each name points to one suggested theme. Rumby tries the full artist credit before matching the first artist in a collaboration. A recognized track genre takes precedence. Artists sharing a name can therefore receive the same theme when no genre is available.

Each line has the form `ThemeId:name|alternate name`. A theme may span several lines. Matching ignores case, spaces, hyphens, and common Latin accents. Normalized keys must be unique within each file. Both catalogs are compiled into the application. The test `every_catalog_entry_resolves_to_its_declared_theme` checks the mappings and entry counts.

## Generation prompts

Each of the 14 new illustrations uses the following shared prompt with the corresponding description in place of `{scene}`.

> Create one ultra-wide cinematic 16:9 full bleed digital matte painting, detailed realistic yet stylized concert backdrop, lush atmospheric deep shadows with rich luminous edges and dramatic depth. Symmetric wide establishing shot at audience eye height. {scene}. Keep middle third dark, spacious, quieter for overlaid song lyrics, concentrate details on both sides, floor or foreground starts two thirds down. No text or lettering, no logos, no humans, no typography or borders. High definition, 4K detail.

| File | Scene |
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
