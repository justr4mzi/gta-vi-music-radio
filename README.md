<p align="center"><img src="docs/media/hero.jpg" alt="Spotify, Apple Music and Deezer on GTA VI's car radio"></p>

<h1 align="center">Music Radio for GTA VI</h1>

<p align="center">
  <img src="https://img.shields.io/badge/Spotify-1DB954?style=for-the-badge&logo=spotify&logoColor=white" alt="Spotify">
  <img src="https://img.shields.io/badge/Apple%20Music-FA243C?style=for-the-badge&logo=applemusic&logoColor=white" alt="Apple Music">
  <img src="https://img.shields.io/badge/Deezer-A238FF?style=for-the-badge&logo=deezer&logoColor=white" alt="Deezer">
</p>
<p align="center">
  <a href="../../releases/latest"><b>Download</b></a> · <a href="#install">Install</a> · <a href="#controls">Controls</a> · <a href="#works-with">Works with</a> · <a href="README.fr.md">Français</a>
</p>

Adds a station to the car radio that plays your own music. Open the radio menu, go to the station and your
playlists show up under it. You can change song, search and queue things without leaving the game.

It uses the Spotify, Apple Music or Deezer app you already have on your PC, so there is no login or key to set up.

## One station, three services

### Spotify
<img src="docs/media/spotify-home.jpg" alt="Spotify home page in the radio panel">

### Apple Music
<img src="docs/media/apple-home.jpg" alt="Apple Music home page in the radio panel">

### Deezer
<img src="docs/media/deezer-home.jpg" alt="Deezer home page in the radio panel">

The station changes name, logo and colour with the service.

## Features

**Albums**

<img src="docs/media/albums.jpg" alt="Albums">

**Playlists.** Play, shuffle, start from any song, or hold a song to queue it.

<img src="docs/media/playlist.jpg" alt="A playlist opened">

**Podcasts**

<img src="docs/media/podcasts.jpg" alt="Podcasts">

**Search**, with the pad or the keyboard

<img src="docs/media/search.jpg" alt="Search">

**Settings in the game**: volume, colour, transparency, how long the panel stays open

<img src="docs/media/settings.jpg" alt="Settings">

**Deezer.** Popular playlists work straight away. Copy your profile link once to get yours.

<img src="docs/media/deezer-playlists.jpg" alt="Deezer playlists">

Also in there:

- the panel can stay open once you let go of the button, and you move in it with the D-pad
- cover, progress bar, shuffle, repeat, previous, next and the queue
- the sound goes through the game's radio, so you hear it from the car, and from other cars around
- song lyrics (lrclib.net) and podcast subtitles (your own `.srt` files) on the game's subtitle line
- English and French

<img src="docs/media/subtitles.jpg" alt="Podcast subtitles in the game">

**On the game's phone.** Still experimental, so it is off by default. Set `phone = yes` to try it.

<img src="docs/media/phone.jpg" alt="The app on the game's phone">

### What works with each service

| | Spotify | Apple Music | Deezer |
|---|:---:|:---:|:---:|
| Play, pause, previous, next | yes | yes | yes |
| Playlists | yes | yes | yes |
| Song list before playing | yes | no, songs show up as they play | yes |
| Albums and podcasts | yes | no | yes |
| Search | yes | yes | yes |
| Login in the mod | none | none | none (profile link for your own playlists) |

## Install

1. Install [VISE](https://github.com/letilav0/VISE/releases/latest) in your launcher's game folder, if it is not there yet.
2. Get the ZIP from [Releases](../../releases/latest) and put `spotify_radio.asi` in the `plugins` folder.
3. Install the app of your service on the PC and sign in: Spotify, Apple Music or Deezer.
4. Start the game once. `plugins/spotify_radio.ini` appears. Pick your service in it, then restart the game:

```ini
service = spotify   ; or apple, or deezer
```

Get in a car, hold the radio button and pick the station. To remove the mod, delete `spotify_radio.asi`.

## Controls

| | Pad, radio button held | Pad, panel kept open | Keyboard |
|---|---|---|---|
| Move | LT / RT | D-pad | `,` / `.` or arrows |
| Choose | X | A | `P` or Enter |
| Back, next page | Y | B | Home, Backspace |
| Previous / next song | hold X + LT / RT | hold A + ← / → | Page Up / Page Down |
| Volume | hold Y + LT / RT | hold B + ↑ / ↓ | `[` / `]` |
| Queue a song | hold X | hold A | |
| Keep the panel open | let go on the station | | Delete |
| Go straight to the station | | | End |

Every key can be changed in the `.ini`.

## Works with

Game version 1.0.2.1 and a launcher that loads [VISE](https://github.com/letilav0/VISE). Take VISE 1.2.2 or newer, older ones
don't know every launcher. Nothing else to change or patch.

If it doesn't work on yours, tell me which launcher in the [issues](../../issues).

## Build it

Rust on Windows (MSVC):

```
cd plugin
cargo build --release --lib
```

Rename `target/release/spotify_radio.dll` to `spotify_radio.asi`.

## Credits

Modified in December 2026 from
**[gta-vi-spotify-radio, now AuxVI](https://github.com/MenfaMAN/auxvi)** by mat.nikola (MenfaMAN), from its commit
`f155b6c`. The radio panel and the Spotify side come from there. Added here: Apple Music, Deezer, use of the
apps with no login, the panel that stays open and French.

- [ViceRadio](https://git.gtahub.st/EmberReD/viceradio) by EmberReD: the game's radio layer (AGPL-3.0-only).
- [VISE](https://github.com/letilav0/VISE) by letilav0: the loader (MIT).
- [apple-music-radio-gta6](https://github.com/Dowflamingow/apple-music-radio-gta6) by Dowflamingow and [VI-Radio-Apple-Music](https://github.com/Emerydomic/VI-Radio-Apple-Music) by Emerydomic and c4k3ss: groundwork on Apple Music (MIT, see [licenses](licenses)).
- [Spotifast](https://github.com/crmne/spotifast) by Carmine Paolino: can be used in place of the Spotify app (MIT).

## Licence and disclaimer

[AGPL-3.0-only](LICENSE). Share it and change it under the same licence. Read the [disclaimer](DISCLAIMER.md):
unofficial, no warranty, single player only, and each music service has its own terms.

Not affiliated with Spotify, Apple, Deezer, Rockstar Games or Take-Two Interactive. Names, logos and covers belong
to their owners. The panel pictures are drawn by the mod's own code over a game screenshot, with a demo library
or Deezer's public charts. No game files and no music are included.
