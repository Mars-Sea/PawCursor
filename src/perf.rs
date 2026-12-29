//! Optional desktop trace. Replays replace only the sampled input, never
//! posting events to the OS. The normal build has no instrumentation.
use crate::{app::Options, platform::Signals, settings::Settings};
use glam::{DVec2, dvec2};
use std::{
    cell::RefCell,
    fs::File,
    io::{BufWriter, Write},
    time::Instant,
};

#[derive(Default)]
struct Frame {
    input: [bool; 3],
    start: f64,
    cat: f64,
    moved: f64,
    moves: u32,
    draws: [u32; 4],
    misses: u32,
    times: [u64; 10],
}

struct Trace {
    out: BufWriter<File>,
    scenario: String,
    origin: Instant,
    frame: Frame,
    last_scroll: u64,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub fn setup(options: &Options, settings: &mut Settings, origin: Instant) -> Result<(), String> {
    let Some(path) = std::env::var_os("PAW_TRACE") else { return Ok(()) };
    let scenario = std::env::var("PAW_SCENARIO").unwrap_or_else(|_| "live".into());
    if !matches!(
        scenario.as_str(),
        "live"
            | "intro"
            | "idle"
            | "move"
            | "fast"
            | "steps"
            | "click"
            | "drag"
            | "scroll"
            | "nest"
            | "hidden"
            | "toy"
            | "play"
            | "cycle"
    ) {
        return Err(format!("unknown PAW_SCENARIO: {scenario}"));
    }
    if options.seconds.is_none_or(|s| !s.is_finite()) || options.demo {
        return Err("PAW_TRACE requires finite --seconds without --demo".into());
    }
    if scenario != "live" {
        settings.replace = false;
        settings.sound = false;
        settings.yarn = matches!(scenario.as_str(), "toy" | "play");
        settings.swipe_to_nest = false;
    }
    let mut out = BufWriter::with_capacity(65536, File::create_new(path).map_err(|e| e.to_string())?);
    writeln!(out, "s,state,hz,distance,cat_s,moved_s,moves,cat,bed,toy,dot,miss,pointer_changed,held,scroll,pointer_ns,fullscreen_ns,senses_ns,bounds_ns,update_ns,menu_ns,figure_ns,draw_ns,move_ns,cursor_ns,tick_ns")
        .map_err(|e| e.to_string())?;
    TRACE
        .with_borrow_mut(|slot| *slot = Some(Trace { out, scenario, origin, frame: Frame::default(), last_scroll: 0 }));
    Ok(())
}

pub fn intro() -> bool {
    TRACE.with_borrow(|slot| slot.as_ref().is_some_and(|t| t.scenario == "intro"))
}

pub fn begin(now: Instant, shown: &mut bool, nest: &mut Option<bool>, yarn: &mut bool) {
    TRACE.with_borrow_mut(|slot| {
        let Some(t) = slot else { return };
        let start = now.duration_since(t.origin).as_secs_f64();
        let prev = t.frame.start;
        t.frame = Frame { start, ..Frame::default() };
        match t.scenario.as_str() {
            "hidden" if start >= 1.0 => *shown = false,
            "nest" if prev < 1.0 && start >= 1.0 => *nest = Some(true),
            "cycle" => {
                let phase = start % 60.0;
                let last = prev % 60.0;
                *shown = phase < 52.0;
                *yarn = (18.0..30.0).contains(&phase);
                if last < 31.0 && phase >= 31.0 {
                    *nest = Some(true);
                } else if last < 46.0 && phase >= 46.0 {
                    *nest = Some(false);
                }
            }
            _ => {}
        }
    });
}

pub fn replay(pointer: Option<DVec2>) -> Option<DVec2> {
    TRACE.with_borrow(|slot| {
        let Some(t) = slot else { return pointer };
        let s = t.frame.start;
        let center = dvec2(620., 460.);
        // Keep early window callbacks from synthesizing unbounded input.
        let sample = (s * 125.).floor() / 125.;
        let normal = || dvec2(230. * (sample * 1.3).sin(), 125. * (sample * 2.1).sin());
        Some(
            center
                + match t.scenario.as_str() {
                    "live" => return pointer,
                    "move" | "drag" => normal(),
                    "cycle" if s % 60. < 18. => normal(),
                    // Sweep through the ball after its initial bounce.
                    "play" if s > 2. => dvec2(230. * ((sample - 2.) * 3.).sin(), 10.),
                    "fast" => dvec2(360. * (sample * 6.2).sin(), 170. * (sample * 9.3).sin()),
                    "steps" => dvec2(if ((s / 1.37) as u32).is_multiple_of(2) { -150. } else { 150. }, 0.),
                    _ => DVec2::ZERO,
                },
        )
    })
}

pub fn signals(real: Signals) -> Signals {
    TRACE.with_borrow_mut(|slot| {
        let Some(t) = slot else { return real };
        let s = t.frame.start;
        let mut input = Signals::default();
        match t.scenario.as_str() {
            "live" => return real,
            "click" => input.buttons[0] = s % 0.32 < 0.085,
            "drag" => input.buttons[0] = s % 3. < 2.6,
            "scroll" => {
                let pulse = (s * 60.) as u64;
                if pulse != t.last_scroll {
                    input.scroll = if s % 2. < 1. { 14. } else { -14. };
                    t.last_scroll = pulse;
                }
            }
            _ => {}
        }
        input
    })
}

pub fn input(moved: bool, signals: Signals) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(t) = slot {
            t.frame.input = [moved, signals.buttons.contains(&true), signals.scroll != 0.0];
        }
    });
}

pub enum Part {
    Pointer,
    Fullscreen,
    Senses,
    Bounds,
    Update,
    Menu,
    Figure,
    Draw,
    Move,
    Cursor,
}

pub fn elapsed(index: Part, start: Instant) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(t) = slot {
            t.frame.times[index as usize] += start.elapsed().as_nanos() as u64;
        }
    });
}

pub fn moved(cat: bool) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(t) = slot {
            t.frame.moves += 1;
            if cat {
                t.frame.moved = t.origin.elapsed().as_secs_f64();
            }
        }
    });
}

pub fn draw(stage: usize, success: bool) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(t) = slot {
            if success {
                t.frame.draws[stage] += 1;
                if stage == 0 {
                    t.frame.cat = t.origin.elapsed().as_secs_f64();
                }
            } else {
                t.frame.misses += 1;
            }
        }
    });
}

pub fn end(state: &str, hz: f64, distance: f64) -> std::io::Result<()> {
    TRACE.with_borrow_mut(|slot| {
        let Some(t) = slot else { return Ok(()) };
        let f = &t.frame;
        let total = (t.origin.elapsed().as_secs_f64() - f.start) * 1e9;
        let [cat, bed, toy, dot] = f.draws;
        write!(
            t.out,
            "{:.6},{state},{hz:.2},{distance:.3},{:.6},{:.6},{},{cat},{bed},{toy},{dot},{}",
            f.start, f.cat, f.moved, f.moves, f.misses
        )?;
        for value in f.input {
            write!(t.out, ",{}", u8::from(value))?;
        }
        for ns in f.times {
            write!(t.out, ",{ns}")?;
        }
        writeln!(t.out, ",{total:.0}")
    })
}

pub fn finish() -> std::io::Result<()> {
    TRACE.with_borrow_mut(|slot| slot.take().map_or(Ok(()), |mut t| t.out.flush()))
}
