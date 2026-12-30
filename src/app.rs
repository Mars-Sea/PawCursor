//! Ties the cat to its windows, the mouse and the clock.

use crate::{
    intro::{Intro, IntroCue},
    pets,
    platform::{self, Signals},
    settings::{self, FASTEST, LARGEST, SLOWEST, SMALLEST, Settings, size_from, speed_from},
    skill,
    tray::{Command, Tray},
    update::{self, UpdateEvent, Updater},
};
use cat_cursor::{
    cat::{Activity, Cat, Input, ScreenBounds},
    figure::{ANCHOR, Figure, HALF_SIZE},
    pet::{Cue, Pet},
    render::{Canvas, Drawn, Renderer, unmultiply},
    signals::{Shake, ShakeDetector},
};
use glam::{DVec2, Vec2, dvec2};
use std::{
    error::Error,
    fs, iter,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Position},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents},
    window::{CursorIcon, Window, WindowAttributes, WindowId, WindowLevel},
};

// Only the opt-in desktop tracer reads a clock here.
macro_rules! measured {
    ($index:ident, $work:expr) => {{
        #[cfg(feature = "perf")]
        let before = Instant::now();
        let result = $work;
        #[cfg(feature = "perf")]
        crate::perf::elapsed(crate::perf::Part::$index, before);
        result
    }};
}

/// Points a cat unit takes at a size of 100 % (matches the previous 60 % scale).
const UNIT: f64 = 0.9;
const DOT_HALF_SIZE: f32 = 7.0;
const NEST_HALF_SIZE: f32 = 72.0;
const TOY_HALF_SIZE: f32 = 48.0;
const TOY_ANCHOR: Vec2 = Vec2::new(48.0, 82.0);
const CURSOR_CHECK: Duration = Duration::from_millis(120);
/// Scale factor applied smoothly when the pointer hovers a popup/context menu.
const MENU_SCALE: f64 = 0.58;
/// How often to check whether the pointer is over a popup menu.
const MENU_CHECK: Duration = Duration::from_millis(16);
/// How often to check whether a fullscreen movie or game is active.
const FULLSCREEN_CHECK: Duration = Duration::from_millis(350);
/// How often to refresh the cached monitor layout for multi-monitor outer-edge detection.
const MONITOR_CHECK: Duration = Duration::from_millis(500);
/// Other topmost windows, such as tooltips, come up over the cat.
const ON_TOP_CHECK: Duration = Duration::from_millis(250);

/// What to do otherwise than the saved settings say, for this run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub follow: bool,
    pub size: Option<u32>,
    pub speed: Option<u32>,
    pub pet: Option<String>,
    /// Follow a made-up pointer, leaving the real one alone, and report how
    /// evenly the frames came.
    pub demo: bool,
    /// Quit by itself after so long.
    pub seconds: Option<f64>,
}

impl Options {
    pub fn from_args(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Options::default();
        let mut args = args;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--follow" => options.follow = true,
                "--demo" => options.demo = true,
                "--size" => {
                    let size = args.next().and_then(|s| size_from(s.trim_end_matches('%')));
                    let wanted = || format!("--size takes percents from {SMALLEST} to {LARGEST}");
                    options.size = Some(size.ok_or_else(wanted)?);
                }
                "--speed" => {
                    let speed = args.next().and_then(|s| speed_from(s.trim_end_matches('%')));
                    let wanted = || format!("--speed takes percents from {SLOWEST} to {FASTEST}");
                    options.speed = Some(speed.ok_or_else(wanted)?);
                }
                "--cat" => {
                    options.pet = Some(args.next().ok_or("--cat takes the name of a pet; --pets lists them")?);
                }
                "--seconds" => {
                    let seconds = args.next().and_then(|s| s.parse().ok()).filter(|s: &f64| *s > 0.0);
                    options.seconds = Some(seconds.ok_or("--seconds takes a number")?);
                }
                _ => {
                    return Err(format!("unknown option {arg}; --help lists the ones there are"));
                }
            }
        }
        Ok(options)
    }

    fn over(&self, saved: &Settings) -> Settings {
        Settings {
            size: self.size.unwrap_or(saved.size),
            speed: self.speed.unwrap_or(saved.speed),
            pet: self.pet.as_ref().unwrap_or(&saved.pet).clone(),
            replace: saved.replace && !self.follow && !self.demo,
            yarn: saved.yarn,
            sound: saved.sound,
            swipe_to_nest: saved.swipe_to_nest,
            hide_on_fullscreen: saved.hide_on_fullscreen,
            startup_animation: saved.startup_animation,
            nest_pos: saved.nest_pos,
        }
    }
}

/// A small window that lets the mouse through, and what is drawn in it.
struct Stage {
    window: Arc<Window>,
    canvas: Canvas,
    /// Half its side, in cat units.
    half: f32,
    shown: bool,
    /// Last outer desktop corner passed to `set_outer_position` so stationary frames
    /// never force redundant WindowServer relayouts over apps like Chrome.
    last_corner: Option<DVec2>,
}

impl Stage {
    fn create(target: &ActiveEventLoop, renderer: &mut Renderer, title: &str, half: f32) -> Result<Self, Box<dyn Error>> {
        Self::create_sized(target, renderer, title, half, 64)
    }

    fn create_sized(
        target: &ActiveEventLoop,
        renderer: &mut Renderer,
        title: &str,
        half: f32,
        initial_size: u32,
    ) -> Result<Self, Box<dyn Error>> {
        let window = Self::window(target, title)?;
        let canvas = Self::canvas_for(renderer, &window, initial_size, None)?;
        Ok(Stage { window, canvas, half, shown: false, last_corner: None })
    }

    fn canvas_for(
        renderer: &mut Renderer,
        window: &Arc<Window>,
        initial_size: u32,
        existing_surface: Option<wgpu::Surface<'static>>,
    ) -> Result<Canvas, Box<dyn Error>> {
        #[cfg(target_os = "linux")]
        if platform::needs_x11_present(renderer.backend())
            && let Some(presenter) = platform::x11_presenter(window)
        {
            drop(existing_surface);
            return Ok(renderer.offscreen_canvas(initial_size, presenter));
        }
        let surface = match existing_surface {
            Some(surface) => surface,
            None => renderer.surface(window.clone().into())?,
        };
        Ok(renderer.canvas(surface, initial_size)?)
    }

    fn window(target: &ActiveEventLoop, title: &str) -> Result<Arc<Window>, Box<dyn Error>> {
        let attributes = WindowAttributes::default()
            .with_title(title)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(PhysicalSize::new(64, 64));
        let window = target.create_window(platform::attributes(attributes))?;
        window.set_cursor_hittest(false)?;
        Ok(Arc::new(window))
    }

    fn side(&self, unit: f64) -> u32 {
        (f64::from(self.half) * 2.0 * unit * platform::pixels(&self.window)).ceil() as u32
    }

    /// Draws `figure` with its origin `at` on the desktop.
    fn draw(&mut self, renderer: &Renderer, figure: &Figure, at: DVec2, anchor: Vec2, unit: f64) -> Drawn {
        self.draw_scaled(renderer, figure, at, anchor, unit, unit)
    }

    /// Draws `figure` at `draw_unit` inside a window sized for `stage_unit`, so
    /// temporary visual scaling (such as shrinking over popup menus) never resizes
    /// the OS window or recreates the GPU swapchain.
    fn draw_scaled(
        &mut self,
        renderer: &Renderer,
        figure: &Figure,
        at: DVec2,
        anchor: Vec2,
        stage_unit: f64,
        draw_unit: f64,
    ) -> Drawn {
        let pixels = platform::pixels(&self.window);
        let side = self.side(stage_unit);
        if self.window.inner_size().width != side {
            let _ = self.window.request_inner_size(PhysicalSize::new(side, side));
        }
        renderer.resize(&mut self.canvas, side);
        // Windows sit on whole pixels; the figure makes up for the rest.
        let exact = (at - anchor.as_dvec2() * stage_unit) * pixels;
        let corner = exact.floor();
        let origin = (exact - corner).as_vec2() + anchor * (stage_unit * pixels) as f32;
        let next_corner = corner / pixels;
        let moved_window = self.last_corner != Some(next_corner);

        #[cfg(feature = "perf")]
        let before = Instant::now();
        let drawn = renderer.draw(&mut self.canvas, figure, origin, (draw_unit * pixels) as f32, || {
            if moved_window {
                Self::position(&self.window, next_corner, self.half);
            }
        });
        #[cfg(feature = "perf")]
        {
            crate::perf::elapsed(crate::perf::Part::Draw, before);
            let stage = match self.half {
                HALF_SIZE => 0,
                NEST_HALF_SIZE => 1,
                TOY_HALF_SIZE => 2,
                _ => 3,
            };
            crate::perf::draw(stage, drawn == Drawn::Yes);
        }
        if drawn == Drawn::Yes && moved_window {
            self.last_corner = Some(next_corner);
        }
        drawn
    }

    fn position(window: &Window, corner: DVec2, _half: f32) {
        measured!(Move, window.set_outer_position(desktop(corner)));
        #[cfg(feature = "perf")]
        crate::perf::moved(_half == HALF_SIZE);
    }

    fn move_to(&mut self, next_corner: DVec2) {
        if self.last_corner != Some(next_corner) {
            self.last_corner = Some(next_corner);
            Self::position(&self.window, next_corner, self.half);
        }
    }

    fn show(&mut self, shown: bool) {
        self.show_at(shown, false);
    }

    fn show_at(&mut self, shown: bool, below_cat: bool) {
        if self.shown != shown {
            self.shown = shown;
            if !shown {
                self.last_corner = None;
            }
            self.window.set_visible(shown);
            if shown {
                platform::show_overlay(&self.window, below_cat);
            }
        }
    }
}

fn desktop(at: DVec2) -> Position {
    if cfg!(target_os = "macos") {
        LogicalPosition::new(at.x, at.y).into()
    } else {
        PhysicalPosition::new(at.x as i32, at.y as i32).into()
    }
}

fn monitor_rect(m: &winit::monitor::MonitorHandle) -> (DVec2, DVec2) {
    if cfg!(target_os = "macos") {
        let sf = m.scale_factor();
        let pos = m.position().to_logical::<f64>(sf);
        let size = m.size().to_logical::<f64>(sf);
        (dvec2(pos.x, pos.y), dvec2(size.width, size.height))
    } else {
        let pos = m.position();
        let size = m.size();
        (dvec2(f64::from(pos.x), f64::from(pos.y)), dvec2(f64::from(size.width), f64::from(size.height)))
    }
}

fn all_monitor_rects(window: &Window) -> Vec<(DVec2, DVec2)> {
    let mut rects: Vec<_> = window.available_monitors().map(|m| monitor_rect(&m)).collect();
    if rects.is_empty()
        && let Some(m) = window.current_monitor().or_else(|| window.primary_monitor())
    {
        rects.push(monitor_rect(&m));
    }
    rects
}

/// Returns the active display's `(origin, size)` in desktop coordinates.
fn display_rect(window: &Window, pointer: DVec2) -> (DVec2, DVec2) {
    let chosen = window
        .available_monitors()
        .find(|m| {
            let (p, s) = monitor_rect(m);
            pointer.x >= p.x && pointer.x < p.x + s.x && pointer.y >= p.y && pointer.y < p.y + s.y
        })
        .or_else(|| window.current_monitor())
        .or_else(|| window.primary_monitor());
    chosen.map_or((dvec2(0.0, 0.0), dvec2(1440.0, 900.0)), |m| monitor_rect(&m))
}

/// Safe desktop bounds for placing/dragging the cat bed on a given display rect.
fn nest_drag_bounds(pos: DVec2, size: DVec2, unit: f64, scale: f64) -> (DVec2, DVec2) {
    let pad_x = 56.0 * unit;
    let min_y = 42.0 * unit + 28.0 * scale;
    let pad_bottom = 34.0 * unit + 16.0 * scale;
    let min = dvec2(pos.x + pad_x, pos.y + min_y);
    let max = dvec2(pos.x + size.x - pad_x, pos.y + size.y - pad_bottom);
    if max.x < min.x || max.y < min.y {
        let mid = pos + size * 0.5;
        (mid, mid)
    } else {
        (min, max)
    }
}

fn clamp_nest_to_rect(at: DVec2, pos: DVec2, size: DVec2, unit: f64, scale: f64) -> DVec2 {
    let (min, max) = nest_drag_bounds(pos, size, unit, scale);
    dvec2(at.x.clamp(min.x, max.x), at.y.clamp(min.y, max.y))
}

fn normalize_nest_pos(at: DVec2, pos: DVec2, size: DVec2, unit: f64, scale: f64) -> (u16, u16) {
    let (min, max) = nest_drag_bounds(pos, size, unit, scale);
    let span = max - min;
    let fx = if span.x > 1.0 { ((at.x - min.x) / span.x).clamp(0.0, 1.0) } else { 1.0 };
    let fy = if span.y > 1.0 { ((at.y - min.y) / span.y).clamp(0.0, 1.0) } else { 1.0 };
    ((fx * 1000.0).round() as u16, (fy * 1000.0).round() as u16)
}

fn rect_for_point(monitors: &[(DVec2, DVec2)], window: &Window, at: DVec2) -> (DVec2, DVec2) {
    monitors
        .iter()
        .copied()
        .find(|(p, s)| at.x >= p.x && at.x < p.x + s.x && at.y >= p.y && at.y < p.y + s.y)
        .unwrap_or_else(|| display_rect(window, at))
}

/// Finds the cat bed's resting position on the active display, honoring any custom
/// user-dragged position or falling back to the cozy bottom-right corner.
fn nest_position(
    monitors: &[(DVec2, DVec2)],
    window: &Window,
    pointer: DVec2,
    unit: f64,
    scale: f64,
    saved: Option<(u16, u16)>,
) -> DVec2 {
    let (pos, size) = rect_for_point(monitors, window, pointer);
    if let Some((px, py)) = saved {
        let (min, max) = nest_drag_bounds(pos, size, unit, scale);
        return dvec2(
            min.x + (max.x - min.x) * (f64::from(px.min(1000)) / 1000.0),
            min.y + (max.y - min.y) * (f64::from(py.min(1000)) / 1000.0),
        );
    }
    let right = pos.x + size.x;
    let bottom = pos.y + size.y;
    dvec2(right - 68.0 * unit, bottom - 38.0 * unit - 56.0 * scale)
}

/// Whether `pointer` hovers the draggable oval area of the cat bed (and sleeping pet).
fn pointer_over_nest(pointer: DVec2, nest_screen: DVec2, unit: f64) -> bool {
    let center = nest_screen - dvec2(0.0, 8.0 * unit);
    let rx = (56.0 * unit).max(1.0);
    let ry = (38.0 * unit).max(1.0);
    let dx = (pointer.x - center.x) / rx;
    let dy = (pointer.y - center.y) / ry;
    dx * dx + dy * dy <= 1.0
}

/// Playable bounds (in cat-unit screen coordinates) for the standalone interactive toy.
fn toy_bounds(window: &Window, pointer: DVec2, unit: f64, scale: f64) -> (Vec2, Vec2) {
    let (pos, size) = display_rect(window, pointer);
    let pad = 16.0 * scale;
    let bottom_pad = 54.0 * scale;
    let min = dvec2(pos.x + pad, pos.y + 30.0 * scale) / unit;
    let max = dvec2(pos.x + size.x - pad, pos.y + size.y - bottom_pad) / unit;
    (min.as_vec2(), max.as_vec2())
}

struct Scene {
    renderer: Renderer,
    cat_stage: Stage,
    /// Transient giant overlay stage used only during the startup intro so `cat_stage`
    /// stays at 1.0x and never suffers a window-resize texture stretch flash on handoff.
    intro_stage: Option<Stage>,
    /// Cozy bottom-right corner cat bed window (created lazily on first nest/trail draw).
    nest_stage: Option<Stage>,
    /// Standalone interactive toy ball window (created lazily when yarn ball spawns).
    toy_stage: Option<Stage>,
    /// None where the point is the system's cursor.
    dot_stage: Option<Stage>,
    tray: Tray,
    arrow: platform::Arrow,
    senses: platform::Senses,
    shakes: ShakeDetector,
    sounds: crate::sound::Sounds,
    cat: Cat,
    /// Active startup peek-and-walk intro choreography, cleared once finished.
    intro: Option<Intro>,
    /// Desktop units a point takes where the pointer is, and a cat unit.
    scale: f64,
    unit: f64,
    pointer: DVec2,
    /// Corner cat bed desktop position and appear/disappear progress (`0..1`).
    nest_screen: DVec2,
    nest_open: f32,
    nest_drawn: Option<(f32, u32, DVec2)>,
    /// Active drag state `(pointer_to_nest_offset, start_nest_screen)` while dragging the bed.
    nest_drag: Option<(DVec2, DVec2)>,
    /// Whether `nest_stage` currently intercepts cursor hits for dragging, and its grab cursor state.
    nest_hittest: bool,
    nest_grabbing: bool,
    /// Last rendered toy state `(pos, height, angle, opacity, side)` to skip idle redraws.
    toy_drawn: Option<(DVec2, f32, f32, f32, u32)>,
    toy_below_cat: bool,
    /// The side the dot was last drawn with.
    dot_drawn: Option<u32>,
    dot_wanted: bool,
    over_menu: bool,
    menu_scale: f64,
    menu_checked: Instant,
    last_buttons: [bool; 3],
    cursor_checked: Instant,
    on_top_checked: Instant,
    monitors: Vec<(DVec2, DVec2)>,
    monitors_checked: Instant,
    drawn: Instant,
    refresh: f64,
}

pub struct App {
    options: Options,
    /// As they are now, and as they will be the next time.
    settings: Settings,
    saved: Settings,
    /// The one on screen, which is another than the settings say if that is broken.
    pet: Pet,
    pets: pets::Watch,
    updater: Updater,
    shown: bool,
    fullscreen_paused: bool,
    fullscreen_checked: Instant,
    started: Instant,
    ticked: Instant,
    scene: Option<Scene>,
    gaps: Vec<f64>,
    failure: Option<Box<dyn Error>>,
}

impl App {
    pub fn new(options: Options) -> Result<Self, String> {
        let now = Instant::now();
        let interactive = !options.demo && options.seconds.is_none();
        if interactive {
            update::cleanup_old_binary();
            platform::sync_autostart();
        }
        let saved = Settings::load();
        let settings = options.over(&saved);
        #[cfg(feature = "perf")]
        let settings = {
            let mut settings = settings;
            crate::perf::setup(&options, &mut settings, now)?;
            settings
        };
        let pet = match pets::open(&settings.pet) {
            Err(e) if options.pet.is_some() => return Err(e),
            Err(_) => pets::open(settings::PET)?,
            Ok(pet) => pet,
        };
        Ok(App {
            options,
            settings,
            saved,
            pet,
            pets: pets::Watch::new(pets::folder()),
            updater: Updater::new(interactive),
            shown: true,
            fullscreen_paused: false,
            fullscreen_checked: now - FULLSCREEN_CHECK,
            started: now,
            ticked: now,
            scene: None,
            gaps: vec![],
            failure: None,
        })
    }

    /// Reports on the run, once it is over.
    pub fn finish(mut self) -> Result<(), Box<dyn Error>> {
        self.scene = None;
        if let Some(failure) = self.failure.take() {
            return Err(failure);
        }
        #[cfg(feature = "perf")]
        crate::perf::finish()?;
        if self.options.demo && !self.gaps.is_empty() {
            self.gaps.sort_by(f64::total_cmp);
            let at = |share: f64| self.gaps[((self.gaps.len() - 1) as f64 * share) as usize] * 1000.0;
            println!(
                "{} frames while moving; ms between them: median {:.2}, 99 % within {:.2}, longest {:.2}",
                self.gaps.len(),
                at(0.5),
                at(0.99),
                at(1.0)
            );
        }
        Ok(())
    }

    fn start(&mut self, target: &ActiveEventLoop) -> Result<Scene, Box<dyn Error>> {
        // The platform asks for just what it needs of them.
        target.listen_device_events(DeviceEvents::Never);
        let cat_window = Stage::window(target, "PawCursor")?;
        let (mut renderer, surface) =
            Renderer::new_with_display(Some(Box::new(cat_window.clone())), Some(cat_window.clone().into()))?;
        let canvas = Stage::canvas_for(&mut renderer, &cat_window, 64, surface)?;
        let cat_stage = Stage { window: cat_window, canvas, half: HALF_SIZE, shown: false, last_corner: None };
        let dot_stage = if platform::POINT_IS_CURSOR {
            None
        } else {
            Some(Stage::create_sized(target, &mut renderer, "PawCursor Point", DOT_HALF_SIZE, 32)?)
        };

        let tray = Tray::new(&mut renderer, &self.settings, self.pets.entries(), &self.pet)?;
        let pointer = self.pointer();
        #[cfg(feature = "perf")]
        let pointer = crate::perf::replay(pointer);
        let pointer = pointer.unwrap_or(dvec2(400.0, 400.0));
        let scale = platform::scale_at(pointer);
        let unit = scale * self.unit();
        let monitors = all_monitor_rects(&cat_stage.window);
        let nest_screen =
            nest_position(&monitors, &cat_stage.window, pointer, unit, scale, self.settings.nest_pos);
        let refresh = cat_stage
            .window
            .current_monitor()
            .or_else(|| target.primary_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
            .map_or(60.0, |r| f64::from(r) / 1000.0);
        let mut cat = Cat::new((pointer / unit).as_vec2());
        cat.set_manner(self.pet.manner.clone());
        cat.set_follow_speed(self.settings.speed);
        let play_intro = self.settings.startup_animation && !self.options.demo && self.options.seconds.is_none();
        #[cfg(feature = "perf")]
        let play_intro = play_intro || crate::perf::intro();
        let intro = play_intro.then(|| {
            let (disp_origin, disp_size) = display_rect(&cat_stage.window, pointer);
            let pixels = platform::pixels(&cat_stage.window);
            Intro::new(disp_origin, disp_size, scale, unit, pixels, NEST_HALF_SIZE)
        });
        let intro_stage = if intro.is_some() {
            Some(Stage::create(target, &mut renderer, "PawCursor Intro", HALF_SIZE)?)
        } else {
            None
        };
        let now = Instant::now();
        Ok(Scene {
            renderer,
            cat_stage,
            intro_stage,
            nest_stage: None,
            toy_stage: None,
            dot_stage,
            tray,
            arrow: platform::Arrow::default(),
            senses: platform::Senses::new(),
            shakes: ShakeDetector::default(),
            sounds: Default::default(),
            cat,
            intro,
            scale,
            unit,
            pointer,
            nest_screen,
            nest_open: 0.0,
            nest_drawn: None,
            nest_drag: None,
            nest_hittest: false,
            nest_grabbing: false,
            toy_drawn: None,
            toy_below_cat: false,
            dot_drawn: None,
            dot_wanted: false,
            over_menu: false,
            menu_scale: 1.0,
            menu_checked: now - MENU_CHECK,
            last_buttons: [false; 3],
            cursor_checked: now - CURSOR_CHECK,
            on_top_checked: now,
            monitors,
            monitors_checked: now,
            drawn: now - Duration::from_secs(1),
            refresh,
        })
    }

    fn unit(&self) -> f64 {
        UNIT * f64::from(self.settings.size) / 100.0
    }

    /// Changes a setting, now and for the next time.
    fn set(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.settings);
        change(&mut self.saved);
        // Nothing is lost but the choice, and nobody would see a message.
        let _ = self.saved.save();
    }

    /// Shows the pet called `id`, or goes on with the one there is if that
    /// cannot be read.
    fn wear(&mut self, id: &str) {
        let Some(scene) = &mut self.scene else { return };
        let Ok(pet) = pets::open(id) else { return };
        scene.cat.set_manner(pet.manner.clone());
        scene.sounds = Default::default();
        // The old icon does until the next start.
        let _ = scene.tray.set_pet(&mut scene.renderer, &pet);
        self.pet = pet;
        scene.nest_drawn = None;
        scene.toy_drawn = None;
        scene.drawn = self.started;
    }

    /// Takes in what somebody did to the pets folder.
    fn look_at_pets(&mut self, now: Instant) {
        let Some(change) = self.pets.look(now) else { return };
        if let Some(scene) = &mut self.scene {
            // The old menu does until the next start.
            let _ = scene.tray.set_pets(change.entries, &self.settings.pet, &self.pet.name);
        }
        if change.changed.contains(&self.settings.pet) {
            self.wear(&self.settings.pet.clone());
        }
    }

    fn pointer(&self) -> Option<DVec2> {
        if !self.options.demo {
            return platform::pointer();
        }
        let t = self.started.elapsed().as_secs_f64().min(9.0);
        let unit = platform::scale_at(dvec2(600.0, 450.0));
        Some(dvec2(620.0 + 330.0 * (t * 1.3).sin(), 460.0 + 210.0 * (t * 2.1).sin()) * unit)
    }

    /// Returns when to come back, or None to quit.
    fn tick(&mut self, target: &ActiveEventLoop) -> Option<Instant> {
        let now = Instant::now();
        if self.options.seconds.is_some_and(|s| (now - self.started).as_secs_f64() > s) {
            return None;
        }
        let mut nest_command = None;
        #[cfg(feature = "perf")]
        crate::perf::begin(now, &mut self.shown, &mut nest_command, &mut self.settings.yarn);
        let pointer = measured!(Pointer, self.pointer());
        #[cfg(feature = "perf")]
        let pointer = crate::perf::replay(pointer);
        let dt = (now - self.ticked).as_secs_f32();
        self.ticked = now;
        if let Some(event) = self.updater.poll(now) {
            match event {
                UpdateEvent::Label { text, enabled, tooltip } => {
                    self.scene.as_ref()?.tray.set_update_status(&text, enabled, &tooltip);
                }
                UpdateEvent::Restart => return None,
            }
        }
        while let Some(command) = self.scene.as_ref()?.tray.next() {
            match command {
                Command::Show(shown) => self.shown = shown,
                Command::Replace(replace) => self.set(|s| s.replace = replace),
                Command::Yarn(on) => self.set(|s| s.yarn = on),
                Command::Sound(on) => self.set(|s| s.sound = on),
                Command::Swipe(on) => self.set(|s| s.swipe_to_nest = on),
                Command::HideOnFullscreen(on) => {
                    self.set(|s| s.hide_on_fullscreen = on);
                    if !on {
                        self.fullscreen_paused = false;
                    }
                }
                Command::StartupAnimation(on) => self.set(|s| s.startup_animation = on),
                Command::Autostart(on) => {
                    let _ = platform::set_autostart(on);
                    self.scene.as_ref()?.tray.set_autostart(platform::autostart_enabled());
                }
                Command::Update => {
                    if let Some(event) = self.updater.on_click() {
                        match event {
                            UpdateEvent::Label { text, enabled, tooltip } => {
                                self.scene.as_ref()?.tray.set_update_status(&text, enabled, &tooltip);
                            }
                            UpdateEvent::Restart => return None,
                        }
                    }
                }
                Command::Nest(rest) => nest_command = Some(rest),
                Command::Size(size) => self.set(|s| s.size = size),
                Command::Speed(speed) => {
                    self.set(|s| s.speed = speed);
                    if let Some(scene) = &mut self.scene {
                        scene.cat.set_follow_speed(speed);
                    }
                }
                Command::Pet(pet) => {
                    self.set(|s| s.pet = pet.clone());
                    self.wear(&pet);
                }
                Command::PetsFolder => {
                    if let Some(folder) = pets::folder().filter(|f| fs::create_dir_all(f).is_ok()) {
                        platform::open_folder(folder);
                    }
                }
                Command::CopySkill => platform::copy(&skill::text()),
                Command::ExportSkill => {
                    let folder = settings::folder().map(|folder| folder.join("skill"));
                    if let Some(folder) = folder.filter(|folder| skill::install(folder).is_ok()) {
                        platform::open_folder(folder);
                    }
                }
                Command::Quit => return None,
            }
        }
        self.look_at_pets(now);
        let size = self.unit();
        let scene = self.scene.as_mut()?;

        if !self.shown || !self.settings.hide_on_fullscreen || self.options.demo {
            self.fullscreen_paused = false;
        } else if now - self.fullscreen_checked >= FULLSCREEN_CHECK {
            self.fullscreen_checked = now;
            let probe = pointer.unwrap_or(scene.pointer);
            let was_paused = self.fullscreen_paused;
            self.fullscreen_paused = measured!(Fullscreen, platform::is_fullscreen(probe));
            if was_paused && !self.fullscreen_paused {
                scene.cursor_checked = now - CURSOR_CHECK;
            }
        }

        if !self.shown || self.fullscreen_paused {
            if scene.intro.take().is_some() {
                scene.intro_stage = None;
                scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
            }
            scene.sounds.stop();
            scene.arrow.show();
            scene.cat_stage.show(false);
            scene.set_nest_interactive(false, false);
            scene.nest_drag = None;
            if let Some(nest_stage) = &mut scene.nest_stage {
                nest_stage.show(false);
            }
            scene.nest_drawn = None;
            if let Some(toy_stage) = &mut scene.toy_stage {
                toy_stage.show(false);
            }
            scene.toy_drawn = None;
            scene.over_menu = false;
            scene.menu_scale = 1.0;
            if let Some(stage) = &mut scene.dot_stage {
                stage.show(false);
            }
            return Some(now + Duration::from_millis(120));
        }

        if scene.intro.is_some() {
            if let Some(pointer) = pointer {
                scene.scale = platform::scale_at(pointer);
                scene.pointer = pointer;
            }
            let signals = measured!(Senses, scene.senses.read());
            #[cfg(feature = "perf")]
            let signals = crate::perf::signals(signals);
            let interrupted = nest_command.is_some()
                || scene.intro.as_ref().is_some_and(Intro::can_interrupt) && signals.buttons.contains(&true);
            if interrupted {
                scene.intro = None;
                scene.intro_stage = None;
                if let Some(nest_stage) = &mut scene.nest_stage
                    && nest_stage.shown
                {
                    let empty = Figure::default();
                    let _ = nest_stage.draw(
                        &scene.renderer,
                        &empty,
                        scene.nest_screen,
                        Vec2::splat(NEST_HALF_SIZE),
                        scene.unit,
                    );
                    nest_stage.show(false);
                }
                scene.nest_drawn = None;
                scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
                scene.cursor_checked = now - CURSOR_CHECK;
                scene.drawn = now - Duration::from_secs(1);
            } else if let Some(intro) = scene.intro.as_mut() {
                let frame = intro.step(dt, scene.pointer);
                if let Some(cue) = frame.cue {
                    let sound_cue = match cue {
                        IntroCue::Land => Cue::Pat,
                        IntroCue::Meow => Cue::Meow,
                    };
                    scene.sounds.play_cue(sound_cue, self.settings.sound && !self.options.demo);
                }
                scene.cat.step_intro(dt, frame.pose);
                scene.arrow.show();
                if let Some(stage) = &mut scene.dot_stage {
                    stage.show(false);
                }

                // Draw landing ripple + fading perspective paw prints strictly below the pet.
                if let Some(trail) = &frame.trail {
                    if scene.nest_stage.is_none() {
                        scene.nest_stage = Stage::create(target, &mut scene.renderer, "PawCursor Bed", NEST_HALF_SIZE).ok();
                    }
                    if let Some(nest_stage) = &mut scene.nest_stage {
                        let anchor = Vec2::splat(NEST_HALF_SIZE);
                        let pixels = platform::pixels(&nest_stage.window);
                        let exact = (frame.trail_center - anchor.as_dvec2() * frame.trail_unit) * pixels;
                        nest_stage.move_to(exact.floor() / pixels);
                        let just_shown = !nest_stage.shown;
                        nest_stage.show_at(true, true);
                        if just_shown
                            && let Some(stage) = &scene.intro_stage
                            && stage.shown
                        {
                            platform::show_overlay(&stage.window, false);
                        }
                        let trail_fig = Figure::intro_trail(trail);
                        let _ = nest_stage.draw(
                            &scene.renderer,
                            &trail_fig,
                            frame.trail_center,
                            anchor,
                            frame.trail_unit,
                        );
                    }
                } else if let Some(nest_stage) = &mut scene.nest_stage
                    && nest_stage.shown
                {
                    let empty = Figure::default();
                    let _ = nest_stage.draw(
                        &scene.renderer,
                        &empty,
                        frame.trail_center,
                        Vec2::splat(NEST_HALF_SIZE),
                        frame.trail_unit,
                    );
                    nest_stage.show(false);
                }

                if frame.done {
                    if let Some(nest_stage) = &mut scene.nest_stage
                        && nest_stage.shown
                    {
                        let empty = Figure::default();
                        let _ = nest_stage.draw(
                            &scene.renderer,
                            &empty,
                            frame.trail_center,
                            Vec2::splat(NEST_HALF_SIZE),
                            frame.trail_unit,
                        );
                        nest_stage.show(false);
                    }
                    scene.intro = None;
                    scene.nest_drawn = None;
                    scene.cat.finish_intro((scene.pointer / scene.unit).as_vec2());
                    // Render & reveal the normal 1.0x `cat_stage` first, then drop the giant
                    // `intro_stage` so the handoff is seamless with zero resize stretch flash.
                    let at = scene.cat.screen().as_dvec2() * scene.unit;
                    let pixels = platform::pixels(&scene.cat_stage.window);
                    let corner = at - ANCHOR.as_dvec2() * scene.unit;
                    scene.cat_stage.move_to((corner * pixels).floor() / pixels);
                    scene.cat_stage.show(true);
                    let figure = measured!(Figure, self.pet.figure(&scene.cat));
                    let _ = scene.cat_stage.draw(&scene.renderer, &figure, at, ANCHOR, scene.unit);
                    scene.intro_stage = None;
                    scene.cursor_checked = now - CURSOR_CHECK;
                    scene.drawn = now;
                } else if let Some(intro_stage) = &mut scene.intro_stage {
                    if !intro_stage.shown {
                        let pixels = platform::pixels(&intro_stage.window);
                        let corner = frame.screen_at - ANCHOR.as_dvec2() * frame.stage_unit;
                        intro_stage.move_to((corner * pixels).floor() / pixels);
                        intro_stage.show(true);
                    }
                    let figure = measured!(Figure, self.pet.figure(&scene.cat));
                    let _ = intro_stage.draw_scaled(
                        &scene.renderer,
                        &figure,
                        frame.screen_at,
                        ANCHOR,
                        frame.stage_unit,
                        frame.draw_unit,
                    );
                }
                return Some(now + Duration::from_secs_f64(1.0 / scene.refresh.min(60.0)));
            }
        }

        let prev_pointer = scene.pointer;
        if let Some(pointer) = pointer {
            scene.pointer = pointer;
        }
        let pointer_moved = scene.pointer != prev_pointer;
        let pointer_scale = platform::scale_at(scene.pointer);
        // While resting in its cat bed, keep scale anchored to the bed's monitor so
        // crossing mixed-DPI displays with the mouse never resizes or shifts the sleeping pet.
        scene.scale = if scene.cat.is_resting_in_nest() {
            platform::scale_at(scene.nest_screen)
        } else {
            pointer_scale
        };
        let unit = scene.scale * size;
        if unit != scene.unit {
            scene.cat.rescale((scene.unit / unit) as f32);
            scene.unit = unit;
            if scene.cat.is_resting_in_nest() {
                let (pos, size) = rect_for_point(&scene.monitors, &scene.cat_stage.window, scene.nest_screen);
                scene.nest_screen = clamp_nest_to_rect(scene.nest_screen, pos, size, scene.unit, scene.scale);
                scene.cat.drag_nest_screen((scene.nest_screen / scene.unit).as_vec2());
                scene.nest_drawn = None;
            }
        }
        let signals = if self.options.demo {
            Signals::default()
        } else {
            let signals = measured!(Senses, scene.senses.read());
            // Drain scroll, click and volume events accumulated while hidden.
            if scene.cat_stage.shown { signals } else { Signals::default() }
        };
        #[cfg(feature = "perf")]
        let signals = crate::perf::signals(signals);
        #[cfg(feature = "perf")]
        crate::perf::input(pointer_moved, signals);
        let shake = if self.options.demo || signals.buttons.contains(&true) {
            // A drag can change direction many times without being a shake.
            scene.shakes = ShakeDetector::default();
            None
        } else {
            scene.shakes.detect(
                scene.pointer / pointer_scale,
                (now - self.started).as_secs_f64(),
                self.settings.swipe_to_nest,
            )
        };

        if now - scene.monitors_checked >= MONITOR_CHECK
            || !scene.monitors.iter().any(|(p, s)| {
                scene.pointer.x >= p.x
                    && scene.pointer.x < p.x + s.x
                    && scene.pointer.y >= p.y
                    && scene.pointer.y < p.y + s.y
            })
        {
            scene.monitors_checked = now;
            scene.monitors = all_monitor_rects(&scene.cat_stage.window);
        }

        // Nest rest is explicit. Ordinary desktop clicks must never end it.
        if let Some(rest) = scene.cat.nest_request(nest_command, shake) {
            if rest {
                scene.nest_screen = nest_position(
                    &scene.monitors,
                    &scene.cat_stage.window,
                    scene.pointer,
                    scene.unit,
                    scene.scale,
                    self.settings.nest_pos,
                );
                scene.cat.go_to_nest((scene.nest_screen / scene.unit).as_vec2());
                scene.nest_drawn = None;
                scene.nest_drag = None;
                scene.tray.set_resting(true);
                scene.cursor_checked = now - CURSOR_CHECK;
            } else {
                scene.cat.wake_from_nest();
                scene.nest_drag = None;
                scene.set_nest_interactive(false, false);
                scene.tray.set_resting(false);
                scene.cursor_checked = now - CURSOR_CHECK;
            }
        }

        // Allow freely dragging the cat bed anywhere on screen while resting in nest.
        let mut save_nest_pos = None;
        if !self.options.demo && scene.cat.is_resting_in_nest() && scene.nest_open > 0.5 {
            let left_now = signals.buttons[0];
            let left_just_pressed = left_now && !scene.last_buttons[0];
            let over_bed = pointer_over_nest(scene.pointer, scene.nest_screen, scene.unit);
            if left_just_pressed && over_bed {
                scene.nest_drag = Some((scene.nest_screen - scene.pointer, scene.nest_screen));
            }
            if let Some((offset, start_pos)) = scene.nest_drag {
                if left_now {
                    let desired = scene.pointer + offset;
                    let (pos, size) = rect_for_point(&scene.monitors, &scene.cat_stage.window, scene.pointer);
                    let clamped = clamp_nest_to_rect(desired, pos, size, scene.unit, scene.scale);
                    if clamped != scene.nest_screen {
                        scene.nest_screen = clamped;
                        scene.cat.drag_nest_screen((clamped / scene.unit).as_vec2());
                    }
                    scene.set_nest_interactive(true, true);
                } else {
                    scene.nest_drag = None;
                    if scene.nest_screen.distance(start_pos) >= 2.0 {
                        let (pos, size) = rect_for_point(&scene.monitors, &scene.cat_stage.window, scene.nest_screen);
                        save_nest_pos =
                            Some(normalize_nest_pos(scene.nest_screen, pos, size, scene.unit, scene.scale));
                    }
                    scene.set_nest_interactive(over_bed, false);
                }
            } else {
                scene.set_nest_interactive(over_bed, false);
            }
        } else {
            scene.nest_drag = None;
            scene.set_nest_interactive(false, false);
        }

        let input = Input {
            pointer: (scene.pointer / scene.unit).as_vec2(),
            buttons: signals.buttons,
            scroll: signals.scroll,
            loading: signals.loading,
            volume: signals.volume,
            shake: shake.filter(|&s| s != Shake::Nest),
        };
        if let Some(screen_bounds) = ScreenBounds::from_monitors(&scene.monitors, scene.pointer, scene.unit) {
            scene.cat.set_screen_bounds(screen_bounds);
        }
        scene.cat.yarn_enabled = self.settings.yarn;
        // Only yarn uses these bounds. Refresh before its very first update,
        // including when enabled after changing display or scale.
        if scene.cat.yarn_enabled {
            let (bounds_min, bounds_max) =
                measured!(Bounds, toy_bounds(&scene.cat_stage.window, scene.pointer, scene.unit, scene.scale));
            scene.cat.set_bounds(bounds_min, bounds_max);
        }
        measured!(Update, scene.cat.update(dt, input));
        scene.sounds.update(&scene.cat, dt, input.volume.is_some(), self.settings.sound && !self.options.demo);

        // Animate the corner cat bed smoothly on appear/disappear; redraw 0 frames/s once settled!
        scene.nest_open = scene.cat.advance_nest_open(scene.nest_open, dt);
        let mut nest_pending = false;
        if scene.nest_open > 0.005 {
            if scene.nest_stage.is_none() {
                scene.nest_stage = Stage::create(target, &mut scene.renderer, "PawCursor Bed", NEST_HALF_SIZE).ok();
            }
            if let Some(nest_stage) = &mut scene.nest_stage {
                // Make the window visible BEFORE acquiring the Metal swapchain texture:
                // on macOS a previously hidden window reports `Occluded` until un-hidden!
                let anchor = Vec2::splat(NEST_HALF_SIZE);
                let pixels = platform::pixels(&nest_stage.window);
                let exact = (scene.nest_screen - anchor.as_dvec2() * scene.unit) * pixels;
                nest_stage.move_to(exact.floor() / pixels);
                let just_shown = !nest_stage.shown;
                nest_stage.show_at(true, true);
                if just_shown && scene.cat_stage.shown {
                    // Keep cat strictly above the freshly shown bed on Windows as well.
                    platform::show_overlay(&scene.cat_stage.window, false);
                }
                let nest_side = nest_stage.side(scene.unit);
                let needs_draw = scene.nest_drawn.is_none_or(|(open, side, pos)| {
                    (open - scene.nest_open).abs() > 0.004 || side != nest_side || pos != scene.nest_screen
                });
                if needs_draw {
                    let bed = self.pet.nest_figure(scene.nest_open);
                    if nest_stage.draw(&scene.renderer, &bed, scene.nest_screen, anchor, scene.unit) == Drawn::Yes {
                        scene.nest_drawn = Some((scene.nest_open, nest_side, scene.nest_screen));
                    } else {
                        nest_pending = true;
                    }
                }
            }
        } else {
            if let Some(nest_stage) = &mut scene.nest_stage {
                if nest_stage.shown {
                    // Clear surface to transparent before hiding so re-showing never flashes a stale frame.
                    let empty = Figure::default();
                    let anchor = Vec2::splat(NEST_HALF_SIZE);
                    let _ = nest_stage.draw(&scene.renderer, &empty, scene.nest_screen, anchor, scene.unit);
                }
                nest_stage.show(false);
            }
            scene.nest_drawn = None;
        }

        // Render the independent interactive toy ball in its own lightweight window.
        let mut toy_pending = false;
        if let Some(yarn) = scene.cat.yarn.filter(|y| y.opacity > 0.01) {
            if scene.toy_stage.is_none() {
                scene.toy_stage = Stage::create(target, &mut scene.renderer, "PawCursor Toy", TOY_HALF_SIZE).ok();
            }
            if let Some(toy_stage) = &mut scene.toy_stage {
                let toy_screen = yarn.pos.as_dvec2() * scene.unit;
                let below_cat = yarn.pos.y < scene.cat.screen().y;
                let pixels = platform::pixels(&toy_stage.window);
                let exact = (toy_screen - TOY_ANCHOR.as_dvec2() * scene.unit) * pixels;
                toy_stage.move_to(exact.floor() / pixels);
                let just_shown = !toy_stage.shown;
                toy_stage.show_at(true, below_cat);
                if just_shown || scene.toy_below_cat != below_cat {
                    scene.toy_below_cat = below_cat;
                    if below_cat {
                        platform::keep_below_cat(&toy_stage.window);
                        if scene.cat_stage.shown {
                            platform::show_overlay(&scene.cat_stage.window, false);
                        }
                    } else {
                        platform::keep_on_top(&toy_stage.window);
                    }
                }
                let toy_side = toy_stage.side(scene.unit);
                let needs_draw = scene.toy_drawn.is_none_or(|(pos, h, ang, op, side)| {
                    pos.distance(toy_screen) > 0.25
                        || (h - yarn.height).abs() > 0.08
                        || (ang - yarn.angle).abs() > 0.008
                        || (op - yarn.opacity).abs() > 0.008
                        || side != toy_side
                });
                if needs_draw {
                    let fig = self.pet.toy_figure(yarn);
                    if toy_stage.draw(&scene.renderer, &fig, toy_screen, TOY_ANCHOR, scene.unit) == Drawn::Yes {
                        scene.toy_drawn = Some((toy_screen, yarn.height, yarn.angle, yarn.opacity, toy_side));
                    } else {
                        toy_pending = true;
                    }
                }
            }
        } else {
            if let Some(toy_stage) = &mut scene.toy_stage {
                if toy_stage.shown {
                    let empty = Figure::default();
                    let last_pos = scene.toy_drawn.map_or(scene.pointer, |(p, ..)| p);
                    let _ = toy_stage.draw(&scene.renderer, &empty, last_pos, TOY_ANCHOR, scene.unit);
                }
                toy_stage.show(false);
            }
            scene.toy_drawn = None;
        }

        let buttons_changed = signals.buttons != scene.last_buttons;
        scene.last_buttons = signals.buttons;
        let at_full = scene.cat.screen().as_dvec2() * scene.unit;
        let menu_radius = (f64::from(scene.cat.follow_distance()) * 2.2 + 24.0) * scene.unit;
        let can_shrink_for_menu = !self.options.demo
            && !scene.cat.is_resting_in_nest()
            && !scene.cat.is_busy_away()
            && at_full.distance(scene.pointer) <= menu_radius;
        if !can_shrink_for_menu {
            scene.over_menu = false;
        } else if buttons_changed || pointer_moved || now - scene.menu_checked >= MENU_CHECK {
            scene.menu_checked = now;
            scene.over_menu = measured!(Menu, platform::over_menu(scene.pointer));
        }
        let (menu_scale, menu_animating) = step_menu_scale(scene.menu_scale, scene.over_menu, dt);
        scene.menu_scale = menu_scale;

        // Cap the cat Metal overlay at 60 Hz so ProMotion 120 Hz web scrolling (e.g. Chrome)
        // never competes with 120 fps transparent WindowServer overlay commits.
        let nest_dragging = scene.nest_drag.is_some();
        let cat_fps = scene.refresh.min(60.0);
        let every = if menu_animating || nest_dragging {
            1.0 / cat_fps
        } else {
            match scene.cat.activity() {
                Activity::Moving | Activity::Settling => 1.0 / cat_fps,
                Activity::Idle => 1.0 / 30.0,
                Activity::Asleep => 1.0 / 12.0,
            }
        };
        let since = (now - scene.drawn).as_secs_f64();
        let fast_follow = pointer_moved && !scene.cat.is_resting_in_nest() && scene.cat.speed > 360.0;
        let at = if scene.cat.is_resting_in_nest() || scene.cat.is_busy_away() {
            at_full
        } else {
            scaled_cat_position(scene.pointer, at_full, scene.menu_scale, menu_radius)
        };
        let draw_unit = scene.unit * scene.menu_scale;
        let redraw = since >= every || !scene.cat_stage.shown;
        // On high-refresh displays, move the last rendered pose between
        // animation frames. Also position before showing an occluded surface.
        if !scene.cat_stage.shown || ((fast_follow || nest_dragging) && !redraw) {
            let pixels = platform::pixels(&scene.cat_stage.window);
            let corner = at - ANCHOR.as_dvec2() * scene.unit;
            scene.cat_stage.move_to((corner * pixels).floor() / pixels);
            scene.cat_stage.show(true);
        }
        if redraw {
            let figure = measured!(Figure, self.pet.figure(&scene.cat));
            let drawn = scene.cat_stage.draw_scaled(&scene.renderer, &figure, at, ANCHOR, scene.unit, draw_unit);
            if drawn == Drawn::Yes {
                if scene.cat.activity() == Activity::Moving && since < 0.5 {
                    self.gaps.extend(self.options.demo.then_some(since));
                }
                scene.drawn = now;
            }
        }
        let wait = if fast_follow || (pointer_moved && (scene.dot_wanted || nest_dragging)) {
            1.0 / scene.refresh.min(120.0)
        } else if menu_animating || nest_dragging {
            1.0 / cat_fps
        } else if pointer_moved && scene.cat.is_resting_in_nest() {
            // Poll pointer smoothly at 60 Hz while moving in rest mode so wake-up swipes feel instant,
            // while the sleeping cat itself still only redraws at 12 fps.
            1.0 / 60.0
        } else if nest_pending || toy_pending || (scene.nest_open > 0.005 && scene.nest_open < 0.995) {
            1.0 / cat_fps
        } else if scene.cat.activity() == Activity::Asleep {
            1.0 / 30.0
        } else {
            let remaining = (every - (now - scene.drawn).as_secs_f64()).max(0.0);
            if remaining > 0.001 { remaining } else { every }
        };

        let want_replace = self.settings.replace && !scene.cat.is_resting_in_nest();
        measured!(Cursor, scene.replace_arrow(want_replace, now));
        if now - scene.on_top_checked > ON_TOP_CHECK {
            scene.on_top_checked = now;
            if let Some(nest_stage) = &scene.nest_stage
                && nest_stage.shown
            {
                platform::keep_below_cat(&nest_stage.window);
            }
            if let Some(toy_stage) = &scene.toy_stage
                && toy_stage.shown
                && scene.toy_below_cat
            {
                platform::keep_below_cat(&toy_stage.window);
            }
            for stage in iter::once(&scene.cat_stage).chain(&scene.dot_stage) {
                if stage.shown {
                    platform::keep_on_top(&stage.window);
                }
            }
            if let Some(toy_stage) = &scene.toy_stage
                && toy_stage.shown
                && !scene.toy_below_cat
            {
                platform::keep_on_top(&toy_stage.window);
            }
        }
        if let Some(pos) = save_nest_pos {
            self.set(|s| s.nest_pos = Some(pos));
        }
        Some(now + Duration::from_secs_f64(wait))
    }
}

fn step_menu_scale(current: f64, over_menu: bool, dt: f32) -> (f64, bool) {
    let goal = if over_menu { MENU_SCALE } else { 1.0 };
    let dt = f64::from(dt.clamp(0.0, 0.25));
    let mut next = goal + (current - goal) * (-18.0 * dt).exp();
    let animating = (next - goal).abs() >= 0.002;
    if !animating {
        next = goal;
    }
    (next, animating)
}

/// Scales the cat's stand-off offset around the pointer so paw slaps still land
/// on the pointer dot when the cat shrinks over a popup menu. Never pulls a
/// distant pet (e.g. playing a long animation away from the cursor) toward the pointer.
fn scaled_cat_position(pointer: DVec2, cat_at: DVec2, scale: f64, max_radius: f64) -> DVec2 {
    if cat_at.distance(pointer) > max_radius {
        return cat_at;
    }
    pointer + (cat_at - pointer) * scale
}

impl Scene {
    fn set_nest_interactive(&mut self, interactive: bool, dragging: bool) {
        let Some(nest_stage) = &self.nest_stage else {
            self.nest_hittest = false;
            self.nest_grabbing = false;
            return;
        };
        let changed = self.nest_hittest != interactive;
        if changed {
            self.nest_hittest = interactive;
            let _ = nest_stage.window.set_cursor_hittest(interactive);
        }
        if interactive && (changed || self.nest_grabbing != dragging) {
            self.nest_grabbing = dragging;
            nest_stage.window.set_cursor(if dragging { CursorIcon::Grabbing } else { CursorIcon::Grab });
        } else if !interactive {
            self.nest_grabbing = false;
        }
    }

    fn replace_arrow(&mut self, replace: bool, now: Instant) {
        if now - self.cursor_checked >= CURSOR_CHECK {
            self.cursor_checked = now;
            if let Some(side) = self.arrow.wants_point(self.scale).filter(|_| replace) {
                let middle = Vec2::splat(side as f32 / 2.0);
                if let Ok(mut pixels) = self.renderer.image(&Figure::dot(), middle, self.scale as f32, side) {
                    unmultiply(&mut pixels);
                    self.arrow.set_point(side, pixels);
                }
            }
            // Without a cat to look at, the arrow must stay.
            self.dot_wanted = self.arrow.replace(replace && self.cat_stage.shown);
        }
        let Some(stage) = &mut self.dot_stage else { return };
        if self.dot_wanted {
            let side = stage.side(self.scale);
            if self.dot_drawn == Some(side) {
                let pixels = platform::pixels(&stage.window);
                let corner = self.pointer - f64::from(DOT_HALF_SIZE) * self.scale;
                stage.move_to((corner * pixels).round() / pixels);
            } else {
                let half = Vec2::splat(DOT_HALF_SIZE);
                if stage.draw(&self.renderer, &Figure::dot(), self.pointer, half, self.scale) == Drawn::Yes {
                    self.dot_drawn = Some(side);
                }
            }
        }
        stage.show(self.dot_wanted);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        if self.scene.is_none() {
            match self.start(target) {
                Ok(scene) => self.scene = Some(scene),
                Err(failure) => {
                    self.failure = Some(failure);
                    target.exit();
                }
            }
        }
    }

    fn window_event(&mut self, _target: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(scene) = &mut self.scene else { return };
        if let WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } = event {
            // The size follows the pointer's display, not the window's.
            let (unit, scale) = (scene.unit, scene.scale);
            let nest = scene.nest_stage.as_mut().map(|stage| (stage, unit));
            let toy = scene.toy_stage.as_mut().map(|stage| (stage, unit));
            let dot = scene.dot_stage.as_mut().map(|stage| (stage, scale));
            for (stage, u) in iter::once((&mut scene.cat_stage, unit)).chain(nest).chain(toy).chain(dot) {
                if stage.window.id() == id {
                    stage.last_corner = None;
                    let side = stage.side(u);
                    let _ = inner_size_writer.request_inner_size(PhysicalSize::new(side, side));
                }
            }
        }
    }

    fn about_to_wait(&mut self, target: &ActiveEventLoop) {
        if self.scene.is_none() {
            return;
        }
        match self.tick(target) {
            Some(next) => {
                #[cfg(feature = "perf")]
                if let Some(scene) = &self.scene {
                    let state = if !self.shown {
                        "hidden"
                    } else if self.fullscreen_paused {
                        "fullscreen"
                    } else if scene.intro.is_some() {
                        "intro"
                    } else if scene.cat.is_settled_in_nest() {
                        "nest"
                    } else if scene.cat.is_resting_in_nest() {
                        "return"
                    } else {
                        match scene.cat.activity() {
                            Activity::Moving => "move",
                            Activity::Settling => "settle",
                            Activity::Idle => "idle",
                            Activity::Asleep => "sleep",
                        }
                    };
                    let distance = scene.pointer.distance(scene.cat.screen().as_dvec2() * scene.unit);
                    if let Err(error) = crate::perf::end(state, scene.refresh, distance) {
                        self.failure = Some(error.into());
                        return target.exit();
                    }
                }
                target.set_control_flow(ControlFlow::WaitUntil(next));
            }
            None => target.exit(),
        }
    }

    fn exiting(&mut self, _target: &ActiveEventLoop) {
        self.scene = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::from_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn nest_ignores_clicks_until_another_swipe_or_menu_command() {
        let mut cat = Cat::new(Vec2::ZERO);
        assert_eq!(cat.nest_request(None, Some(Shake::Nest)), Some(true));
        cat.go_to_nest(Vec2::new(300.0, 180.0));
        for _ in 0..180 {
            cat.update(1.0 / 60.0, Input::default());
        }
        assert!(cat.is_settled_in_nest());
        for button in 0..3 {
            for frame in 0..20 {
                let mut input = Input::at(Vec2::new(frame as f32 * 12.0, 100.0));
                input.buttons[button] = matches!(frame, 1 | 3 | 5..=14);
                input.scroll = if frame == 17 { 40.0 } else { 0.0 };
                assert_eq!(cat.nest_request(None, input.shake), None);
                cat.update(1.0 / 60.0, input);
                assert!(cat.is_settled_in_nest());
            }
        }
        assert_eq!(cat.nest_request(None, Some(Shake::Hard)), None);
        assert_eq!(cat.nest_request(None, Some(Shake::Nest)), Some(false));
        assert_eq!(cat.nest_request(Some(false), None), Some(false));
    }

    #[test]
    fn dragging_nest_moves_settled_pet_and_normalizes_position_within_display() {
        let mut cat = Cat::new(Vec2::ZERO);
        cat.go_to_nest(Vec2::new(600.0, 420.0));
        for _ in 0..240 {
            cat.update(1.0 / 60.0, Input::default());
        }
        assert!(cat.is_settled_in_nest());

        // Dragging carries the sleeping pet immediately without waking it.
        let moved = Vec2::new(180.0, 140.0);
        cat.drag_nest_screen(moved);
        assert!(cat.is_settled_in_nest());
        assert!(cat.screen().distance(moved) < 0.01);

        // Hit-test oval accepts points on the bed/cat and rejects distant transparent corners.
        let nest = dvec2(300.0, 260.0);
        assert!(pointer_over_nest(nest, nest, 0.9));
        assert!(pointer_over_nest(nest + dvec2(25.0, -10.0), nest, 0.9));
        assert!(!pointer_over_nest(nest + dvec2(70.0, 50.0), nest, 0.9));

        // Clamping + permille normalization round-trips cleanly inside display bounds.
        let (pos, size) = (dvec2(0.0, 0.0), dvec2(1440.0, 900.0));
        let clamped = clamp_nest_to_rect(dvec2(-200.0, 2000.0), pos, size, 0.9, 1.0);
        let (min, max) = nest_drag_bounds(pos, size, 0.9, 1.0);
        assert_eq!(clamped, dvec2(min.x, max.y));
        assert_eq!(normalize_nest_pos(clamped, pos, size, 0.9, 1.0), (0, 1000));
        let mid = min.lerp(max, 0.5);
        assert_eq!(normalize_nest_pos(mid, pos, size, 0.9, 1.0), (500, 500));
    }

    #[test]
    fn reads_its_options() {
        assert_eq!(parse(&[]), Ok(Options::default()));
        assert_eq!(parse(&["--follow"]), Ok(Options { follow: true, ..Default::default() }));
        assert_eq!(
            parse(&["--demo", "--seconds", "2.5"]),
            Ok(Options { demo: true, seconds: Some(2.5), ..Default::default() })
        );
        assert_eq!(
            parse(&["--size", "130%", "--cat", "orange"]),
            Ok(Options { size: Some(130), pet: Some("orange".into()), ..Default::default() })
        );
        assert!(parse(&["--size", "5"]).is_err());
        assert!(parse(&["--cat"]).is_err());
        assert!(parse(&["--seconds"]).is_err());
        assert!(parse(&["--seconds", "-1"]).is_err());
        assert!(parse(&["--what"]).is_err());
    }

    #[test]
    fn options_go_over_what_was_saved() {
        let saved = Settings { size: 80, pet: "orange".into(), replace: true, ..Default::default() };
        assert_eq!(Options::default().over(&saved), saved);
        let options = Options { size: Some(200), follow: true, ..Default::default() };
        assert_eq!(
            options.over(&saved),
            Settings { size: 200, pet: "orange".into(), replace: false, ..Default::default() }
        );
        let options = Options { pet: Some("fox".into()), ..Default::default() };
        assert_eq!(options.over(&saved).pet, "fox");
    }

    #[test]
    fn menu_scale_shrinks_and_restores_smoothly_around_pointer() {
        let mut scale = 1.0;
        let mut animating = false;
        for _ in 0..40 {
            (scale, animating) = step_menu_scale(scale, true, 1.0 / 60.0);
        }
        assert!(!animating);
        assert!((scale - MENU_SCALE).abs() < 1e-6);

        // Paw reach in cat units lands exactly on the pointer dot after scaling.
        let pointer = dvec2(500.0, 300.0);
        let unit = 0.9;
        let max_radius = (36.0 * 2.2 + 24.0) * unit;
        let cat_at = dvec2(500.0 - 36.0 * unit, 300.0);
        let shrunk_at = scaled_cat_position(pointer, cat_at, scale, max_radius);
        let paw_offset_units = (pointer - cat_at) / unit;
        let paw_tip = shrunk_at + paw_offset_units * (unit * scale);
        assert!((paw_tip - pointer).length() < 1e-6);

        // A distant pet (e.g. playing a long animation while the user right-clicks elsewhere)
        // must never be yanked toward the pointer.
        let distant_cat = dvec2(100.0, 300.0);
        assert_eq!(scaled_cat_position(pointer, distant_cat, scale, max_radius), distant_cat);

        for _ in 0..40 {
            (scale, animating) = step_menu_scale(scale, false, 1.0 / 60.0);
        }
        assert!(!animating);
        assert!((scale - 1.0).abs() < 1e-6);
    }
}
