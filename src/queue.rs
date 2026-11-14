//! The play queue: what is playing, what comes next, shuffle and repeat.

use crate::model::Track;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Default)]
pub struct Queue {
    pub tracks: Vec<Track>,
    pub current: Option<usize>,
    pub repeat: Repeat,
    /// Counts every change to `tracks`, so lists keyed on it rebuild.
    pub version: u64,
    seed: u64,
}

impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.tracks.get(self.current?)
    }

    /// Replaces the queue and makes `start` the current track.
    pub fn set(&mut self, tracks: Vec<Track>, start: usize) {
        self.current = (start < tracks.len()).then_some(start);
        self.tracks = tracks;
        self.version += 1;
    }

    /// Adds tracks to the end, skipping any already queued.
    pub fn append(&mut self, tracks: impl IntoIterator<Item = Track>) {
        for track in tracks {
            if !self.tracks.iter().any(|t| t.id == track.id) {
                self.tracks.push(track);
            }
        }
        self.version += 1;
    }

    /// Replaces everything after the current track.
    pub fn replace_upcoming(&mut self, tracks: impl IntoIterator<Item = Track>) {
        self.tracks.truncate(self.current.map_or(0, |i| i + 1));
        self.append(tracks);
    }

    pub fn jump(&mut self, index: usize) -> Option<&Track> {
        if index < self.tracks.len() {
            self.current = Some(index);
        }
        self.current()
    }

    /// Moves on. `ended` says the track finished by itself, which is when repeat-one repeats;
    /// pressing Next always moves. None means the queue is over.
    pub fn next(&mut self, ended: bool) -> Option<&Track> {
        let i = self.current?;
        let next = match self.repeat {
            Repeat::One if ended => i,
            Repeat::All if i + 1 >= self.tracks.len() => 0,
            _ => i + 1,
        };
        if next >= self.tracks.len() {
            return None;
        }
        self.current = Some(next);
        self.current()
    }

    pub fn previous(&mut self) -> Option<&Track> {
        let i = self.current?;
        self.current = Some(i.saturating_sub(1));
        self.current()
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    /// Shuffles what hasn't played yet, as YouTube Music's shuffle button does; the current
    /// track and the ones before it stay where they are.
    pub fn shuffle_upcoming(&mut self) {
        let from = self.current.map_or(0, |i| i + 1);
        if self.seed == 0 {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            self.seed = now.map_or(0x9e37_79b9, |d| d.as_nanos() as u64) | 1;
        }
        let upcoming = &mut self.tracks[from..];
        for i in (1..upcoming.len()).rev() {
            // xorshift64: plenty for shuffling a playlist, and no dependency.
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            upcoming.swap(i, (self.seed % (i as u64 + 1)) as usize);
        }
        self.version += 1;
    }

    pub fn set_liked(&mut self, id: &str, liked: bool) {
        for track in self.tracks.iter_mut().filter(|t| t.id == id) {
            track.liked = liked;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(n: usize) -> Vec<Track> {
        (0..n).map(|i| Track { id: format!("t{i}"), title: format!("Track {i}"), ..Track::default() }).collect()
    }

    fn ids(q: &Queue) -> Vec<&str> {
        q.tracks.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn plays_through_and_stops_at_the_end() {
        let mut q = Queue::default();
        q.set(tracks(3), 1);
        assert_eq!(q.current().unwrap().id, "t1");
        assert_eq!(q.next(true).unwrap().id, "t2");
        assert!(q.next(true).is_none());
        assert_eq!(q.current().unwrap().id, "t2", "the last track stays current");
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_only_repeats_a_finished_track() {
        let mut q = Queue::default();
        q.set(tracks(2), 1);
        q.repeat = Repeat::All;
        assert_eq!(q.next(true).unwrap().id, "t0");
        q.repeat = Repeat::One;
        assert_eq!(q.next(true).unwrap().id, "t0");
        assert_eq!(q.next(false).unwrap().id, "t1", "pressing Next still moves on");
    }

    #[test]
    fn previous_stops_at_the_first_track() {
        let mut q = Queue::default();
        q.set(tracks(2), 1);
        assert_eq!(q.previous().unwrap().id, "t0");
        assert_eq!(q.previous().unwrap().id, "t0");
    }

    #[test]
    fn shuffle_keeps_the_current_track_and_every_track() {
        let mut q = Queue::default();
        q.set(tracks(30), 2);
        q.shuffle_upcoming();
        assert_eq!(&ids(&q)[..3], ["t0", "t1", "t2"]);
        let mut after = ids(&q);
        assert_ne!(after, tracks(30).iter().map(|t| t.id.as_str()).collect::<Vec<_>>());
        after.sort();
        let mut all: Vec<String> = tracks(30).into_iter().map(|t| t.id).collect();
        all.sort();
        assert_eq!(after, all);
    }

    #[test]
    fn radio_replaces_what_is_upcoming_without_repeating_the_seed() {
        let mut q = Queue::default();
        q.set(tracks(3), 0);
        q.replace_upcoming(vec![tracks(1).remove(0), Track { id: "r1".into(), ..Track::default() }]);
        assert_eq!(ids(&q), ["t0", "r1"]);
    }
}
