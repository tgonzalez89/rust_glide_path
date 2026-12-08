//! Pixel-based row measurements for uniformly spaced vertical track artwork.

use glide_path_rules::{Descent, Route, Seat, Weather};
use serde::{Deserialize, Serialize};

use crate::ui::art::{Anchor, Board};
use crate::ui::asset_paths::IdKind;
use crate::ui::layout::{BoardLayout, Rect};

type BoxDef = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Kind {
    Approach,
    Altitude,
}

impl Kind {
    pub(super) const fn from_id(kind: IdKind) -> Option<Self> {
        match kind {
            IdKind::Approach => Some(Self::Approach),
            IdKind::Altitude => Some(Self::Altitude),
            IdKind::Scenario => None,
        }
    }
}

/// The bottommost row's vertical ruler, measured in source-image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RowMeasure {
    pub(crate) x: f32,
    /// Distance from the image bottom to the ruler's lower endpoint.
    pub(crate) bottom: f32,
    pub(crate) height: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrackDef {
    pub(crate) row: RowMeasure,
    pub(crate) content: Content,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Content {
    Approach {
        traffic: BoxDef,
    },
    Altitude {
        retry: (f32, f32),
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        profiles: Vec<PrintedProfile>,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrintedProfile {
    pub(crate) id: String,
    pub(crate) steps: Vec<PrintedStep>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrintedStep {
    pub(crate) altitude: u16,
    pub(crate) first: Seat,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) weather: Vec<Weather>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackImage {
    def: TrackDef,
    size: Option<(f32, f32)>,
    rows: Option<usize>,
    printed_steps: Vec<PrintedStep>,
}

fn bounds((x, y, w, h): BoxDef) -> bool {
    [x, y, w, h, x + w, y + h].iter().all(|v| v.is_finite()) && w >= 0.01 && h >= 0.01
}

fn count(value: usize) -> f32 {
    u16::try_from(value).map_or_else(
        |_| {
            eprintln!("Track row or token count {value} exceeds the supported range");
            f32::NAN
        },
        f32::from,
    )
}

impl TrackDef {
    #[cfg(feature = "bevy")]
    pub(crate) fn standard(kind: Kind) -> Result<Self, String> {
        super::Skin::parse_raw(include_str!("../../../tests/fixtures/board-geometry.ron"))?
            .track_layouts
            .into_iter()
            .find(|def| def.kind() == kind)
            .ok_or_else(|| format!("Missing standard {kind:?} calibration"))
    }

    pub(crate) const fn kind(&self) -> Kind {
        match self.content {
            Content::Approach { .. } => Kind::Approach,
            Content::Altitude { .. } => Kind::Altitude,
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if !self.row.x.is_finite()
            || self.row.x < 0.0
            || !self.row.bottom.is_finite()
            || self.row.bottom < 0.0
            || !self.row.height.is_finite()
            || !(0.01..=100_000.0).contains(&self.row.height)
        {
            return Err("invalid row ruler position or height".into());
        }
        match &self.content {
            Content::Approach { traffic } if !bounds(*traffic) => {
                return Err("approach track requires a valid traffic region".into());
            }
            Content::Altitude {
                retry: (x, y),
                profiles,
            } => {
                if !x.is_finite() || !y.is_finite() {
                    return Err("altitude track requires a valid retry point".into());
                }
                for (i, profile) in profiles.iter().enumerate() {
                    crate::ui::asset_paths::id_filename(&profile.id)?;
                    if !(2..=512).contains(&profile.steps.len())
                        || profiles.iter().skip(i + 1).any(|p| p.id == profile.id)
                    {
                        return Err(
                            "printed profiles require unique IDs and between 2 and 512 steps"
                                .into(),
                        );
                    }
                }
            }
            Content::Approach { .. } => {}
        }
        Ok(())
    }

    pub(super) fn image(&self, width: u32, height: u32, id: &str) -> Result<TrackImage, String> {
        let width = f32::from(u16::try_from(width).map_err(|_| "image width is too large")?);
        let height = f32::from(u16::try_from(height).map_err(|_| "image height is too large")?);
        self.image_size(width, height)?.with_profile(id)
    }

    pub(crate) fn image_size(&self, width: f32, height: f32) -> Result<TrackImage, String> {
        self.check()?;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err("empty track image".into());
        }
        if self.row.x > width {
            return Err("row ruler is outside the track image width".into());
        }
        let rows = (2..=512)
            .rev()
            .find(|n| self.row.bottom + count(*n) * self.row.height <= height + 0.01)
            .ok_or("track image does not contain two measured rows")?;
        Ok(TrackImage {
            def: self.clone(),
            size: Some((width, height)),
            rows: Some(rows),
            printed_steps: Vec::new(),
        })
    }

    #[cfg(test)]
    pub(super) fn fixture_image(&self) -> TrackImage {
        TrackImage {
            def: self.clone(),
            size: None,
            rows: None,
            printed_steps: Vec::new(),
        }
    }
}

impl TrackImage {
    pub(crate) fn with_profile(mut self, id: &str) -> Result<Self, String> {
        if let Content::Altitude { profiles, .. } = &self.def.content
            && let Some(profile) = profiles.iter().find(|profile| profile.id == id)
        {
            if self.rows.is_some_and(|rows| rows != profile.steps.len()) {
                return Err("altitude image row count does not match its printed profile".into());
            }
            self.printed_steps.clone_from(&profile.steps);
        }
        Ok(self)
    }

    #[cfg(feature = "bevy")]
    pub(crate) const fn definition(&self) -> &TrackDef {
        &self.def
    }

    pub(crate) fn family_size(&self) -> (f32, f32) {
        (self.size.map_or(173.0, |size| size.0), self.def.row.height)
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn image_height(&self) -> Option<f32> {
        self.size.map(|size| size.1)
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn space_count(&self) -> Option<usize> {
        self.rows
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn row_top(&self, index: usize) -> Option<f32> {
        let rows = self.rows?;
        (index < rows).then(|| self.row_y(index, rows))
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn preview_space(&self, index: usize) -> Option<Rect> {
        let rows = self.rows?;
        (index < rows).then(|| self.space(index, rows))
    }

    fn image_size(&self, rows: usize) -> (f32, f32) {
        self.size.unwrap_or((
            173.0,
            self.def.row.bottom + count(rows) * self.def.row.height,
        ))
    }

    fn row_y(&self, index: usize, rows: usize) -> f32 {
        self.image_size(rows).1 - self.def.row.bottom - count(index + 1) * self.def.row.height
    }

    fn space(&self, index: usize, rows: usize) -> Rect {
        let width = self.image_size(rows).0;
        Rect::new(
            self.def.row.x - width / 2.0,
            self.row_y(index, rows),
            width,
            self.def.row.height,
        )
    }

    pub(crate) fn supports_profile(&self, descent: &Descent) -> bool {
        self.supports(descent.steps.len())
            && (self.printed_steps.is_empty() || {
                self.printed_steps.len() == descent.steps.len()
                    && self.printed_steps.iter().zip(&descent.steps).all(|(a, b)| {
                        a.altitude == b.altitude && a.first == b.first && a.weather == b.weather
                    })
            })
    }

    pub(crate) fn supports(&self, rows: usize) -> bool {
        (2..=512).contains(&rows) && self.rows.is_none_or(|n| n == rows)
    }

    pub(crate) fn route(&self, route: &Route, header_ratio: f32) -> Option<BoardLayout> {
        if self.def.kind() != Kind::Approach || !self.supports(route.segments.len()) {
            return None;
        }
        let n = route.segments.len();
        let (width, height) = self.image_size(n);
        let header = width * header_ratio;
        let mut layout = BoardLayout::plate(Board::Route, width, header + height, &[]);
        let heading = Rect::new(0.0, 0.0, width, header);
        layout.put(Anchor::ScenarioHeader, heading);
        layout.put(Anchor::ScenarioArtwork, heading);
        layout.put(
            Anchor::ApproachArtwork,
            Rect::new(0.0, header, width, height),
        );
        let Content::Approach {
            traffic: (tx, ty, tw, th),
        } = self.def.content
        else {
            return None;
        };
        for index in 0..n {
            let y = header + self.row_y(index, n);
            let mut space = self.space(index, n);
            space.y += header;
            layout.put(Anchor::Segment(index), space);
            layout.put(
                Anchor::SegmentTraffic(index),
                Rect::new(self.def.row.x + tx, y + ty, tw, th),
            );
        }
        Some(layout)
    }

    pub(crate) fn descent(&self, descent: &Descent) -> Option<BoardLayout> {
        if self.def.kind() != Kind::Altitude || !self.supports_profile(descent) {
            return None;
        }
        let n = descent.steps.len();
        let (width, height) = self.image_size(n);
        let mut layout = BoardLayout::plate(Board::Descent, width, height, &[]);
        layout.put(Anchor::AltitudeArtwork, Rect::new(0.0, 0.0, width, height));
        let Content::Altitude {
            retry: (rx, ry), ..
        } = self.def.content
        else {
            return None;
        };
        for index in 0..n {
            let y = self.row_y(index, n);
            layout.put(Anchor::Step(index), self.space(index, n));
            layout.put(
                Anchor::StepRetry(index),
                Rect::new(self.def.row.x + rx - 0.5, y + ry - 0.5, 1.0, 1.0),
            );
        }
        Some(layout)
    }
}
