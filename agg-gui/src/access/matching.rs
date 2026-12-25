//! Which of a parent's last children each of its new children is, so that it
//! takes over the id ([`carry_over`]), and how sure that is ([`Strength`]).
//!
//! Tried in this order, each old child taken once:
//! 1. the same widget ([`Identity`]) with the same role. An address counts
//!    only with the same role, `Widget::id` and name, since another widget
//!    may stand there now. A widget's own part goes by its key;
//! 2. the same `Widget::id` and role;
//! 3. the same name and role;
//! 4. the same position and role.
//!
//! The last three are for an app that rebuilt its widgets: the client keeps
//! its place, on the widget that replaced the one it was reading. Two
//! different `Widget::id`s are never taken for each other there. Being a
//! good place to stand is not enough to click on, though. The one "Delete"
//! button beside a label may be rebuilt beside another ([`Strength::Named`]),
//! and of three rows each with one, rebuilt as two, nobody can say which is
//! which ([`Strength::Weak`]).

use super::stamp::Identity;
use super::AccessRole;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// A child as far as matching is concerned.
#[derive(Clone, Copy)]
pub(super) struct Candidate<'a> {
    pub what: What,
    pub role: AccessRole,
    /// `Widget::id`, never empty.
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum What {
    Widget(Identity),
    /// The part of the parent widget with this key.
    Part(u64),
}

/// A new child's match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Carry {
    /// The old child's place.
    pub old: usize,
    pub strength: Strength,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Strength {
    /// The very same widget.
    Same,
    /// The same thing, if the parent is.
    InParent,
    /// The only one of its role and name, now as then.
    Named,
    /// The likeliest, but it may be another thing.
    Weak,
}

/// The old child each of `new` takes over from, if any.
pub(super) fn carry_over(old: &[Candidate<'_>], new: &[Candidate<'_>]) -> Vec<Option<Carry>> {
    let mut m = Matching {
        old,
        new,
        claimed: vec![false; old.len()],
        carries: vec![None; new.len()],
    };
    // Mostly nothing moved.
    for (place, (o, n)) in old.iter().zip(new).enumerate() {
        if o.known_by() == n.known_by() {
            m.claim(place, place, n.known_strength());
        }
    }
    m.by(false, |c, _| Some(c.known_by()), |c, _| c.known_strength());
    m.doubt_addresses();
    m.by(
        true,
        |c, _| c.widget(c.id),
        |_, unique| {
            if unique {
                Strength::InParent
            } else {
                Strength::Weak
            }
        },
    );
    m.by(
        true,
        |c, _| c.widget(c.name),
        |_, unique| {
            if unique {
                Strength::Named
            } else {
                Strength::Weak
            }
        },
    );
    m.by(
        true,
        |c, place| c.widget(Some(place)),
        |_, _| Strength::Weak,
    );
    m.carries
}

impl<'a> Candidate<'a> {
    /// What this child is known by, with all that must agree for it to count.
    fn known_by(&self) -> (What, Option<AccessRole>, Option<&'a str>, Option<&'a str>) {
        match self.what {
            What::Part(_) => (self.what, None, None, None),
            What::Widget(Identity::Stamp(_)) => (self.what, Some(self.role), None, None),
            What::Widget(Identity::Address(_)) => (self.what, Some(self.role), self.id, self.name),
        }
    }

    fn known_strength(&self) -> Strength {
        match self.what {
            What::Widget(Identity::Stamp(_)) => Strength::Same,
            _ => Strength::InParent,
        }
    }

    /// `trait_` with the role, for a widget that has it.
    fn widget<T>(&self, trait_: Option<T>) -> Option<(AccessRole, T)> {
        match self.what {
            What::Widget(_) => Some((self.role, trait_?)),
            What::Part(_) => None,
        }
    }
}

struct Matching<'c, 'a> {
    old: &'c [Candidate<'a>],
    new: &'c [Candidate<'a>],
    claimed: Vec<bool>,
    carries: Vec<Option<Carry>>,
}

/// The old children with one key: how many, and the unclaimed ones in order,
/// those with a `Widget::id` apart.
#[derive(Default)]
struct Alike {
    count: usize,
    with_id: VecDeque<usize>,
    without_id: VecDeque<usize>,
}

impl<'c, 'a> Matching<'c, 'a> {
    fn claim(&mut self, new: usize, old: usize, strength: Strength) {
        self.claimed[old] = true;
        self.carries[new] = Some(Carry { old, strength });
    }

    /// Match the new children still unmatched to the old ones still unclaimed
    /// with the same `key`, first to first; with `ids_agree`, not across two
    /// different `Widget::id`s. `strength` hears whether the key is unique
    /// among all children, old and new.
    fn by<K: Hash + Eq>(
        &mut self,
        ids_agree: bool,
        key: impl Fn(&Candidate<'a>, usize) -> Option<K>,
        strength: impl Fn(&Candidate<'a>, bool) -> Strength,
    ) {
        if self.carries.iter().all(Option::is_some) {
            return;
        }
        let mut olds: HashMap<K, Alike> = HashMap::new();
        for (place, old) in self.old.iter().enumerate() {
            let Some(key) = key(old, place) else {
                continue;
            };
            let alike = olds.entry(key).or_default();
            alike.count += 1;
            if !self.claimed[place] {
                match old.id {
                    Some(_) if ids_agree => alike.with_id.push_back(place),
                    _ => alike.without_id.push_back(place),
                }
            }
        }
        let mut news: HashMap<K, usize> = HashMap::new();
        for (place, new) in self.new.iter().enumerate() {
            if let Some(key) = key(new, place) {
                *news.entry(key).or_default() += 1;
            }
        }
        for (place, new) in self.new.iter().enumerate() {
            if self.carries[place].is_some() {
                continue;
            }
            let Some(key) = key(new, place) else {
                continue;
            };
            let Some(alike) = olds.get_mut(&key) else {
                continue;
            };
            let first = |of: &VecDeque<usize>| of.front().copied();
            let named =
                first(&alike.with_id).filter(|&at| new.id.is_none() || self.old[at].id == new.id);
            let plain = first(&alike.without_id);
            let from_named = match (named, plain) {
                (Some(named), Some(plain)) => named < plain,
                (named, _) => named.is_some(),
            };
            let queue = match from_named {
                true => &mut alike.with_id,
                false => &mut alike.without_id,
            };
            let unique = alike.count == 1 && news.get(&key) == Some(&1);
            if let Some(old) = queue.pop_front() {
                self.claim(place, old, strength(new, unique));
            }
        }
    }

    /// Weaken the matches made by address unless every child stands where it
    /// stood: a rebuilt list hands its addresses to other rows, so then a
    /// child is only what it looks like.
    fn doubt_addresses(&mut self) {
        let by_address = |c: &Candidate<'_>| matches!(c.what, What::Widget(Identity::Address(_)));
        let unmoved = self.old.len() == self.new.len()
            && self.old.iter().zip(self.new).all(|(o, n)| o.what == n.what);
        if unmoved || !self.new.iter().any(by_address) {
            return;
        }
        let looks = |c: &Candidate<'a>| (c.role, c.id, c.name);
        let mut counts: HashMap<_, [usize; 2]> = HashMap::new();
        for (side, children) in [self.old, self.new].into_iter().enumerate() {
            for child in children {
                counts.entry(looks(child)).or_default()[side] += 1;
            }
        }
        for (child, carry) in self.new.iter().zip(&mut self.carries) {
            if let Some(carry) = carry.as_mut().filter(|_| by_address(child)) {
                carry.strength = match (counts.get(&looks(child)), child.id) {
                    (Some([1, 1]), Some(_)) => Strength::InParent,
                    (Some([1, 1]), None) => Strength::Named,
                    _ => Strength::Weak,
                };
            }
        }
    }
}
