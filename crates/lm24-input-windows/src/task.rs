//! The thread that talks to the wheel.

use crate::dinput::*;
use crate::{State, WITHOUT_GAME};
use lm24_engine::input::{is_steering_wheel, EventFf, ForceFeedback, SteeringWheel};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Interval between readings of the wheel.
const READING: Duration = Duration::from_millis(4);
/// Interval between searches while no wheel is connected.
const SEARCH: Duration = Duration::from_secs(2);
/// Consecutive failed readings before the wheel counts as unplugged.
const GAPS: u32 = 50;

enum Order {
    Forces(bool),
    Spring(i32),
    Friction(i32),
    Vibration(i32, i32),
    Effects,
    Finish,
}

/// The wheel connected to the computer. Starts a thread that finds, reads and drives it; dropping
/// it stops the forces and closes the device.
pub struct SystemSteeringWheel {
    state: Arc<Mutex<State>>,
    orders: Sender<Order>,
    task: Option<JoinHandle<()>>,
}

impl SystemSteeringWheel {
    pub fn open() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (orders, receive) = channel();
        let its = state.clone();
        let task = std::thread::Builder::new()
            .name("steering wheel".into())
            .spawn(move || run(its, receive))
            .ok();
        SystemSteeringWheel { state, orders, task }
    }

    /// The current state.
    pub fn state(&self) -> State {
        self.state.lock().map(|e| e.clone()).unwrap_or_default()
    }

    /// Takes the motor and builds the effects (`true`, the `_key_initDI` at race start) or releases
    /// everything (`false`, `_key_exitDI`). Without the forces the wheel stays in shared mode: the
    /// game only reads it.
    pub fn forces(&mut self, on: bool) {
        let _ = self.orders.send(Order::Forces(on));
    }
}

impl ForceFeedback for SystemSteeringWheel {
    fn auto_centre_gain(&mut self, g: i32) {
        let _ = self.orders.send(Order::Spring(g));
    }
    fn road_grip(&mut self, v: i32) {
        let _ = self.orders.send(Order::Friction(v));
    }
    fn rough_ground(&mut self, magnitude: i32, period: i32) {
        let _ = self.orders.send(Order::Vibration(magnitude, period));
    }
    fn do_effects(&mut self) {
        let _ = self.orders.send(Order::Effects);
    }
}

impl Drop for SystemSteeringWheel {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Finish);
        if let Some(t) = self.task.take() {
            let _ = t.join();
        }
    }
}

/// The game's three effects, built on the device, and the DLL model that drives them.
struct Effects {
    spring: Option<Effect>,
    friction: Option<Effect>,
    vibration: Option<Effect>,
    model: SteeringWheel,
    /// A refusal by the device was already reported (it is reported only once).
    refuse_said: bool,
}

/// Logs the first command the device refuses.
fn check(said: &mut bool, name: &str, hr: i32) {
    if hr < 0 && !*said {
        *said = true;
        println!("steering wheel: the device refused {name} ({hr:#010x})");
    }
}

impl Effects {
    /// `FUN_10001300`: spring and friction start playing at once; the vibration waits for the first
    /// `ff_RoughGround`.
    fn mount(a: &Device) -> Self {
        let mut model = SteeringWheel::new(true);
        let cond = |positive, negative| Condition { offset: 0, positive, negative, saturation: [0; 2], dead: 0 };
        let open = |name: &str, e: Result<Effect, i32>| match e {
            Ok(e) => Some(e),
            Err(hr) => {
                println!("steering wheel: could not build the {name} effect ({hr:#010x})");
                None
            }
        };
        let spring = open("spring", a.effect(&GUID_SPRING, cond(model.spring[0], model.spring[1])));
        let friction = open("friction", a.effect(&GUID_FRICTION, cond(model.friction, 0)));
        let vibration = open(
            "vibration",
            a.effect(
                &GUID_SQUARE,
                Periodic {
                    magnitude: model.vibration[0] as u32,
                    offset: 0,
                    phase: 0,
                    period_us: model.vibration[1] as u32,
                },
            ),
        );
        let mut refuse_said = false;
        for e in [&spring, &friction].into_iter().flatten() {
            check(&mut refuse_said, "the start", e.play());
        }
        model.spring_ok = spring.is_some();
        model.friction_ok = friction.is_some();
        model.vibration_ok = vibration.is_some();
        Effects { spring, friction, vibration, model, refuse_said }
    }

    /// Carries the model's decisions to the device.
    fn leva(&mut self) {
        // The DLL writes the parameters before `Start`; the model records the start first.
        let mut start = false;
        let said = &mut self.refuse_said;
        for ev in std::mem::take(&mut self.model.events) {
            match (ev, &self.spring, &self.friction, &self.vibration) {
                (EventFf::Spring([p, n]), Some(e), _, _) => {
                    let c = Condition { offset: 0, positive: p, negative: n, saturation: [0; 2], dead: 0 };
                    check(said, "the spring", e.change(c));
                }
                (EventFf::Friction(v), _, Some(e), _) => {
                    let c = Condition { offset: 0, positive: v, negative: 0, saturation: [0; 2], dead: 0 };
                    check(said, "the friction", e.change(c));
                }
                (EventFf::Vibration(m, p), _, _, Some(e)) => {
                    let periodic = Periodic {
                        magnitude: m.clamp(0, 10_000) as u32,
                        offset: 0,
                        phase: 0,
                        period_us: p.max(0) as u32,
                    };
                    check(said, "the vibration", e.change(periodic));
                }
                (EventFf::StartVibration, ..) => start = true,
                (EventFf::StopVibration, _, _, Some(e)) => {
                    check(said, "the stop", e.to());
                }
                _ => {}
            }
        }
        if let (true, Some(e)) = (start, &self.vibration) {
            check(said, "the vibration start", e.play());
        }
    }
}

/// The open wheel. The effects must be dropped before the device (field order).
struct Open {
    effects: Option<Effects>,
    device: Device,
    gaps: u32,
    /// Exclusive mode was refused: it is requested again only the next time the forces are turned
    /// on.
    refused: bool,
}

fn run(state: Arc<Mutex<State>>, orders: Receiver<Order>) {
    let Some(window) = HiddenWindow::new() else {
        println!("steering wheel: no window for DirectInput");
        return;
    };
    let di = match DirectInput::new() {
        Ok(di) => di,
        Err(hr) => {
            println!("steering wheel: DirectInputCreateA failed ({hr:#010x})");
            return;
        }
    };
    let publish = |e: State| {
        if let Ok(mut g) = state.lock() {
            *g = e;
        }
    };
    let mut open: Option<Open> = None;
    let mut forces = false;
    let mut next_search = Instant::now();
    let mut last_step = Instant::now();
    let mut said_error = false;
    loop {
        // Handles the pending commands; with none, waits for one reading interval.
        let mut wait = READING;
        loop {
            let order = match orders.recv_timeout(wait) {
                Ok(o) => o,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            wait = Duration::ZERO;
            let effects = open.as_mut().and_then(|a| a.effects.as_mut());
            match (order, effects) {
                (Order::Finish, _) => return,
                (Order::Forces(v), _) => {
                    forces = v;
                    last_step = Instant::now();
                }
                (Order::Spring(g), Some(e)) => e.model.auto_centre_gain(g),
                (Order::Friction(v), Some(e)) => e.model.road_grip(v),
                (Order::Vibration(m, p), Some(e)) => e.model.rough_ground(m, p),
                (Order::Effects, Some(e)) => {
                    e.model.do_effects();
                    last_step = Instant::now();
                }
                _ => {}
            }
        }
        window.serve();

        let Some(a) = open.as_mut() else {
            if Instant::now() < next_search {
                continue;
            }
            next_search = Instant::now() + SEARCH;
            let found = di
                .devices()
                .into_iter()
                .find(|d| is_steering_wheel(Some(d.vendor), Some(&d.name)));
            if let Some(d) = found {
                match di.open(&d, &window) {
                    Ok(ap) => {
                        println!(
                            "steering wheel: {} ({:04x}:{:04x}), force feedback {}",
                            d.name,
                            d.vendor,
                            d.product,
                            if ap.has_engine() { "available" } else { "unavailable" }
                        );
                        publish(State {
                            name: Some(d.name),
                            reading: None,
                            has_force: ap.has_engine(),
                        });
                        said_error = false;
                        open = Some(Open { effects: None, device: ap, gaps: 0, refused: false });
                    }
                    Err((this_step, hr)) if !said_error => {
                        println!("steering wheel: {} did not open ({this_step}: {hr:#010x})", d.name);
                        said_error = true;
                    }
                    Err(_) => {}
                }
            }
            continue;
        };

        match a.device.read() {
            Ok(l) => {
                a.gaps = 0;
                if let Ok(mut g) = state.lock() {
                    g.reading = Some(l);
                }
            }
            Err(hr) => {
                a.gaps += 1;
                if a.gaps >= GAPS {
                    println!("steering wheel: unplugged ({hr:#010x})");
                    open = None;
                    publish(State::default());
                    continue;
                }
            }
        }

        if !forces {
            a.effects = None;
            if a.device.exclusive() {
                a.device.release_motor(&window);
                println!("steering wheel: motor released");
            }
            a.refused = false;
        } else if a.effects.is_none() && a.device.has_engine() && !a.refused {
            match a.device.take_motor(&window) {
                Ok(()) => {
                    println!("steering wheel: motor taken");
                    a.effects = Some(Effects::mount(&a.device));
                }
                Err(hr) => {
                    println!("steering wheel: another program holds the motor ({hr:#010x}); no forces");
                    a.refused = true;
                }
            }
        }
        if let Some(e) = a.effects.as_mut() {
            if e.model.active_vibration && last_step.elapsed() > WITHOUT_GAME {
                e.model.active_vibration = false;
                e.model.events.push(EventFf::StopVibration);
            }
            e.leva();
        }
    }
}
