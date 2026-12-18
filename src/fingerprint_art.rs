// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Canvas fingerprint graphic for polkit verify (waiting / matched states).

use cosmic::iced::mouse;
use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use cosmic::iced::{Color, Radians, Rectangle, Renderer};
use cosmic::Theme;

const RIDGES: u32 = 5;
const PIECES_PER_RIDGE: u32 = 4;
pub const PIECE_COUNT: u32 = RIDGES * PIECES_PER_RIDGE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerifyLook {
    /// Dim outline — reader unavailable or idle before listening.
    #[default]
    Dim,
    /// Accent mid-fill — waiting for a finger.
    Waiting,
    /// Fully lit — match accepted.
    Matched,
}

#[derive(Debug, Clone, Copy)]
pub struct FingerprintArt {
    pub look: VerifyLook,
}

impl FingerprintArt {
    fn lit_pieces(self) -> u32 {
        match self.look {
            VerifyLook::Dim => 0,
            VerifyLook::Waiting => PIECE_COUNT / 2,
            VerifyLook::Matched => PIECE_COUNT,
        }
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

        for ridge in 0..RIDGES {
            let t = (ridge as f32 + 1.0) / (RIDGES as f32 + 0.35);
            let r = radius * (1.05 - t * 0.72);
            let stroke_width = (radius * 0.055).clamp(2.5, 5.5);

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

        let core_lit = lit_pieces >= PIECE_COUNT.saturating_sub(2);
        let mut core_color = if core_lit { accent } else { dim };
        if !core_lit {
            core_color.a = 0.35;
        }
        frame.fill(&Path::circle(center, radius * 0.08), core_color);

        vec![frame.into_geometry()]
    }
}
