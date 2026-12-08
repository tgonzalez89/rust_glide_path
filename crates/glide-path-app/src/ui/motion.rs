//! What moved between two scenes of the same cockpit, so the drawing can animate it.
//!
//! The scene is rebuilt whenever the game changes, so the animations come from comparing the
//! scene shown before with the new one. The narration is updated in the same rebuild, so
//! the drawing never runs ahead of it. Plain Rust, tested without a window.

use super::art::{ArtKey, Board};
use super::layout::Rect;
use super::scene::{BoardScene, Element, Scene};

/// How an element of the new scene arrives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Motion {
    /// It slides in from this offset (a track advancing).
    #[cfg(feature = "bevy")]
    Move { dx: f32, dy: f32 },
    /// It turns from this angle, in degrees (the tilt needle).
    Turn { from: f32 },
    /// It pops in (a die placed, traffic arriving, a light coming on).
    Appear,
    /// It tumbles in (dice just rolled).
    Roll,
    /// It shrinks away (only for [`Changes::gone`]).
    #[cfg_attr(
        not(feature = "bevy"),
        expect(dead_code, reason = "only the Bevy front end plays motions")
    )]
    Vanish,
}

/// The motions from one scene to the next.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Changes {
    /// The motion of element `n` of a board of the new scene.
    pub(crate) arrive: Vec<(Board, usize, Motion)>,
    /// Pieces that left (cleared traffic, cleared faults), with where they were.
    pub(crate) gone: Vec<(Board, Element, Rect)>,
    /// Track origins before their current spaces shifted into the openings.
    pub(crate) tracks: Vec<(Board, f32)>,
}

impl Changes {
    /// The initial vertical displacement of a moving track.
    #[cfg(feature = "bevy")]
    pub(crate) fn track(&self, board: Board) -> Option<f32> {
        self.tracks
            .iter()
            .find(|(b, _)| *b == board)
            .map(|(_, dy)| *dy)
    }

    /// The motion of element `index` on `board`, if any.
    #[cfg_attr(
        not(feature = "bevy"),
        expect(dead_code, reason = "only the Bevy front end plays motions")
    )]
    pub(crate) fn of(&self, board: Board, index: usize) -> Option<Motion> {
        self.arrive
            .iter()
            .find(|(b, n, _)| *b == board && *n == index)
            .map(|(_, _, motion)| *motion)
    }

    /// The pieces that left `board`.
    pub(crate) fn gone_from(&self, board: Board) -> impl Iterator<Item = (&Element, &Rect)> {
        self.gone
            .iter()
            .filter(move |(b, _, _)| *b == board)
            .map(|(_, element, rect)| (element, rect))
    }
}

/// Pieces that pop in when they show up.
const fn appears(art: ArtKey) -> bool {
    matches!(
        art,
        ArtKey::Traffic
            | ArtKey::Penguin
            | ArtKey::Light(true)
            | ArtKey::Fault(Some(_))
            | ArtKey::Rung(true)
            | ArtKey::Blocker
            | ArtKey::Weather(_)
    )
}

/// Pieces that shrink away when they leave.
const fn vanishes(art: ArtKey) -> bool {
    matches!(
        art,
        ArtKey::Traffic | ArtKey::Penguin | ArtKey::Fault(Some(_))
    )
}

/// Whether two elements are the same piece in the same spot.
fn same(a: &Element, b: &Element) -> bool {
    a.art == b.art && a.at == b.at && a.label == b.label
}

/// The dice values in a hand, sorted.
fn hand_values(board: &BoardScene) -> Vec<u8> {
    let mut values: Vec<u8> = board
        .elements
        .iter()
        .filter_map(|e| match e.art {
            ArtKey::Die(_, value) => Some(value),
            _ => None,
        })
        .collect();
    values.sort_unstable();
    values
}

/// Whether every value of `new` was already in `old` (dice were only used up).
fn used_up(old: &[u8], new: &[u8]) -> bool {
    let mut left = old.to_vec();
    new.iter().all(|value| {
        left.iter()
            .position(|v| v == value)
            .map(|at| left.remove(at))
            .is_some()
    })
}

/// What changed from `old` to `new` (two scenes of the same pilot's cockpit).
pub(crate) fn changes(old: &Scene, new: &Scene) -> Changes {
    let mut changes = Changes::default();
    for board in [Board::Route, Board::Descent] {
        if let (Some(before), Some(after)) = (old.track_top(board), new.track_top(board))
            && (before - after).abs() > f32::EPSILON
        {
            changes.tracks.push((board, before - after));
        }
    }
    for (before, after) in old.boards().into_iter().zip(new.boards()) {
        let board = after.layout.board;
        let rolled = board == Board::Hand && !used_up(&hand_values(before), &hand_values(after));
        for (index, element) in after.elements.iter().enumerate() {
            let motion = match element.art {
                ArtKey::Needle | ArtKey::Axis | ArtKey::WindPlane => before
                    .elements
                    .iter()
                    .find(|e| e.art == element.art)
                    .filter(|e| (e.turn - element.turn).abs() > f32::EPSILON)
                    .map(|e| Motion::Turn { from: e.turn }),
                ArtKey::Die(..) if board == Board::Hand => rolled.then_some(Motion::Roll),
                art if (appears(art)
                    || matches!(art, ArtKey::Die(..) | ArtKey::TraineeToken(_)))
                    && !before.elements.iter().any(|e| same(e, element)) =>
                {
                    Some(Motion::Appear)
                }
                _ => None,
            };
            if let Some(motion) = motion {
                changes.arrive.push((board, index, motion));
            }
        }
        for element in &before.elements {
            if vanishes(element.art)
                && !after.elements.iter().any(|e| same(e, element))
                && let Some(rect) = before.rect(element)
            {
                changes.gone.push((board, element.clone(), rect));
            }
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glide_path_rules::{Action, Catalogue, CockpitView, GlidePath, Seat, Step};
    use tabletop_core::Engine;
    use tabletop_core::choice::ActionTree;

    use super::*;
    use crate::ui::art::Anchor;
    use crate::ui::layout::CodeLayout;
    use crate::ui::scene::{self, Input};

    fn view(id: &str) -> Result<CockpitView, String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario(id).map_err(|e| e.to_string())?;
        let (mut engine, _) = Engine::<GlidePath>::new(scenario, 3).map_err(|e| e.to_string())?;
        for seat in Seat::ALL {
            engine
                .submit(seat, Action::Ready, Duration::ZERO)
                .map_err(|e| e.to_string())?;
        }
        Ok(engine.view(Seat::Captain))
    }

    fn scene_of(view: &CockpitView) -> Scene {
        let choices = view.options(&[]);
        let steps: [Step; 0] = [];
        scene::build(
            Input {
                view,
                choices: &choices,
                steps: &steps,
                marked: &[],
            },
            &CodeLayout,
        )
    }

    fn motions(changes: &Changes, scene: &Scene, art: impl Fn(ArtKey) -> bool) -> Vec<Motion> {
        changes
            .arrive
            .iter()
            .filter(|(board, index, _)| {
                scene
                    .boards()
                    .iter()
                    .find(|b| b.layout.board == *board)
                    .and_then(|b| b.elements.get(*index))
                    .is_some_and(|e| art(e.art))
            })
            .map(|(_, _, motion)| *motion)
            .collect()
    }

    #[test]
    fn nothing_moves_when_nothing_changed() -> Result<(), String> {
        let view = view("S00")?;
        let scene = scene_of(&view);
        assert_eq!(changes(&scene, &scene), Changes::default());
        Ok(())
    }

    #[test]
    fn the_tracks_slide_and_the_needle_turns() -> Result<(), String> {
        let mut view = view("S00")?;
        let before = scene_of(&view);
        view.route.current += 1;
        view.descent.current += 1;
        view.tilt = 1;
        let after = scene_of(&view);
        let changes = changes(&before, &after);
        assert_eq!(
            changes.tracks,
            [(Board::Route, -76.0), (Board::Descent, -76.0)]
        );
        let needle = motions(&changes, &after, |a| a == ArtKey::Needle);
        assert_eq!(needle, [Motion::Turn { from: 0.0 }]);
        Ok(())
    }

    #[test]
    fn a_placed_die_pops_in_and_using_dice_does_not_roll_the_rest() -> Result<(), String> {
        let mut view = view("S00")?;
        let before = scene_of(&view);
        let die = view.hand.remove(0);
        let slot = view.panel.slots.first_mut().ok_or("no slot")?;
        slot.occupant = Some(glide_path_rules::Placed {
            seat: Seat::Captain,
            value: die.value,
            live: true,
            trainee_token: false,
            traffic_die: false,
        });
        let after = scene_of(&view);
        let changes = changes(&before, &after);
        assert_eq!(
            motions(&changes, &after, |a| matches!(a, ArtKey::Die(..))),
            [Motion::Appear]
        );
        Ok(())
    }

    #[test]
    fn new_dice_roll_in() -> Result<(), String> {
        let mut view = view("S00")?;
        let before = scene_of(&view);
        for die in &mut view.hand {
            die.value = die.value % 6 + 1;
        }
        let after = scene_of(&view);
        let changes = changes(&before, &after);
        let rolled = motions(&changes, &after, |a| matches!(a, ArtKey::Die(..)));
        assert_eq!(rolled.len(), view.hand.len());
        assert!(rolled.iter().all(|m| *m == Motion::Roll));
        Ok(())
    }

    #[test]
    fn shared_size_is_retained_when_tokens_vanish() -> Result<(), String> {
        use crate::ui::skin::{Skin, SkinLayout};
        let skin = Skin::parse("Skin(version: 10, component_sizes: [(Traffic, (40, 30))])")?;
        let layout = SkinLayout(&skin);
        let make = |view: &CockpitView| {
            scene::build(
                Input {
                    view,
                    choices: &[],
                    steps: &[],
                    marked: &[],
                },
                &layout,
            )
        };
        let mut view = view("S00")?;
        let before = make(&view);
        let token = before
            .route
            .elements
            .iter()
            .find(|e| e.art == ArtKey::Traffic)
            .ok_or("traffic")?;
        let base = before.route.layout.get(token.at).ok_or("base")?;
        for segment in &mut view.route.segments {
            segment.traffic = 0;
        }
        let after = make(&view);
        let changes = changes(&before, &after);
        let (_, rect) = changes
            .gone_from(Board::Route)
            .find(|(e, _)| e.at == token.at)
            .ok_or("vanishing token")?;
        assert_eq!((rect.w, rect.h), (40.0, 30.0));
        assert_eq!(
            (rect.x, rect.y),
            (
                base.x + (base.w - 40.0) / 2.0,
                base.y + (base.h - 30.0) / 2.0
            )
        );
        Ok(())
    }

    #[test]
    fn cleared_traffic_shrinks_away_and_new_traffic_pops_in() -> Result<(), String> {
        let mut view = view("S00")?;
        let before = scene_of(&view);
        let busy = view
            .route
            .segments
            .iter()
            .position(|s| s.traffic > 0)
            .ok_or("no traffic")?;
        let quiet = view
            .route
            .segments
            .iter()
            .position(|s| s.traffic == 0)
            .ok_or("no quiet segment")?;
        if let Some(segment) = view.route.segments.get_mut(busy) {
            segment.traffic = 0;
        }
        if let Some(segment) = view.route.segments.get_mut(quiet) {
            segment.traffic = 1;
        }
        let after = scene_of(&view);
        let changes = changes(&before, &after);
        let gone: Vec<Anchor> = changes.gone_from(Board::Route).map(|(e, _)| e.at).collect();
        assert_eq!(gone, [Anchor::SegmentTrafficPiece(busy, 0)]);
        assert_eq!(
            motions(&changes, &after, |a| a == ArtKey::Traffic),
            [Motion::Appear, Motion::Appear]
        );
        Ok(())
    }
}
