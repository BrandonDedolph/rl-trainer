//! M1a: drive a RocketSim car with a gamepad, rendered by stock RLViser.
//!
//! gilrs gamepad -> rocketsim-rs at a fixed 120 Hz -> UDP -> RLViser.
//! The UDP handling follows rocketsim-rs's `examples/rlviser_socket.rs` (MIT).
//!
//! Run from the repo root (needs ./collision_meshes), then start RLViser:
//!   cargo run --release --bin drive [config/controls.toml]

use std::io::{self, Write};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, Gamepad, GamepadId, Gilrs};
use rocketsim_rs::{
    cxx::UniquePtr,
    flat_ext::{PACKET_SIZE_BYTES, PacketCodec, RlviserMessage},
    sim::{Arena, CarConfig, Team},
};
use rl_trainer::{
    config::Config,
    input::{InputMap, Pad, PadAxis, PadButton, TickInput, rl_dodge_controls},
};

const TICK_RATE: f64 = 120.0;
const RLVISER_PORT: u16 = 45243;
const ROCKETSIM_PORT: u16 = 34254;
/// If we fall further behind than this (e.g. the process was suspended),
/// drop the backlog instead of fast-forwarding the sim.
const MAX_CATCH_UP: Duration = Duration::from_millis(100);

/// gilrs view of a gamepad for the shared input mapping.
struct GilrsPad<'a>(Gamepad<'a>);

impl Pad for GilrsPad<'_> {
    fn button(&self, b: PadButton) -> f32 {
        use PadButton as P;
        let b = match b {
            P::South => Button::South,
            P::East => Button::East,
            P::North => Button::North,
            P::West => Button::West,
            P::LeftTrigger => Button::LeftTrigger,
            P::LeftTrigger2 => Button::LeftTrigger2,
            P::RightTrigger => Button::RightTrigger,
            P::RightTrigger2 => Button::RightTrigger2,
            P::Select => Button::Select,
            P::Start => Button::Start,
            P::Mode => Button::Mode,
            P::LeftThumb => Button::LeftThumb,
            P::RightThumb => Button::RightThumb,
            P::DPadUp => Button::DPadUp,
            P::DPadDown => Button::DPadDown,
            P::DPadLeft => Button::DPadLeft,
            P::DPadRight => Button::DPadRight,
        };
        // Analog triggers report through button_data on gilrs.
        self.0.button_data(b).map_or(0.0, |d| d.value())
    }

    fn axis(&self, a: PadAxis) -> f32 {
        use PadAxis as P;
        self.0.value(match a {
            P::LeftStickX => Axis::LeftStickX,
            P::LeftStickY => Axis::LeftStickY,
            P::RightStickX => Axis::RightStickX,
            P::RightStickY => Axis::RightStickY,
            P::LeftZ => Axis::LeftZ,
            P::RightZ => Axis::RightZ,
        })
    }
}

struct Viser {
    socket: UdpSocket,
    addr: SocketAddr,
    codec: PacketCodec,
    header: [u8; PACKET_SIZE_BYTES],
    buf: Vec<u8>,
    paused: bool,
}

impl Viser {
    fn new() -> io::Result<Self> {
        let socket = UdpSocket::bind(("127.0.0.1", ROCKETSIM_PORT))?;
        socket.set_nonblocking(true)?;
        let mut v = Self {
            socket,
            addr: SocketAddr::from(([127, 0, 0, 1], RLVISER_PORT)),
            codec: PacketCodec::new(),
            header: [0; PACKET_SIZE_BYTES],
            buf: Vec::with_capacity(1024),
            paused: false,
        };
        v.send(RlviserMessage::Connection);
        Ok(v)
    }

    /// UDP to localhost; if RLViser isn't running yet the packet is just dropped.
    fn send(&mut self, msg: RlviserMessage) {
        let _ = self.socket.send_to(self.codec.encode(msg), self.addr);
    }

    /// Apply messages RLViser sends back: pause, and state-setting by dragging.
    fn poll(&mut self, arena: &mut UniquePtr<Arena>) {
        while self.socket.peek_from(&mut self.header).is_ok() {
            let len = PacketCodec::packet_len_from_header(self.header);
            self.buf.resize(len, 0);
            if self.socket.recv_from(&mut self.buf).is_err() {
                break;
            }
            let Ok(Some(msg)) = PacketCodec::decode_payload(&self.buf[PACKET_SIZE_BYTES..]) else {
                continue;
            };
            match msg {
                RlviserMessage::GameState(gs) => {
                    let _ = arena.pin_mut().set_game_state(&gs);
                }
                RlviserMessage::Connection => println!("\nRLViser connected"),
                RlviserMessage::Paused(p) => self.paused = p,
                // Keep the sim at real time; slow motion belongs to replay (brief §7).
                RlviserMessage::Speed(_) | RlviserMessage::Quit => {}
            }
        }
    }
}

fn pick_gamepad(gilrs: &Gilrs) -> Option<GamepadId> {
    gilrs
        .gamepads()
        .find(|(_, gp)| gp.is_connected() && !gp.name().contains("Motion"))
        .map(|(id, _)| id)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg_path = std::env::args().nth(1).unwrap_or_else(|| "config/controls.toml".into());
    let cfg = Config::load(&cfg_path)?;
    let input = InputMap::from_config(&cfg)?;

    let mut gilrs = Gilrs::new().map_err(|e| format!("gilrs: {e}"))?;
    for (id, gp) in gilrs.gamepads() {
        println!("gamepad {id}: {} ({:?})", gp.name(), gp.power_info());
    }
    let mut active = pick_gamepad(&gilrs);
    if active.is_none() {
        println!("no gamepad yet; waiting for one to connect");
    }

    rocketsim_rs::init(None, true);
    let mut arena = Arena::default_standard();
    let mut car_cfg = *CarConfig::octane();
    car_cfg.dodge_deadzone = cfg.controls.dodge_deadzone;
    let car_id = arena.pin_mut().add_car(Team::Blue, &car_cfg);
    arena.pin_mut().reset_to_random_kickoff(None);
    arena.pin_mut().set_goal_scored_callback(|arena, _, _| arena.reset_to_random_kickoff(None), 0);

    let mut viser = Viser::new()?;
    println!("simulating at {TICK_RATE} Hz; start RLViser now. Reset = {:?}. Ctrl-C to quit.", input.reset);

    let interval = Duration::from_secs_f64(1.0 / TICK_RATE);
    let mut next = Instant::now() + interval;
    let mut reset_was_down = false;
    let mut last_jump = false;
    let mut tick: u64 = 0;
    let mut last_report = Instant::now();
    let mut ticks_since_report = 0u32;
    let mut worst_late = Duration::ZERO;

    loop {
        // Input: drain events once per tick; the most recently used pad wins.
        while let Some(ev) = gilrs.next_event() {
            if !gilrs.gamepad(ev.id).name().contains("Motion") {
                active = Some(ev.id);
            }
        }
        let tick_input = match active.map(|id| gilrs.gamepad(id)) {
            Some(gp) if gp.is_connected() => {
                let gp = GilrsPad(gp);
                let reset_down = input.reset.pressed(&gp);
                if reset_down && !reset_was_down {
                    arena.pin_mut().reset_to_random_kickoff(None);
                }
                reset_was_down = reset_down;
                input.read(&gp)
            }
            _ => TickInput::default(),
        };
        // Apply RLViser's state changes first, so the dodge rules see the car
        // that is about to be stepped (as physcmp, which they were validated with).
        viser.poll(&mut arena);
        let car_now = arena.pin_mut().get_car(car_id);
        let controls =
            rl_dodge_controls(&tick_input, last_jump, car_now.is_on_ground, cfg.controls.dodge_deadzone);

        if !viser.paused {
            // Only stepped ticks count: a jump held through a pause is still a
            // fresh press on the first tick after it, for RocketSim too.
            last_jump = controls.jump;
            arena.pin_mut().set_car_controls(car_id, controls)?;
            arena.pin_mut().step(1);
            tick += 1;
            ticks_since_report += 1;
            viser.send(RlviserMessage::GameState(Box::new(arena.pin_mut().get_game_state())));
        }

        if last_report.elapsed() >= Duration::from_millis(500) {
            let car = arena.pin_mut().get_car(car_id);
            let hz = f64::from(ticks_since_report) / last_report.elapsed().as_secs_f64();
            print!(
                "\rtick {tick:>7} {hz:6.1} Hz late<= {:>4.1}ms | spd {:5.0} {} | thr {:+.2} str {:+.2} pit {:+.2} rol {:+.0} {}{}{}   ",
                worst_late.as_secs_f64() * 1000.0,
                (car.vel.x * car.vel.x + car.vel.y * car.vel.y + car.vel.z * car.vel.z).sqrt(),
                if car.is_on_ground { "ground" } else { "air   " },
                controls.throttle, controls.steer, controls.pitch, controls.roll,
                if controls.jump { "J" } else { "-" },
                if controls.boost { "B" } else { "-" },
                if controls.handbrake { "P" } else { "-" },
            );
            let _ = io::stdout().flush();
            last_report = Instant::now();
            ticks_since_report = 0;
            worst_late = Duration::ZERO;
        }

        // Fixed-rate pacing: sleep until ~1 ms before the deadline, then spin.
        let now = Instant::now();
        if now > next {
            worst_late = worst_late.max(now - next);
            if now - next > MAX_CATCH_UP {
                next = now;
            }
        } else {
            if next - now > Duration::from_millis(1) {
                std::thread::sleep(next - now - Duration::from_millis(1));
            }
            while Instant::now() < next {
                std::hint::spin_loop();
            }
        }
        next += interval;
    }
}
