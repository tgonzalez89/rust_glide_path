//! Reference geometry for straight vertical illustrated tracks.

use glide_path_rules::{AltitudeStep, Descent, Route};
use serde::{Deserialize, Serialize};

use crate::ui::art::{Anchor, Board};
use crate::ui::asset_paths::IdKind;
use crate::ui::layout::{BoardLayout, Rect};

type BoxDef = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Kind {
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

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrackDef {
    pub(super) kind: Kind,
    #[serde(default)]
    pub(super) id: Option<String>,
    width: f32,
    top: f32,
    pitch: f32,
    bottom: f32,
    space: BoxDef,
    #[serde(default)]
    traffic: Option<BoxDef>,
    #[serde(default)]
    token_size: Option<f32>,
    #[serde(default)]
    retry: Option<(f32, f32)>,
    #[serde(default)]
    printed_steps: Option<Vec<AltitudeStep>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackImage {
    def: TrackDef,
    rows: Option<usize>,
    printed_steps: Option<Vec<AltitudeStep>>,
}

fn bounds((x, y, w, h): BoxDef, _width: f32, _height: f32) -> bool {
    [x, y, w, h].iter().all(|v| v.is_finite()) && w > 0.0 && h > 0.0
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
    pub(super) fn family_size(&self) -> (f32, f32) {
        (self.width, self.pitch)
    }

    pub(super) fn check(&self) -> Result<(), String> {
        if !self.width.is_finite()
            || !(0.01..=100_000.0).contains(&self.width)
            || !self.pitch.is_finite()
            || !(0.01..=100_000.0).contains(&self.pitch)
            || !self.top.is_finite()
            || self.top < 0.0
            || !self.bottom.is_finite()
            || self.bottom < 0.0
            || !bounds(self.space, self.width, self.pitch)
            || self.space.2 < 0.01
            || self.space.3 < 0.01
        {
            return Err("invalid track dimensions, pitch, or space rectangle".into());
        }
        match self.kind {
            Kind::Approach => {
                if !self
                    .traffic
                    .is_some_and(|r| bounds(r, self.width, self.pitch))
                    || !self.token_size.is_some_and(|v| v.is_finite() && v > 0.0)
                {
                    return Err(
                        "approach track requires a valid traffic region and token size".into(),
                    );
                }
            }
            Kind::Altitude => {
                if !self
                    .retry
                    .is_some_and(|(x, y)| x.is_finite() && y.is_finite())
                {
                    return Err("altitude track requires a valid retry point".into());
                }
            }
        }
        Ok(())
    }

    pub(super) fn image(&self, width: u32, height: u32) -> Result<TrackImage, String> {
        self.check()?;
        let width = f32::from(u16::try_from(width).map_err(|_| "image width is too large")?);
        let height = f32::from(u16::try_from(height).map_err(|_| "image height is too large")?);
        if width <= 0.0 || height <= 0.0 {
            return Err("empty track image".into());
        }
        let actual = height * self.width / width;
        let tolerance = (self.width / width * 1.5).max(0.01).min(self.pitch * 0.25);
        let rows = (2..=512)
            .min_by(|a, b| {
                let error = |n| (self.top + count(n) * self.pitch + self.bottom - actual).abs();
                error(*a).total_cmp(&error(*b))
            })
            .filter(|n| (self.top + count(*n) * self.pitch + self.bottom - actual).abs() <= tolerance)
            .ok_or_else(|| format!("image height does not match the configured pitch and margins (reference height {actual:.2})"))?;
        Ok(TrackImage {
            def: self.clone(),
            rows: Some(rows),
            printed_steps: None,
        })
    }

    #[cfg(test)]
    pub(super) fn fixture_image(&self) -> TrackImage {
        TrackImage {
            def: self.clone(),
            rows: None,
            printed_steps: self.printed_steps.clone(),
        }
    }
}

impl TrackImage {
    pub(crate) fn family_size(&self) -> (f32, f32) {
        self.def.family_size()
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn image_height(&self) -> Option<f32> {
        Some(self.def.top + count(self.rows?) * self.def.pitch + self.def.bottom)
    }

    pub(crate) fn bind_profile(&mut self) -> Result<(), String> {
        if let Some(steps) = &self.def.printed_steps {
            if !self.supports(steps.len()) {
                return Err("altitude image row count does not match its printed profile".into());
            }
            self.printed_steps = Some(steps.clone());
        }
        Ok(())
    }

    pub(crate) fn supports_profile(&self, descent: &Descent) -> bool {
        self.supports(descent.steps.len())
            && self.printed_steps.as_ref().is_none_or(|printed| {
                printed.iter().zip(&descent.steps).all(|(a, b)| {
                    a.altitude == b.altitude && a.first == b.first && a.weather == b.weather
                })
            })
    }

    pub(crate) fn supports(&self, rows: usize) -> bool {
        (2..=512).contains(&rows) && self.rows.is_none_or(|n| n == rows)
    }

    pub(crate) fn route(&self, route: &Route, header_ratio: f32) -> Option<BoardLayout> {
        if self.def.kind != Kind::Approach || !self.supports(route.segments.len()) {
            return None;
        }
        let n = route.segments.len();
        let d = &self.def;
        let header = d.width * header_ratio;
        let height = d.top + count(n) * d.pitch + d.bottom;
        let mut layout = BoardLayout::plate(Board::Route, d.width, header + height, &[]);
        let heading = Rect::new(0.0, 0.0, d.width, header);
        layout.put(Anchor::ScenarioHeader, heading);
        layout.put(Anchor::ScenarioArtwork, heading);
        layout.put(
            Anchor::ApproachArtwork,
            Rect::new(0.0, header, d.width, height),
        );
        let (sx, sy, sw, sh) = d.space;
        let (tx, ty, tw, th) = d.traffic?;
        let maximum = d.token_size?;
        for (index, segment) in route.segments.iter().enumerate() {
            let y = header + d.top + count(n - 1 - index) * d.pitch;
            layout.put(Anchor::Segment(index), Rect::new(sx, y + sy, sw, sh));
            layout.put(Anchor::SegmentTraffic(index), Rect::new(tx, y + ty, tw, th));
            let tokens = usize::from(segment.traffic);
            let columns = tokens.clamp(1, 4);
            let rows = tokens.div_ceil(columns).max(1);
            let size = maximum;
            let top = ty + (th - count(rows) * size) / 2.0;
            for k in 0..tokens {
                let row = k / columns;
                let in_row = (tokens - row * columns).min(columns);
                let left = tx + (tw - count(in_row) * size) / 2.0;
                layout.put(
                    Anchor::SegmentTrafficPiece(index, k),
                    Rect::new(
                        left + count(k % columns) * size,
                        y + top + count(row) * size,
                        size,
                        size,
                    ),
                );
            }
        }
        Some(layout)
    }

    pub(crate) fn descent(&self, descent: &Descent) -> Option<BoardLayout> {
        if self.def.kind != Kind::Altitude || !self.supports(descent.steps.len()) {
            return None;
        }
        let n = descent.steps.len();
        let d = &self.def;
        let height = d.top + count(n) * d.pitch + d.bottom;
        let mut layout = BoardLayout::plate(Board::Descent, d.width, height, &[]);
        layout.put(
            Anchor::AltitudeArtwork,
            Rect::new(0.0, 0.0, d.width, height),
        );
        let (sx, sy, sw, sh) = d.space;
        let (rx, ry) = d.retry?;
        for index in 0..n {
            let y = d.top + count(n - 1 - index) * d.pitch;
            layout.put(Anchor::Step(index), Rect::new(sx, y + sy, sw, sh));
            layout.put(
                Anchor::StepRetry(index),
                Rect::new(rx - 0.5, y + ry - 0.5, 1.0, 1.0),
            );
        }
        Some(layout)
    }
}
