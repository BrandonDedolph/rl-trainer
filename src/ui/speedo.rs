//! Speedometer and boost meter, bottom right (`[effects] speedometer`).
//!
//! Drawn from [`ViewState`], so it shows the live car and the replayed one
//! alike. Speed is in uu/s and km/h (1 uu = 1 cm, so km/h = uu/s x 0.036)
//! on a bar to the car's top speed, 2300 uu/s, marked at 1410 (the most
//! throttle alone reaches) and 2200 (supersonic). The supersonic light is
//! RocketSim's `is_supersonic` (on at 2200, held above 2100 for up to 1 s,
//! as in RL). The boost meter copies the game's default one: a ring that
//! fills clockwise from the bottom with the amount (0-100) in the middle.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use bevy_egui::{
    EguiContexts, EguiPrimaryContextPass,
    egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2},
};

use crate::{Settings, view::ViewState};

/// RLConst: the car's top speed, and the most throttle alone reaches.
pub const MAX_SPEED: f32 = 2300.0;
pub const THROTTLE_MAX_SPEED: f32 = 1410.0;
pub const SUPERSONIC_SPEED: f32 = 2200.0;
/// uu/s to km/h (1 uu = 1 cm).
pub const KMH_PER_UU_S: f32 = 0.036;

const BG: Color32 = Color32::from_rgba_premultiplied(8, 10, 16, 170);
const DIM: Color32 = Color32::from_gray(110);
const TEXT: Color32 = Color32::from_gray(235);
/// Speed bar fill: white on throttle, light blue on boost, the trail's hot
/// white-orange once supersonic.
const FILL_THROTTLE: Color32 = Color32::from_rgb(220, 225, 235);
const FILL_FAST: Color32 = Color32::from_rgb(120, 190, 255);
const FILL_SUPERSONIC: Color32 = Color32::from_rgb(255, 200, 90);
/// The game's boost meter: orange ring, dark track.
const BOOST_RING: Color32 = Color32::from_rgb(255, 150, 20);
const BOOST_TRACK: Color32 = Color32::from_rgba_premultiplied(30, 30, 36, 200);

pub struct SpeedoPlugin;

impl Plugin for SpeedoPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().resource::<Settings>().effects.speedometer {
            return;
        }
        // After the panels (the replay timeline), so it sits above them.
        app.add_systems(EguiPrimaryContextPass, speedo.after(super::replay_timeline::replay_ui).run_if(not(resource_exists::<crate::shots::Export>)));
    }
}

/// What the meter shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub speed: f32,
    pub supersonic: bool,
    pub boost: f32,
}

impl Reading {
    pub fn from_view(view: &ViewState) -> Self {
        let (c0, c1) = (&view.prev.car, &view.curr.car);
        let len = |v: rocketsim_rs::math::Vec3| v.x.hypot(v.y).hypot(v.z);
        let a = view.alpha.clamp(0.0, 1.0);
        Self {
            speed: len(c0.vel) + (len(c1.vel) - len(c0.vel)) * a,
            supersonic: c1.is_supersonic,
            boost: c1.boost.clamp(0.0, 100.0),
        }
    }

    pub fn kmh(&self) -> f32 {
        self.speed * KMH_PER_UU_S
    }
}

fn speedo(mut contexts: EguiContexts, view: Res<ViewState>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let r = Reading::from_view(&view);
    let avail = ctx.available_rect();
    let size = vec2(480.0, 112.0);
    let rect = Rect::from_min_size(avail.right_bottom() - size - vec2(16.0, 16.0), size);
    egui::Area::new(egui::Id::new("speedo"))
        .fixed_pos(rect.min)
        .order(egui::Order::Background)
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            draw(ui.painter(), rect, &r);
        });
    Ok(())
}

fn draw(p: &egui::Painter, rect: Rect, r: &Reading) {
    let boost_d = rect.height();
    let speed_rect = Rect::from_min_max(rect.min, pos2(rect.right() - boost_d - 10.0, rect.bottom()));
    p.rect_filled(speed_rect, 8.0, BG);
    let inner = speed_rect.shrink2(vec2(14.0, 10.0));

    // Numbers: uu/s big, km/h beside it, the supersonic light on the right.
    let n = p.text(inner.left_top(), Align2::LEFT_TOP, format!("{:4.0}", r.speed), FontId::monospace(34.0), TEXT);
    let base = n.bottom() - 7.0;
    let u = p.text(pos2(n.right() + 4.0, base), Align2::LEFT_BOTTOM, "uu/s", FontId::proportional(13.0), DIM);
    let k = p.text(
        pos2(u.right() + 16.0, base),
        Align2::LEFT_BOTTOM,
        format!("{:3.0}", r.kmh()),
        FontId::monospace(22.0),
        TEXT,
    );
    p.text(pos2(k.right() + 4.0, base), Align2::LEFT_BOTTOM, "km/h", FontId::proportional(13.0), DIM);
    let ss = Rect::from_min_size(pos2(inner.right() - 108.0, inner.top() + 2.0), vec2(108.0, 26.0));
    if r.supersonic {
        p.rect_filled(ss, 5.0, FILL_SUPERSONIC);
        p.text(ss.center(), Align2::CENTER_CENTER, "SUPERSONIC", FontId::proportional(14.0), Color32::BLACK);
    } else {
        p.rect_stroke(ss, 5.0, Stroke::new(1.0_f32, Color32::from_gray(70)), egui::StrokeKind::Inside);
        p.text(ss.center(), Align2::CENTER_CENTER, "SUPERSONIC", FontId::proportional(14.0), Color32::from_gray(80));
    }

    // The bar, 0-2300, with its two marks.
    let bar = Rect::from_min_max(pos2(inner.left(), inner.top() + 48.0), pos2(inner.right(), inner.top() + 66.0));
    p.rect_filled(bar, 3.0, Color32::from_gray(38));
    let x_of = |v: f32| bar.left() + bar.width() * (v / MAX_SPEED).clamp(0.0, 1.0);
    let fill = if r.supersonic {
        FILL_SUPERSONIC
    } else if r.speed > THROTTLE_MAX_SPEED + 1.0 {
        FILL_FAST
    } else {
        FILL_THROTTLE
    };
    if r.speed > 0.5 {
        p.rect_filled(Rect::from_min_max(bar.min, pos2(x_of(r.speed), bar.bottom())), 3.0, fill);
    }
    for (v, label) in [(THROTTLE_MAX_SPEED, "1410"), (SUPERSONIC_SPEED, "2200")] {
        let x = x_of(v);
        p.line_segment([pos2(x, bar.top() - 3.0), pos2(x, bar.bottom() + 3.0)], Stroke::new(2.0_f32, Color32::BLACK));
        p.line_segment([pos2(x, bar.top() - 3.0), pos2(x, bar.bottom() + 3.0)], Stroke::new(1.0_f32, Color32::WHITE));
        p.text(pos2(x, bar.bottom() + 4.0), Align2::CENTER_TOP, label, FontId::monospace(11.0), DIM);
    }
    p.text(pos2(bar.left(), bar.bottom() + 4.0), Align2::LEFT_TOP, "0", FontId::monospace(11.0), DIM);

    // Boost: the game's round meter.
    let centre = pos2(rect.right() - boost_d / 2.0, rect.center().y);
    boost_meter(p, centre, boost_d / 2.0, r.boost);
}

fn boost_meter(p: &egui::Painter, c: Pos2, radius: f32, boost: f32) {
    p.circle_filled(c, radius, BG);
    let ring_r = radius - 9.0;
    let width = 11.0_f32;
    p.circle_stroke(c, ring_r, Stroke::new(width, BOOST_TRACK));
    let frac = (boost / 100.0).clamp(0.0, 1.0);
    if frac > 0.0 {
        // From the bottom, clockwise on screen (y grows down).
        let start = PI / 2.0;
        let n = (64.0 * frac).ceil().max(2.0) as usize;
        let pts: Vec<Pos2> = (0..=n)
            .map(|k| {
                let a = start + TAU * frac * k as f32 / n as f32;
                c + Vec2::angled(a) * ring_r
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(width, BOOST_RING)));
    }
    p.text(c + vec2(0.0, -4.0), Align2::CENTER_CENTER, format!("{:.0}", boost.floor()), FontId::proportional(if boost >= 99.5 { 32.0 } else { 38.0 }), TEXT);
    p.text(c + vec2(0.0, 24.0), Align2::CENTER_CENTER, "BOOST", FontId::proportional(11.0), DIM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_interpolates_speed_and_takes_flags_from_the_newest_tick() {
        let mut v = ViewState::default();
        v.prev.car.vel = rocketsim_rs::math::Vec3::new(1000.0, 0.0, 0.0);
        v.curr.car.vel = rocketsim_rs::math::Vec3::new(0.0, 2000.0, 0.0);
        v.curr.car.is_supersonic = true;
        v.curr.car.boost = 33.4;
        v.alpha = 0.5;
        let r = Reading::from_view(&v);
        assert!((r.speed - 1500.0).abs() < 1e-3);
        assert!(r.supersonic);
        assert_eq!(r.boost, 33.4);
        assert!((Reading { speed: 2300.0, ..r }.kmh() - 82.8).abs() < 1e-3);
    }
}
