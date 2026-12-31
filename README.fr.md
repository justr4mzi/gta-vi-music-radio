<p align="center"><img src="docs/media/hero.jpg" alt="Spotify, Apple Music et Deezer dans l'autoradio de GTA VI"></p>

<h1 align="center">Music Radio pour GTA VI</h1>

<p align="center">
  <img src="https://img.shields.io/badge/Spotify-1DB954?style=for-the-badge&logo=spotify&logoColor=white" alt="Spotify">
  <img src="https://img.shields.io/badge/Apple%20Music-FA243C?style=for-the-badge&logo=applemusic&logoColor=white" alt="Apple Music">
  <img src="https://img.shields.io/badge/Deezer-A238FF?style=for-the-badge&logo=deezer&logoColor=white" alt="Deezer">
</p>
<p align="center"><a href="../../releases/latest"><b>Télécharger</b></a> · <a href="README.md">English</a></p>

Ajoute une station à l'autoradio qui joue ta musique. Tu ouvres le menu radio, tu vas sur la station et tes playlists
s'affichent en dessous. Tu changes de titre, tu cherches et tu ajoutes à la file sans quitter le jeu.

Le mod utilise l'application Spotify, Apple Music ou Deezer que tu as déjà sur ton PC : pas de connexion ni de clé à régler.

| Spotify | Apple Music | Deezer |
|---|---|---|
| <img src="docs/media/spotify-home.jpg" alt="Spotify"> | <img src="docs/media/apple-home.jpg" alt="Apple Music"> | <img src="docs/media/deezer-home.jpg" alt="Deezer"> |

## Fonctionnalités

| Albums | Playlist ouverte |
|---|---|
| <img src="docs/media/albums.jpg" alt="Albums"> | <img src="docs/media/playlist.jpg" alt="Playlist"> |
| **Podcasts** | **Recherche** |
| <img src="docs/media/podcasts.jpg" alt="Podcasts"> | <img src="docs/media/search.jpg" alt="Recherche"> |

- le panneau peut rester ouvert quand tu lâches le bouton, et tu navigues avec la croix
- pochette, avancement, aléatoire, répétition, précédent, suivant et file d'attente
- le son passe par la radio du jeu : il sort de ta voiture, et des autres voitures autour
- paroles (lrclib.net) et sous-titres de podcasts (tes fichiers `.srt`) sur la ligne de sous-titres du jeu
- volume, couleur et transparence réglables en jeu
- français et anglais
- application sur le téléphone du jeu, encore expérimentale : `phone = yes`

<img src="docs/media/phone.jpg" alt="L'application sur le téléphone du jeu">

Avec Apple Music, il n'y a ni albums ni podcasts, et les titres d'une playlist s'affichent au fur et à mesure de la lecture.

## Installation

1. Installe [VISE](https://github.com/letilav0/VISE/releases/latest) dans le dossier du jeu de ton launcher, s'il n'y est pas déjà.
2. Prends le ZIP dans [Releases](../../releases/latest) et mets `spotify_radio.asi` dans le dossier `plugins`.
3. Installe l'application de ton service sur le PC et connecte-toi.
4. Lance le jeu une fois, ouvre `plugins/spotify_radio.ini`, choisis ton service puis relance :

```ini
service = spotify   ; ou apple, ou deezer
```

## Commandes

| | Manette, bouton radio tenu | Manette, panneau resté ouvert | Clavier |
|---|---|---|---|
| Naviguer | LT / RT | Croix | `,` / `.` ou flèches |
| Choisir | X | A | `P` ou Entrée |
| Retour, page suivante | Y | B | Origine, Retour arrière |
| Titre précédent / suivant | tenir X + LT / RT | tenir A + ← / → | Page préc. / Page suiv. |
| Volume | tenir Y + LT / RT | tenir B + ↑ / ↓ | `[` / `]` |
| Ajouter à la file | tenir X | tenir A | |
| Garder le panneau ouvert | lâcher sur la station | | Suppr |
| Aller droit à la station | | | Fin |

Toutes les touches se changent dans le `.ini`.

## Compatible avec

Le jeu en 1.0.2.1 et un launcher qui charge [VISE](https://github.com/letilav0/VISE). Prends VISE 1.2.2 ou plus récent, les anciens ne
connaissent pas tous les launchers. Rien d'autre à modifier.

Si ça ne marche pas chez toi, dis-moi avec quel launcher dans les [issues](../../issues).

## Crédits et licence

Version modifiée de [gta-vi-spotify-radio, devenu AuxVI](https://github.com/MenfaMAN/auxvi) de mat.nikola (MenfaMAN).
Tous les crédits sont dans le [README anglais](README.md#credits). Licence [AGPL-3.0-only](LICENSE), et
[avertissement](DISCLAIMER.md) à lire. Projet non officiel, sans lien avec Spotify, Apple, Deezer, Rockstar Games ou Take-Two.
