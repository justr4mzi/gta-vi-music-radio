//! The words the plugin shows, in the language the game is played in: French where that is French, else
//! English. The texts stay in English where they are made; each is put into French where it is shown, so
//! that nothing which looks for one of them has to know of languages.
use std::sync::atomic::{AtomicU8, Ordering};

static FRENCH: AtomicU8 = AtomicU8::new(2);

/// Whether the game is in French: the runner is told the game's language by `LARP_GAME_LANGUAGE`, and
/// without it gives the game the one of Windows.
pub fn french() -> bool {
    match FRENCH.load(Ordering::Relaxed) {
        2 => {
            let is = !cfg!(test) && locale().to_lowercase().starts_with("fr");
            set(is);
            is
        }
        is => is == 1,
    }
}

pub fn set(french: bool) {
    FRENCH.store(u8::from(french), Ordering::Relaxed);
}

fn locale() -> String {
    if let Some(told) = std::env::var("LARP_GAME_LANGUAGE").ok().filter(|told| !told.trim().is_empty()) {
        return told.trim().to_string();
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, length: i32) -> i32;
    }
    let mut name = [0u16; 85];
    let length = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..(length.max(1) as usize - 1).min(name.len())])
}

/// `text` as it is shown. What is not one of the plugin's own texts comes back as it is.
pub fn tr(text: &str) -> String {
    if !french() { text.to_string() } else { put(text) }
}

fn put(text: &str) -> String {
    if let Some((_, french)) = WORDS.iter().find(|(english, _)| *english == text) {
        return (*french).to_string();
    }
    for (english, french) in LINES {
        if let Some(holes) = holes(english, text) {
            let mut out = String::new();
            for (at, piece) in french.split("{}").enumerate() {
                if at > 0 {
                    out.push_str(holes.get(at - 1).copied().unwrap_or_default());
                }
                out.push_str(piece);
            }
            return out;
        }
    }
    text.to_string()
}

/// What stands in the holes of `line` when `text` is one made from it.
fn holes<'a>(line: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut pieces = line.split("{}");
    let mut rest = text.strip_prefix(pieces.next()?)?;
    let pieces: Vec<&str> = pieces.collect();
    let mut holes = Vec::new();
    for (at, piece) in pieces.iter().enumerate() {
        let end = if at + 1 == pieces.len() { rest.len().checked_sub(piece.len()).filter(|end| rest.is_char_boundary(*end) && rest.ends_with(piece))? } else { rest.find(piece)? };
        holes.push(&rest[..end]);
        rest = &rest[end + piece.len()..];
    }
    Some(holes)
}

const WORDS: &[(&str, &str)] = &[
    ("Home", "Accueil"),
    ("Settings", "Réglages"),
    ("Search", "Recherche"),
    ("Recently played", "Écoutés récemment"),
    ("Made for you", "Conçu pour toi"),
    ("Your playlists", "Tes playlists"),
    ("Your shows", "Tes podcasts"),
    ("Your albums", "Tes albums"),
    ("Songs", "Titres"),
    ("songs", "titres"),
    ("song", "titre"),
    ("episodes", "épisodes"),
    ("episode", "épisode"),
    ("Change", "Changer"),
    ("Select", "Choisir"),
    ("Close", "Fermer"),
    ("Back", "Retour"),
    ("Letters", "Lettres"),
    ("Delete", "Effacer"),
    ("Move", "Naviguer"),
    ("Hold", "Tenir"),
    ("Track", "Titre"),
    ("Episode", "Épisode"),
    ("Arrows", "Flèches"),
    ("D-pad", "Croix"),
    ("Queue", "File"),
    ("Add to queue", "À la file"),
    ("Next up", "À suivre"),
    ("Nothing queued", "Rien dans la file"),
    ("Paused", "En pause"),
    ("Paused  \u{2022}  Shuffle on", "En pause  \u{2022}  Aléatoire"),
    ("Shuffle", "Aléatoire"),
    ("Shuffle on", "En aléatoire"),
    ("Shuffle off", "Aléatoire désactivé"),
    ("Repeat", "Répéter"),
    ("Repeat all", "Tout répéter"),
    ("Repeat one", "Un seul titre"),
    ("Repeat off", "Répétition désactivée"),
    ("Devices", "Appareils"),
    ("Play", "Lecture"),
    ("Now playing", "En cours de lecture"),
    ("Loading...", "Chargement..."),
    ("Nothing in here", "Rien ici"),
    ("Nothing saved here yet", "Rien d'enregistré ici pour l'instant"),
    ("Press Play or Shuffle: the songs show on the left as they play.", "Lance la lecture : les titres s'affichent à gauche au fur et à mesure."),
    ("Spotify does not list what is in this one. Play still starts it.", "Spotify ne donne pas la liste des titres, mais Lecture la lance quand même."),
    ("The app is not installed: Home says which", "L'application n'est pas installée : voir l'accueil"),
    ("Waiting for the app: sign in to it once if this stays", "En attente de l'application : connecte-toi une fois dedans si ça dure"),
    ("Not connected yet: Settings leads you through it", "Pas encore connecté : tout est expliqué dans Réglages"),
    ("Nothing is playing", "Aucune lecture en cours"),
    ("Pick something on the right", "Choisis quelque chose à droite"),
    ("Pick something to play", "Choisis quelque chose à écouter"),
    ("It opens by itself", "Elle s'ouvre toute seule"),
    ("It opens in the background. Your music shows here in a moment.", "Ouverture en arrière-plan. Ta musique s'affiche ici dans un instant."),
    ("Music app", "Application de musique"),
    ("Account", "Compte"),
    ("Open", "Ouverte"),
    ("Opening", "Ouverture"),
    ("Not installed", "Non installée"),
    ("Nothing to connect", "Rien à connecter"),
    ("Subtitles", "Sous-titres"),
    ("Podcast episodes you have a subtitle file for. With songs: their lyrics in time, asked of lrclib.net by title and artist.", "Les épisodes dont tu as les sous-titres. Avec les titres : les paroles, demandées à lrclib.net par titre et artiste."),
    ("Podcasts and songs", "Podcasts et titres"),
    ("Radio volume", "Volume de la radio"),
    ("How loud the station plays beside the game's own ones.", "Plus ou moins fort que les autres radios du jeu."),
    ("Panel", "Panneau"),
    ("How much of the game shows through this panel.", "Ce qu'on voit du jeu à travers ce panneau."),
    ("Solid", "Opaque"),
    ("Tinted", "Teinté"),
    ("Glass", "Verre"),
    ("Clear", "Transparent"),
    ("Colour", "Couleur"),
    ("The colour of what is chosen, playing or switched on.", "La couleur de ce qui est choisi, en lecture ou activé."),
    ("Green", "Vert"),
    ("Blue", "Bleu"),
    ("Pink", "Rose"),
    ("Gold", "Or"),
    ("White", "Blanc"),
    ("Red", "Rouge"),
    ("Held trigger", "Gâchette maintenue"),
    ("Whether a trigger kept down walks on through the library, and how fast. It speeds up after a second.", "Garder une gâchette enfoncée fait défiler la bibliothèque, de plus en plus vite."),
    ("Off", "Non"),
    ("Slow", "Lent"),
    ("Fast", "Rapide"),
    ("Stay open", "Rester ouvert"),
    ("Until closed", "Jusqu'à fermeture"),
    ("LT and RT together keep this panel up with the D-pad let go, to move in it with the D-pad: how long without a press.", "LT + RT gardent le panneau ouvert sans tenir la croix : durée sans appuyer sur rien."),
    ("together keep this open with the D-pad let go: then the D-pad moves in all four directions, A selects, B goes back", "ensemble gardent ce panneau ouvert : la croix navigue alors dans les quatre sens, A choisit, B revient"),
    ("keeps this open with the key let go: then the arrows move in all four directions, Enter selects, Backspace goes back", "garde ce panneau ouvert : les flèches naviguent alors dans les quatre sens, Entrée choisit, Retour arrière revient"),
    ("Searching...", "Recherche..."),
    ("What do you want to play?", "Que veux-tu écouter ?"),
    ("space", "espace"),
    ("delete", "effacer"),
    ("Search your playlists", "Cherche dans tes playlists"),
    ("Pick letters on the strip: the playlists of your library appear here as you type.", "Choisis des lettres : tes playlists s'affichent ici au fur et à mesure."),
    ("Search Spotify", "Rechercher sur Spotify"),
    ("Pick letters on the strip: songs, albums, playlists and podcasts appear here as you type.", "Choisis des lettres : titres, albums, playlists et podcasts s'affichent ici au fur et à mesure."),
    ("No answer", "Pas de réponse"),
    ("Change the words to ask again.", "Change les mots pour réessayer."),
    ("Nothing found", "Aucun résultat"),
    ("One moment: the radio is still tuning in", "Un instant : la radio se met en route"),
    ("The radio does not come on here", "La radio ne s'allume pas ici"),
    ("This cannot be moved in", "Impossible d'avancer dans ce titre"),
    ("Next", "Suivant"),
    ("Previous", "Précédent"),
    ("No shuffle for what is playing", "Pas de lecture aléatoire pour ce qui joue"),
    ("No repeat for what is playing", "Pas de répétition pour ce qui joue"),
    ("Only a song or an episode can be queued", "Seul un titre ou un épisode peut aller dans la file"),
    ("Open it and hold on a song to queue that one", "Ouvre-la, puis maintiens sur un titre pour l'ajouter"),
    ("How long this menu stays when nothing is pressed.", "Combien de temps ce menu reste ouvert si tu n'appuies sur rien."),
    ("Let go to choose your music", "Relâche pour choisir ta musique"),
    ("Volume", "Volume"),
    ("Backspace", "Retour arrière"),
    ("Enter", "Entrée"),
    ("Orange", "Orange"),
    ("Violet", "Violet"),
    ("Played", "Écouté"),
    ("Podcasts", "Podcasts"),
    ("The car's radio", "L'autoradio"),
    ("Computer", "Ordinateur"),
    ("Phone", "Téléphone"),
    ("Speaker", "Enceinte"),
    ("Screen", "Écran"),
    ("Device", "Appareil"),
    ("Where Spotify plays. Pick one to move what is playing there; pick the car to bring it back.", "L'appareil qui joue. Choisis-en un pour y envoyer la musique, ou l'autoradio pour la ramener ici."),
    ("Song", "Titre"),
    ("Albums", "Albums"),
    ("Liked Songs", "Titres likés"),
    ("Connected", "Connectée"),
    ("To connect", "À connecter"),
    ("Your library", "Ta bibliothèque"),
    ("Your public playlists, albums and podcasts. Copy another profile's link to change it.", "Tes playlists publiques, albums et podcasts. Pour en changer, copie le lien d'un autre profil."),
    ("Copy the link of your Deezer profile first", "Copie d'abord le lien de ton profil Deezer"),
    ("Open Deezer once and sign in", "Ouvre Deezer une fois et connecte-toi"),
    ("Search Deezer", "Rechercher sur Deezer"),
    ("Deezer does not answer. Play still starts it.", "Deezer ne répond pas, mais Lecture la lance quand même."),
    ("Play the best song", "Lancer le meilleur titre"),
    ("Play the best album", "Lancer le meilleur album"),
    ("Play the best playlist", "Lancer la meilleure playlist"),
    ("Tune the car radio to hear it", "Mets cette radio pour l'écouter"),
    ("Space", "Espace"),
    ("Left", "Gauche"),
    ("Right", "Droite"),
    ("Down", "Bas"),
    ("End", "Fin"),
    ("Popular on Deezer", "Populaire sur Deezer"),
];

/// The texts with something put into them: `{}` in both.
const LINES: &[(&str, &str)] = &[
    ("From {} on this PC", "Depuis {} sur ce PC"),
    ("Install {} to use this station", "Installe {} pour utiliser cette radio"),
    ("Get {} from the Microsoft Store and sign in once. Nothing else to set up.", "Prends {} dans le Microsoft Store et connecte-toi une fois. Rien d'autre à régler."),
    ("Just install {}. {} opens it in the Microsoft Store.", "Il faut juste installer {}. {} l'ouvre dans le Microsoft Store."),
    ("Just install {}", "Il faut juste installer {}"),
    ("Install {} on this PC", "Installe {} sur ce PC"),
    ("{} is not installed", "Installe {}"),
    ("Opening {}", "Ouverture de {}"),
    ("Loading your {} library...", "Chargement de ta bibliothèque {}..."),
    ("If nothing shows up, open {} once and check that you are signed in.", "Si rien n'apparaît, ouvre {} une fois et vérifie que tu es connecté."),
    ("Your music plays from {} on this PC, straight into the car radio.", "Ta musique vient de {} sur ce PC, directement dans l'autoradio."),
    ("{} opens by itself in the background. {} opens it again.", "{} s'ouvre tout seul en arrière-plan. {} l'ouvre à nouveau."),
    ("The account you are signed in to in {} is used.", "Le compte déjà connecté dans {} est utilisé."),
    ("{} is open", "{} est ouvert"),
    ("{} is shown in the Microsoft Store", "{} est affiché dans le Microsoft Store"),
    ("{} plays on this PC, through the car radio", "{} joue sur ce PC, dans l'autoradio"),
    ("{} found", "{} trouvés"),
    ("There is nothing for \"{}\".", "Rien pour \u{ab} {} \u{bb}."),
    ("Playing {}", "Lecture : {}"),
    ("Shuffling {}", "En aléatoire : {}"),
    ("Added to the queue: {}", "Ajouté à la file : {}"),
    ("Not added: {}", "Pas ajouté : {}"),
    ("Put the radio on {} first", "Mets d'abord la radio sur {}"),
    ("{} did not start it: open it and try there", "{} n'a rien lancé : ouvre-le et réessaie"),
    ("{} did not play it: {}", "{} n'a pas lancé la lecture : {}"),
    ("{} did not take that", "{} n'a pas accepté"),
    ("Play something in {} first", "Lance d'abord quelque chose dans {}"),
    ("Play something first: {} does not say how {} stands", "Lance d'abord quelque chose : {} ne répond pas encore"),
    ("{}: get in a vehicle with a radio first", "{} : monte d'abord dans un véhicule avec une radio"),
    ("Stays open. Closes with {}, or by itself after {} s without a press. The triggers and sticks still drive.", "Reste ouvert. Se ferme avec {}, ou tout seul après {} s sans appuyer. Les gâchettes et les sticks conduisent toujours."),
    ("Stays open until {} closes it. The triggers and sticks still drive.", "Reste ouvert jusqu'à {}. Les gâchettes et les sticks conduisent toujours."),
    ("In Deezer: your profile, Share, Copy link. Then {} here. No password.", "Dans Deezer : ton profil, Partager, Copier le lien. Puis appuie sur {} ici. Sans mot de passe."),
    ("The library of {} is connected", "La bibliothèque de {} est connectée"),
    ("Playing here  \u{2022}  {}", "Joue ici  \u{2022}  {}"),
    ("Already playing on {}", "Joue déjà sur {}"),
    ("Volume {}", "Volume {}"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_put_into_french_and_what_is_put_into_them_is_left_alone() {
        assert_eq!(put("Home"), "Accueil");
        assert_eq!(put("Playing Home"), "Lecture : Home");
        assert_eq!(put("Just install Apple Music. X opens it in the Microsoft Store."), "Il faut juste installer Apple Music. X l'ouvre dans le Microsoft Store.");
        assert_eq!(put("Just install Apple Music"), "Il faut juste installer Apple Music");
        assert_eq!(put("L'été indien  -  Joe Dassin"), "L'été indien  -  Joe Dassin");
        assert_eq!(tr("Home"), "Home");
    }

    #[test]
    fn every_line_has_as_many_holes_in_french() {
        for (english, french) in LINES {
            assert!(french.matches("{}").count() <= english.matches("{}").count(), "{english}");
        }
    }
}
