//! A song picked inside a playlist, album or show: the app is only told to play that one, and is given the
//! next as this one ends, so that the rest of the list follows as it would in the app itself.
//!
//! The Spotify app has a queue of its own: the next song is put there as soon as one begins. Spotifast's
//! commands have none: it is told to play the next one in the last moment of this one.

use std::time::{Duration, Instant};

use crate::soloist::Now;
use crate::webapi::Entry;

/// So much of a song is left when Spotifast is told of the next.
const LAST: f64 = 0.35;
/// Seen this near its end and then gone: it played out between two looks.
const NEAR: f64 = 2.5;
/// A song asked for has begun after this, or it never will.
const BEGINS: Duration = Duration::from_secs(12);
/// The same for the Deezer app, which may have to wake up first and then loads a page.
const WAKES: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Nothing,
    /// Play this one now.
    Play(String),
    /// Put this one into the app's queue.
    Queue(String),
    /// The listener went on to something else: this one is still in the app's queue, if any is.
    Stop(Option<String>),
}

#[derive(Debug)]
pub struct Follow {
    rows: Vec<Entry>,
    at: usize,
    next: Option<usize>,
    /// The app's own queue takes the next song.
    queues: bool,
    queued: Option<String>,
    asked_at: Instant,
    /// The song at `at` was seen playing; and how much of it was left when it last was.
    seen: bool,
    left: f64,
    /// The radio itself does shuffle and repeat, as the app has no way to be told of them; and starts the
    /// list again after its last song.
    pub own: bool,
    pub round: bool,
    /// The app plays the list by itself, in its order: it is only looked at, until shuffle, repeating one
    /// song or a song put in between ask for more.
    pub native: bool,
    shuffled: bool,
    /// For an app that does not say how far a song is: how long it was heard, and when that was counted.
    heard: f64,
    counted: Instant,
}

impl Follow {
    pub fn new(rows: Vec<Entry>, at: usize, queues: bool, now: Instant) -> Follow {
        Follow { rows, at, next: None, queues, queued: None, asked_at: now, seen: false, left: f64::MAX, own: false, round: false, native: false, shuffled: false, heard: 0.0, counted: now }
    }

    pub fn queued(&self) -> Option<String> {
        self.queued.clone()
    }

    fn choose(&mut self, shuffle: bool, chance: u64) {
        let count = self.rows.len();
        self.next = if shuffle && count > 1 { Some((self.at + 1 + (chance % (count as u64 - 1)) as usize) % count) } else { Some(self.at + 1).filter(|next| *next < count).or((self.round && count > 0).then_some(0)) };
    }

    fn go(&mut self, to: usize, now: Instant) -> Do {
        (self.at, self.next, self.queued, self.asked_at, self.seen, self.left) = (to, None, None, now, false, f64::MAX);
        (self.heard, self.counted) = (0.0, now);
        self.native = false;
        Do::Play(self.rows[to].uri.clone())
    }

    /// It was seen to play.
    pub fn began(&self) -> bool {
        self.seen
    }

    /// The app plays `playing`: what is to be done about it. `chance` is any number, for shuffle.
    pub fn look(&mut self, playing: &Now, one: bool, chance: u64, now: Instant) -> Do {
        let is = |row: &Entry| crate::cues::clean(&row.title) == crate::cues::clean(&playing.title);
        if self.native
            && let Some(at) = self.rows.iter().position(is)
            && at != self.at
        {
            (self.at, self.next, self.heard, self.counted) = (at, None, 0.0, now);
        }
        let since = now.duration_since(self.counted).as_secs_f64();
        self.counted = now;
        if self.own && !playing.paused && is(&self.rows[self.at]) {
            self.heard += since;
        }
        let long = self.rows[self.at].seconds;
        let left = if playing.length > 1.0 {
            playing.length - playing.seconds
        } else if self.own && long > 1.0 {
            long - self.heard
        } else {
            f64::MAX
        };
        if self.own && playing.shuffle != self.shuffled {
            (self.shuffled, self.next) = (playing.shuffle, None);
        }
        if is(&self.rows[self.at]) {
            // The same name again after its end is the next row's, when that has the same name: seldom.
            (self.seen, self.left) = (true, left);
            if self.next.is_none() {
                self.choose(playing.shuffle, chance);
            }
            if one && self.own && !playing.paused && left <= LAST {
                return self.go(self.at, now);
            }
            let last = self.at + 1 >= self.rows.len();
            if self.native && !playing.shuffle && !(last && self.round) {
                return Do::Nothing;
            }
            let Some(next) = self.next.filter(|_| !one) else {
                return Do::Nothing;
            };
            if self.queues {
                if self.queued.is_none() {
                    let uri = self.rows[next].uri.clone();
                    self.queued = Some(uri.clone());
                    return Do::Queue(uri);
                }
            } else if !playing.paused && left <= LAST {
                return self.go(next, now);
            }
            return Do::Nothing;
        }
        if let Some(next) = self.next.filter(|next| self.queued.is_some() && is(&self.rows[*next])) {
            (self.at, self.next, self.queued, self.seen, self.left) = (next, None, None, true, left);
            return Do::Nothing;
        }
        if !self.seen {
            // Asked for a moment ago: the app still shows what was before.
            return if now.duration_since(self.asked_at) < if self.own { WAKES } else { BEGINS } { Do::Nothing } else { Do::Stop(self.queued.take()) };
        }
        match self.next {
            Some(next) if !self.queues && !one && self.left <= NEAR => self.go(next, now),
            _ => Do::Stop(self.queued.take()),
        }
    }

    /// The listener wants the next row, or the one before. None at the list's ends.
    pub fn skip(&mut self, forward: bool, shuffle: bool, chance: u64, now: Instant) -> Option<Do> {
        if self.next.is_none() {
            self.choose(shuffle, chance);
        }
        let to = if forward { self.next? } else { self.at.checked_sub(1)? };
        Some(self.go(to, now))
    }

    /// `entry` is to play after what comes next anyway in the app's queue, or next where that has none.
    pub fn add(&mut self, entry: Entry) {
        self.native = false;
        let at = if self.queued.is_some() { self.next.unwrap_or(self.at) + 1 } else { self.at + 1 };
        let at = at.min(self.rows.len());
        if let Some(next) = self.next.filter(|next| *next >= at) {
            self.next = Some(next + 1);
        }
        if self.at >= at {
            self.at += 1;
        }
        self.rows.insert(at, entry);
        if self.queued.is_none() {
            self.next = Some(at);
        }
    }

    pub fn upcoming(&self, most: usize) -> Vec<Entry> {
        let from = self.next.unwrap_or(self.at + 1);
        self.rows.iter().skip(from).take(most).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize) -> Vec<Entry> {
        (0..count).map(|at| Entry { title: format!("song {at}"), uri: format!("u{at}"), ..Entry::default() }).collect()
    }

    fn at(title: &str, seconds: f64) -> Now {
        Now { title: title.into(), seconds, length: 100.0, ..Now::default() }
    }

    #[test]
    fn spotifast_is_told_of_the_next_song_as_this_one_ends_and_the_last_ends_the_list() {
        let now = Instant::now();
        let mut follow = Follow::new(rows(3), 1, false, now);
        assert_eq!(follow.look(&at("before", 5.0), false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("song 1", 50.0), false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&Now { paused: true, ..at("song 1", 99.9) }, false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("song 1", 99.9), true, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("song 1", 99.9), false, 0, now), Do::Play("u2".into()));
        assert_eq!(follow.look(&at("song 2", 99.9), false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("radio", 0.0), false, 0, now), Do::Stop(None));
    }

    #[test]
    fn where_the_app_has_no_modes_the_list_repeats_and_counts_by_itself() {
        let now = Instant::now();
        let mut follow = Follow::new(rows(2), 1, false, now);
        (follow.own, follow.round) = (true, true);
        assert_eq!(follow.look(&at("song 1", 99.9), true, 0, now), Do::Play("u1".into()));
        assert_eq!(follow.look(&at("song 1", 99.9), false, 0, now), Do::Play("u0".into()));
        // A list the app plays itself is only looked at, wherever it is in it, until shuffle is asked for.
        let mut follow = Follow::new(rows(4), 0, false, now);
        (follow.own, follow.native) = (true, true);
        assert_eq!(follow.look(&at("song 2", 99.9), false, 1, now), Do::Nothing);
        assert_eq!(follow.upcoming(8).len(), 1);
        assert_eq!(follow.look(&Now { shuffle: true, ..at("song 2", 99.9) }, false, 1, now), Do::Play("u0".into()));
        assert!(!follow.native);
        // An app that has to wake up first is waited for.
        let mut follow = Follow::new(rows(2), 0, false, now);
        follow.own = true;
        let nothing = Now::default();
        assert_eq!(follow.look(&nothing, false, 0, now + Duration::from_secs(20)), Do::Nothing);
        assert_eq!(follow.look(&nothing, false, 0, now + Duration::from_secs(31)), Do::Stop(None));
        // No length told: the row's own counts.
        let mut list = rows(2);
        list[0].seconds = 60.0;
        let mut follow = Follow::new(list, 0, false, now);
        follow.own = true;
        let silent = Now { title: "song 0".into(), ..Now::default() };
        assert_eq!(follow.look(&silent, false, 0, now + Duration::from_secs(30)), Do::Nothing);
        assert_eq!(follow.look(&silent, false, 0, now + Duration::from_secs(60)), Do::Play("u1".into()));
    }

    #[test]
    fn a_song_that_ended_between_two_looks_is_followed_and_one_left_in_the_middle_is_not() {
        let now = Instant::now();
        let mut follow = Follow::new(rows(3), 0, false, now);
        follow.look(&at("song 0", 98.5), false, 0, now);
        assert_eq!(follow.look(&at("radio", 0.1), false, 0, now), Do::Play("u1".into()));
        follow.look(&at("song 1", 20.0), false, 0, now);
        assert_eq!(follow.look(&at("their own pick", 0.1), false, 0, now), Do::Stop(None));
    }

    #[test]
    fn the_spotify_app_is_given_the_next_song_once_for_its_queue() {
        let now = Instant::now();
        let mut follow = Follow::new(rows(3), 0, true, now);
        assert_eq!(follow.look(&at("song 0", 1.0), false, 0, now), Do::Queue("u1".into()));
        assert_eq!(follow.look(&at("song 0", 2.0), false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("song 1", 0.0), false, 0, now), Do::Nothing);
        assert_eq!(follow.look(&at("song 1", 1.0), false, 0, now), Do::Queue("u2".into()));
        assert_eq!(follow.look(&at("their own pick", 1.0), false, 0, now), Do::Stop(Some("u2".into())));
    }

    #[test]
    fn what_is_added_plays_next_and_the_listener_moves_through_the_list() {
        let now = Instant::now();
        let mut follow = Follow::new(rows(4), 1, false, now);
        follow.look(&at("song 1", 1.0), false, 0, now);
        follow.add(Entry { title: "added".into(), uri: "x".into(), ..Entry::default() });
        assert_eq!(follow.upcoming(2).iter().map(|row| row.uri.as_str()).collect::<Vec<_>>(), ["x", "u2"]);
        assert_eq!(follow.skip(true, false, 0, now), Some(Do::Play("x".into())));
        assert_eq!(follow.skip(false, false, 0, now), Some(Do::Play("u1".into())));
        assert_eq!(follow.skip(false, false, 0, now), Some(Do::Play("u0".into())));
        assert_eq!(follow.skip(false, false, 0, now), None);
        // Shuffled, it never is the same one again.
        for chance in 0..20 {
            assert_ne!(Follow::new(rows(4), 1, false, now).skip(true, true, chance, now), Some(Do::Play("u1".into())));
        }
    }
}
