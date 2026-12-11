//! Replay controls, keyboard and gamepad. Listed for the user in
//! `ui::replay_timeline` (keep the two in step).
//!
//! | | Keyboard | Gamepad (DualSense) |
//! |---|---|---|
//! | open replay / back to live | R (Esc to leave) | Options (the `replay` binding) |
//! | play / pause | Space | Cross |
//! | step one tick (hold to repeat) | Left / Right (Shift: 10) | D-pad left / right |
//! | speed down / up | Down / Up | D-pad down / up |
//! | previous / next marker | , / . | L1 / R1 |
//! | rewind / fast-forward | | L2 / R2 (analog) |
//! | start / end | Home / End | |
//! | free orbit / player camera | C | Square |
//! | ball cam (player camera) | B | Triangle (the `ball_cam` binding) |
//! | orbit the car / the ball | F | R3 |
//! | side / top / player camera (car and ghost) | V | |
//! | ghost on / off | G | |
//! | hide the panels | H | |
//! | ghost a tick earlier / later | [ / ] | |
//! | orbit, zoom | drag, wheel | right stick, left stick |

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
};
use bevy_egui::EguiContexts;
use rl_trainer::input::deadzone;

use super::{OpenReplay, Playback, ReplayCam, open_last_attempt};
use crate::{
    Settings,
    pad::{self, BevyPad},
    render::camera::RlCamera,
    sim::{TICK_RATE, attempts::Attempts},
    view::AppMode,
};

/// Hold a step key this long before it repeats, then repeat at this rate.
const REPEAT_DELAY_S: f32 = 0.35;
const REPEAT_HZ: f32 = 30.0;
const STICK_DZ: f32 = 0.12;
const ORBIT_RATE: f32 = 2.5;

/// This frame's free-orbit input, for `free_orbit`.
#[derive(Resource, Default)]
pub struct OrbitInput {
    /// Radians of yaw and pitch.
    pub turn: Vec2,
    /// Distance multiplier.
    pub zoom: f32,
}

/// Options / R: live -> replay of the last attempt; Options / R / Esc: back.
#[allow(clippy::too_many_arguments)]
pub fn toggle_replay(
    mode: Res<State<AppMode>>,
    mut next: ResMut<NextState<AppMode>>,
    mut attempts: ResMut<Attempts>,
    mut open: MessageWriter<OpenReplay>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    pads: Query<(&Gamepad, Option<&Name>)>,
    mut was_down: Local<bool>,
) {
    let down = pad::active(&pads).is_some_and(|gp| settings.input.replay.pressed(&BevyPad(gp)));
    let pressed = down && !*was_down;
    *was_down = down;
    match mode.get() {
        AppMode::Live => {
            if pressed || keys.just_pressed(KeyCode::KeyR) {
                open_last_attempt(&mut attempts, &mut open);
            }
        }
        AppMode::Replay => {
            if pressed || keys.just_pressed(KeyCode::KeyR) || keys.just_pressed(KeyCode::Escape) {
                next.set(AppMode::Live);
            }
        }
    }
}

#[derive(Default)]
pub struct Repeat {
    dir: i64,
    held: f32,
    next: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn replay_controls(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    pads: Query<(&Gamepad, Option<&Name>)>,
    mut contexts: EguiContexts,
    mut pb: ResMut<Playback>,
    mut orbit: ResMut<OrbitInput>,
    mut cam: Query<&mut RlCamera>,
    mut repeat: Local<Repeat>,
) {
    let dt = time.delta_secs();
    let gp = pad::active(&pads);
    let btn = |b: GamepadButton| gp.is_some_and(|g| g.just_pressed(b));
    let held = |b: GamepadButton| gp.is_some_and(|g| g.pressed(b));
    let axis = |a: GamepadAxis| deadzone(gp.and_then(|g| g.get(a)).unwrap_or(0.0), STICK_DZ);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);

    if keys.just_pressed(KeyCode::Space) || btn(GamepadButton::South) {
        pb.toggle_play();
    }
    if keys.just_pressed(KeyCode::ArrowUp) || btn(GamepadButton::DPadUp) {
        pb.change_speed(1);
    }
    if keys.just_pressed(KeyCode::ArrowDown) || btn(GamepadButton::DPadDown) {
        pb.change_speed(-1);
    }
    if keys.just_pressed(KeyCode::Period) || btn(GamepadButton::RightTrigger) {
        pb.jump_marker(1);
    }
    if keys.just_pressed(KeyCode::Comma) || btn(GamepadButton::LeftTrigger) {
        pb.jump_marker(-1);
    }
    if keys.just_pressed(KeyCode::Home) {
        pb.playing = false;
        pb.seek(0.0);
    }
    if keys.just_pressed(KeyCode::End) {
        pb.playing = false;
        let end = pb.last_tick();
        pb.seek(end);
    }
    if keys.just_pressed(KeyCode::KeyC) || btn(GamepadButton::West) {
        pb.cam = if pb.free_cam() { ReplayCam::Player } else { ReplayCam::Free };
    }
    if keys.just_pressed(KeyCode::KeyV) {
        pb.cam = pb.cam.next_compare();
    }
    if keys.just_pressed(KeyCode::KeyG)
        && let Some(g) = pb.ghost.as_mut()
    {
        g.visible = !g.visible;
    }
    if keys.just_pressed(KeyCode::KeyH) {
        pb.hide_panels = !pb.hide_panels;
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        pb.nudge_ghost(-1);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        pb.nudge_ghost(1);
    }
    if keys.just_pressed(KeyCode::KeyF) || btn(GamepadButton::RightThumb) {
        pb.orbit.ball = !pb.orbit.ball;
    }
    if keys.just_pressed(KeyCode::KeyB)
        && let Ok(mut c) = cam.single_mut()
    {
        c.ball_cam = !c.ball_cam;
    }

    // Single-tick steps, repeating while held.
    let dir = i64::from(keys.pressed(KeyCode::ArrowRight) || held(GamepadButton::DPadRight))
        - i64::from(keys.pressed(KeyCode::ArrowLeft) || held(GamepadButton::DPadLeft));
    let size = if shift { 10 } else { 1 };
    if dir == 0 {
        *repeat = Repeat::default();
    } else if dir != repeat.dir {
        *repeat = Repeat { dir, held: 0.0, next: REPEAT_DELAY_S };
        pb.step(dir * size);
    } else {
        repeat.held += dt;
        while repeat.held >= repeat.next {
            repeat.next += 1.0 / REPEAT_HZ;
            pb.step(dir * size);
        }
    }

    // L2 / R2: shuttle backward / forward at up to 1x.
    let shuttle = gp.map_or(0.0, |g| {
        let t = |b| deadzone(g.get(b).unwrap_or(0.0), STICK_DZ);
        t(GamepadButton::RightTrigger2) - t(GamepadButton::LeftTrigger2)
    });
    if shuttle != 0.0 {
        pb.playing = false;
        let pos = pb.pos + f64::from(shuttle * dt) * TICK_RATE;
        if shuttle > 0.0 {
            // Forward is continuous for the camera.
            pb.pos = pos.min(pb.last_tick());
        } else {
            pb.seek(pos);
        }
    }

    // Free orbit: mouse drag (not over the UI) and wheel; right stick and left stick.
    let over_ui = contexts.ctx_mut().is_ok_and(|c| c.is_pointer_over_area() || c.wants_pointer_input());
    let mut turn = Vec2::new(axis(GamepadAxis::RightStickX), axis(GamepadAxis::RightStickY)) * ORBIT_RATE * dt;
    let mut zoom = 1.0 + axis(GamepadAxis::LeftStickY) * -1.5 * dt;
    if !over_ui {
        if mouse.pressed(MouseButton::Left) || mouse.pressed(MouseButton::Right) {
            turn += Vec2::new(motion.delta.x, motion.delta.y) * 0.005;
        }
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        zoom *= 0.9f32.powf(lines);
    }
    *orbit = OrbitInput { turn, zoom };
}
