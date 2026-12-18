// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Canvas fingerprint that lights ridge segments as enrollment stages complete.

use cosmic::iced::mouse;
use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use cosmic::iced::{Color, Radians, Rectangle, Renderer};
use cosmic::Theme;

/// How many ridge rings to draw (independent of device stage count).
const RIDGES: u32 = 5;
/// Angular pieces per ridge — together these are the “pieces” that light up.
const PIECES_PER_RIDGE: u32 = 4;

pub const PIECE_COUNT: u32 = RIDGES * PIECES_PER_RIDGE;

#[derive(Debug, Clone, Copy)]
pub struct FingerprintArt {
    /// Number of successful scans so far.
    pub lit: u32,
    /// Total scans the device wants (0 if unknown yet).
    pub total: u32,
}

impl FingerprintArt {
    /// How many graphic pieces should be lit for the current enroll progress.
    pub fn lit_pieces(self) -> u32 {
        if self.total == 0 {
            return self.lit.min(PIECE_COUNT);
        }
        let ratio = (self.lit as f32 / self.total as f32).clamp(0.0, 1.0);
        (ratio * PIECE_COUNT as f32).round() as u32
    }
}

impl<Message> canvas::Program<Message, Theme, Renderer> for FingerprintArt {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = frame.center();
        let radius = bounds.width.min(bounds.height) * 0.42;

        let accent: Color = theme.cosmic().accent_color().into();
        let mut dim: Color = theme.cosmic().on_bg_color().into();
        dim.a = 0.22;

        let lit_pieces = self.lit_pieces();
        let mut piece_index = 0u32;

        // Outer → inner ridges; each ridge is a horseshoe of arc pieces.
        for ridge in 0..RIDGES {
            let t = (ridge as f32 + 1.0) / (RIDGES as f32 + 0.35);
            let r = radius * (1.05 - t * 0.72);
            let stroke_width = (radius * 0.055).clamp(2.5, 5.5);

            // Leave a gap at the bottom so it reads as a fingerprint, not a bullseye.
            let sweep_start = Radians(-std::f32::consts::FRAC_PI_2 - 2.35);
            let sweep_end = Radians(-std::f32::consts::FRAC_PI_2 + 2.35);
            let sweep = sweep_end.0 - sweep_start.0;

            for piece in 0..PIECES_PER_RIDGE {
                let a0 = Radians(sweep_start.0 + sweep * (piece as f32) / PIECES_PER_RIDGE as f32);
                let a1 = Radians(
                    sweep_start.0 + sweep * (piece as f32 + 1.0) / PIECES_PER_RIDGE as f32 - 0.04,
                );

                let path = Path::new(|builder| {
                    builder.arc(canvas::path::Arc {
                        center,
                        radius: r,
                        start_angle: a0,
                        end_angle: a1,
                    });
                });

                let color = if piece_index < lit_pieces {
                    accent
                } else {
                    dim
                };

                frame.stroke(
                    &path,
                    Stroke::default()
                        .with_width(stroke_width)
                        .with_line_cap(canvas::LineCap::Round)
                        .with_color(color),
                );

                piece_index += 1;
            }
        }

        // Core whorl — lights when enrollment is nearly done.
        let core_lit = lit_pieces >= PIECE_COUNT.saturating_sub(2);
        let mut core_color = if core_lit { accent } else { dim };
        if !core_lit {
            core_color.a = 0.35;
        }
        frame.fill(&Path::circle(center, radius * 0.08), core_color);

        vec![frame.into_geometry()]
    }
}
