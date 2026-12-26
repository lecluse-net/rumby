//! People keep their appearance, timing and gesture history as they move.
//! Only the start of a new track changes the cast.
use super::super::random_index;
use super::roster::{Person, ROSTER};
use super::{COUNT, ROWS, ease};

const ALL: u64 = (1 << ROSTER.len()) - 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Cast {
    members: [u8; COUNT],
    waiting: u64,
    last_place: [u8; ROSTER.len()],
}

impl Default for Cast {
    fn default() -> Self {
        Self {
            members: std::array::from_fn(|i| i as u8),
            waiting: ALL,
            last_place: [u8::MAX; ROSTER.len()],
        }
    }
}

impl Cast {
    pub(in super::super) fn change(&mut self) {
        // Give the last cast a full track off, including at the boundary
        // between two draws through the roster.
        let mut available = ALL;
        if self.waiting != ALL {
            for id in self.members {
                available &= !(1 << id);
            }
        }
        if self.waiting == 0 {
            self.waiting = ALL;
        }
        let mut by_hair = [0_u64; ROSTER.len()];
        for (id, person) in ROSTER.iter().enumerate() {
            by_hair[person.hair as usize] |= 1 << id;
        }
        let mut choices = Vec::with_capacity(ROSTER.len());
        let mut start = 0;
        for count in ROWS {
            let mut used = 0;
            let row = start..start + count;
            for slot in row.clone() {
                let previous = (slot > start).then(|| self.person(slot - 1));
                let mut best = None;
                choices.clear();
                for (id, person) in ROSTER.iter().enumerate() {
                    let group = by_hair[person.hair as usize];
                    if available & (1 << id) == 0 {
                        continue;
                    }
                    // Spread the most numerous haircuts across tracks. Then
                    // favour a contrast in posture and dress between neighbours.
                    // Give the two close spectators a chance to dance in
                    // full view next time, and bring new faces forward.
                    let last = self.last_place[id] as usize;
                    let score = (
                        used & (1 << id) == 0,
                        self.waiting & (1 << id) != 0,
                        (self.waiting & group).count_ones(),
                        !row.contains(&last),
                        last != slot,
                        previous.is_none_or(|p| {
                            p.rhythm != person.rhythm && p.steps[0] != person.steps[0]
                        }),
                        previous.is_none_or(|p| p.outfit != person.outfit),
                        person.hair != self.person(slot).hair,
                    );
                    if Some(score) > best {
                        best = Some(score);
                        choices.clear();
                    }
                    if Some(score) == best {
                        choices.push(id);
                    }
                }
                let id = choices[random_index(choices.len())];
                self.members[slot] = id as u8;
                self.waiting &= !(1 << id);
                available &= !(1 << id);
                used |= by_hair[ROSTER[id].hair as usize];
            }
            // A draw can leave a returning dancer with just their old
            // place. Swap within the row to preserve its mix of silhouettes.
            for slot in row.clone() {
                let last = |i: usize| self.last_place[self.members[i] as usize] as usize;
                if last(slot) == slot
                    && let Some(other) = row.clone().find(|&i| last(i) != slot)
                {
                    self.members.swap(slot, other);
                }
            }
            start += count;
        }
        for (slot, &id) in self.members.iter().enumerate() {
            self.last_place[id as usize] = slot as u8;
        }
    }

    pub(super) fn person(&self, index: usize) -> &'static Person {
        &ROSTER[self.members[index] as usize]
    }

    pub(super) fn cue(&self, index: usize) -> usize {
        index + self.members[COUNT - 1] as usize
    }
}

const PAIRS: usize = ROWS[0] / 2 + ROWS[1] / 2;
const INTERVAL: u32 = 24;
const ROUND: f32 = (INTERVAL as usize * PAIRS) as f32;
const START: f32 = 10.;
pub(super) const STRIDES: f32 = 6.;
const END: f32 = START + 2. * STRIDES;

// Count off a new exchange on the downbeat. If the bass drops out, let the
// current pair land before stopping, never freeze a dancer on one foot.
#[derive(Clone, Copy, Default)]
pub(super) struct Floor {
    count: u32,
    moving: bool,
}

impl Floor {
    pub(super) fn on_beat(&mut self, bass: f32) {
        if self.moving {
            self.count += 1;
        }
        if self.count.is_multiple_of(INTERVAL) {
            self.moving = bass > 0.32;
        }
    }

    pub(super) fn time(self, beat: f32) -> f32 {
        self.count as f32 + if self.moving { beat.fract() } else { 0. }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pair {
    time: f32,
    pub toward: f32,
    pub to: usize,
    pub phrase: usize,
}

impl Cast {
    // Alternate even and odd neighbours on successive rounds. Each dancer
    // progresses one place at a time, sitting out a round at either edge
    // before turning back. The two close spectators stay in the wings.
    pub(super) fn place(&self, row: usize, home: usize, beat: f32) -> (usize, Option<Pair>) {
        if row == 2 {
            return (home, None);
        }
        let period = 2 * ROWS[row];
        let start = if home.is_multiple_of(2) {
            home
        } else {
            period - 1 - home
        };
        let round = (beat / ROUND) as usize;
        let column = |n: usize| {
            let slot = (start + n) % period;
            slot.min(period - 1 - slot)
        };
        let from = column(round);
        let to = column(round + 1);
        if from == to {
            return (from, None);
        }
        let index = row * (ROWS[0] / 2) + from.min(to) / 2;
        let delay = INTERVAL as f32 * ((index * 3 + self.members[0] as usize) % PAIRS) as f32;
        let pair = Pair {
            time: beat.rem_euclid(ROUND) - delay,
            toward: if from < to { 1. } else { -1. },
            to,
            phrase: self.members[1] as usize + (beat / INTERVAL as f32) as usize,
        };
        (from, Some(pair))
    }
}

impl Pair {
    pub(super) fn duet(self) -> Option<(f32, f32)> {
        let time = self.time.rem_euclid(ROUND * 0.5);
        let direction = if self.time < START {
            self.toward
        } else {
            -self.toward
        };
        (time < 8.).then_some((time, direction))
    }

    pub(super) fn prepare(self) -> Option<(f32, f32)> {
        let mix = ease(1. + (self.time - START).min(END - self.time) / 2.);
        (mix > 0.).then_some((self.time, mix))
    }

    pub(super) fn travel(self) -> Option<f32> {
        (START..END)
            .contains(&self.time)
            .then_some(self.time - START)
    }

    pub(super) fn overlap(self) -> f32 {
        ease(1. - (self.time - (START + END) * 0.5).abs() / 4.)
    }

    // Six step-togethers. Both shoes and the body follow the same path,
    // with different timing inside each pair of beats.
    pub(super) fn progress(self) -> f32 {
        let count = ((self.time - START) * 0.5).clamp(0., STRIDES);
        (count.floor() + ease(count.fract())) / STRIDES
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Lights, Show};
    use super::*;

    #[test]
    fn new_tracks_recast_all_seventeen_places_but_pauses_and_seeks_do_not() {
        assert_eq!(COUNT, 17);
        let mut show = Show::default();
        let mut seen = 0;
        for track in 1..=120 {
            let previous = show.cast;
            show.advance(track, 0., [0.; 2], Lights::default());
            let cast = show.cast;
            let ids = cast.members;
            for (i, &id) in ids.iter().enumerate() {
                if track > 1 {
                    assert!(!previous.members.contains(&id));
                }
                assert_ne!(previous.last_place[id as usize], i as u8);
                assert!(!ids[..i].contains(&id));
                seen |= 1_u64 << id;
            }
            if track % 3 == 0 {
                assert_eq!(seen, ALL, "missing profiles after track {track}");
                seen = 0;
            }
            let mut start = 0;
            for count in ROWS {
                for i in start..start + count {
                    assert!(
                        ids[start..i]
                            .iter()
                            .all(|&n| ROSTER[n as usize].hair != cast.person(i).hair)
                    );
                }
                start += count;
            }
            for position in [0., 0.025, 0.025, 57., 1.] {
                show.advance(track, position, [0.; 2], Lights::default());
                assert_eq!(show.cast, cast);
            }
        }
    }

    #[test]
    fn dancers_reach_new_neighbours_without_jumps_or_double_booked_places() {
        let cast = Cast::default();
        for (row, count) in ROWS.into_iter().enumerate() {
            let mut visits = vec![vec![false; count]; count];
            for round in 0..2 * count {
                let mut taken = vec![false; count];
                for (i, seen) in visits.iter_mut().enumerate() {
                    let (from, pair) = cast.place(row, i, round as f32 * ROUND);
                    assert!(!taken[from]);
                    taken[from] = true;
                    seen[from] = true;
                    if row == 2 {
                        assert!(pair.is_none() && from == i);
                    } else if let Some(pair) = pair {
                        assert_eq!(from.abs_diff(pair.to), 1);
                    }
                }
            }
            if row < 2 {
                assert!(visits.iter().flatten().all(|&seen| seen));
            }
        }

        for sample in 0..=(2. * ROUND * 20.) as usize {
            let beat = sample as f32 / 20.;
            let mut passing = 0;
            for (row, count) in ROWS.into_iter().enumerate() {
                let mut sum = 0.;
                for i in 0..count {
                    let position = |(from, pair): (usize, Option<Pair>)| {
                        from as f32 + pair.map_or(0., |p| p.toward * p.progress())
                    };
                    let place = cast.place(row, i, beat);
                    let next = cast.place(row, i, beat + 0.05);
                    assert!((position(place) - position(next)).abs() < 0.007);
                    sum += position(place);
                    passing += usize::from(place.1.and_then(Pair::travel).is_some());
                }
                // Partners always travel equal and opposite distances.
                assert!((sum - (0..count).sum::<usize>() as f32).abs() < 0.001);
            }
            assert!(passing == 0 || passing == 2);
        }
    }

    #[test]
    fn a_quiet_break_finishes_the_exchange_then_waits_for_the_bass() {
        let mut floor = Floor::default();
        for _ in 0..50 {
            floor.on_beat(0.1);
            assert_eq!(floor.time(0.5), 0.);
        }
        for beat in 0..40 {
            floor.on_beat(if beat < 14 { 0.9 } else { 0.1 });
            assert_eq!(floor.time(0.5), (beat as f32 + 0.5).min(INTERVAL as f32));
        }
        floor.on_beat(0.9);
        assert_eq!(floor.time(0.5), INTERVAL as f32 + 0.5);
    }
}
