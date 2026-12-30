//! WebAssembly bindings exposing the exact OS-independent Cat Cursor engine
//! (`cat`, `figure`, `pet`, `pose`, `signals`, `volume`) to the browser.
//!
//! Uses a compact `extern "C"` ABI with zero-copy `Scene` uniform buffers
//! (16,224 bytes each, matching `src/figure.wgsl` and WebGL2 `std140` byte-for-byte).

use bytemuck::Zeroable;
use cat_cursor::{
    cat::{Activity, Cat, CueEvents, Input, ScreenBounds},
    figure::{Figure, Scene, pack_scene},
    pet::{Cue, Effect, Gait, Pet, Trigger, validate_id},
    signals::{Shake, ShakeDetector},
    volume::{Change, Volume},
};
use glam::{DVec2, Vec2, vec2};
use serde::Serialize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FrameState {
    pub cat_x: f32,
    pub cat_y: f32,
    pub nest_open: f32,
    pub draw_nest: u32,
    pub draw_dot: u32,
    pub sound_cue: u32,
    pub sound_stop: u32,
    pub is_resting: u32,
    pub is_settled_in_nest: u32,
    pub activity: u32,
    pub posture: u32,
    pub draw_toy: u32,
}

// Mirrors the DataView offsets in wasmEngine.ts. The last word was padding
// before draw_toy, so size alone cannot detect a stale engine.
const _: () = {
    assert!(size_of::<FrameState>() == 48);
    assert!(std::mem::offset_of!(FrameState, draw_toy) == 44);
};

#[derive(Default)]
struct SoundEvents {
    events: CueEvents,
    current: Option<Cue>,
}

impl SoundEvents {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn step(&mut self, cat: &Cat, dt: f32, volume_changed: bool, enabled: bool) -> (u32, u32) {
        if !enabled || CueEvents::muted(cat) {
            let stopped = self.current.take().is_some();
            return (0, u32::from(stopped));
        }

        // Web emits every event and tracks the playing sample after remapping.
        let cue = self.events.step(cat, dt, volume_changed, 0.0);
        let mut stop = false;
        if self.events.ended(self.current) {
            self.current = None;
            stop = true;
        }
        if let Some(next) = cue {
            self.current = Some(next);
            return (cue_code(next), 1);
        }
        (0, u32::from(stop))
    }
}

fn cue_code(cue: Cue) -> u32 {
    match cue {
        Cue::Off => 0,
        Cue::Meow => 1,
        Cue::Mew => 2,
        Cue::Pat => 3,
        Cue::Brush => 4,
        Cue::Fall => 5,
        Cue::Purr => 6,
        Cue::Sleep => 7,
    }
}

fn fitted_transform(bounds: [f32; 4], size_px: f32, fill: f32) -> (Vec2, f32) {
    let w = (bounds[2] - bounds[0]).max(1.0);
    let h = (bounds[3] - bounds[1]).max(1.0);
    let unit = (size_px * fill) / w.max(h);
    let mid = vec2((bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5);
    let origin = vec2(size_px * 0.5, size_px * 0.5) - mid * unit;
    (origin, unit)
}

fn union_bounds(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

#[derive(Serialize)]
struct ActionMeta {
    on: String,
    seconds: f32,
    say: String,
    effect: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ValidationResult {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    morphology: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nest_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nest_badge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parts_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    marks_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    actions: Vec<ActionMeta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Spark => "spark",
        Effect::Ripple => "ripple",
        Effect::Notes => "notes",
        Effect::Leaves => "leaves",
        Effect::Hearts => "hearts",
        Effect::Stars => "stars",
        Effect::Burst => "burst",
    }
}

fn gait_name(gait: Gait) -> &'static str {
    match gait {
        Gait::Step => "step",
        Gait::Hop => "hop",
        Gait::Float => "float",
        Gait::Glide => "glide",
    }
}

fn meta_from_pet(pet: &Pet) -> ValidationResult {
    let actions = pet
        .manner
        .actions
        .iter()
        .map(|a| ActionMeta {
            on: a.on.name().into(),
            seconds: a.seconds,
            say: a.say.clone(),
            effect: a.effect.map(|e| effect_name(e).into()),
        })
        .collect();
    ValidationResult {
        ok: true,
        error: None,
        id: Some(pet.id.clone()),
        name: Some(pet.name.clone()),
        author: Some(pet.author.clone()),
        description: Some(pet.description.clone()),
        voice: Some(pet.manner.voice.clone()),
        kind: Some("rig".into()),
        morphology: Some(pet.rig.morphology.name().into()),
        nest_style: Some(pet.nest.style.name().into()),
        nest_badge: pet.nest.badge.map(|b| b.name().into()),
        gait: Some(gait_name(pet.manner.habits.gait).into()),
        parts_count: Some(pet.rig.parts.len()),
        marks_count: Some(pet.rig.marks.len()),
        actions,
        warnings: pet.manner.warnings(),
    }
}

fn err_result(msg: String) -> ValidationResult {
    ValidationResult {
        ok: false,
        error: Some(msg),
        id: None,
        name: None,
        author: None,
        description: None,
        voice: None,
        kind: None,
        morphology: None,
        nest_style: None,
        nest_badge: None,
        gait: None,
        parts_count: None,
        marks_count: None,
        actions: vec![],
        warnings: vec![],
    }
}

pub struct Engine {
    pet: Pet,
    cat: Cat,
    shakes: ShakeDetector,
    sounds: SoundEvents,
    unit: f32,
    yarn_enabled: bool,
    swipe_to_nest: bool,
    sound_enabled: bool,
    loading: bool,
    nest_screen: Vec2,
    nest_open: f32,
    pending_volume: Option<Volume>,
    pending_shake: Option<Shake>,
    pet_scene: Scene,
    nest_scene: Scene,
    toy_scene: Scene,
    dot_scene: Scene,
    frame: FrameState,
    preview_scene: Scene,
    preview_nest_scene: Scene,
    preview_has_nest: u32,
    // One editor draft, reused only by previews of the exact validated text.
    validated: Option<(String, Pet)>,
    last_json: Vec<u8>,
}

impl Engine {
    fn new() -> Self {
        let pet = Pet::built_in("orange").expect("built-in orange cat");
        let mut cat = Cat::new(vec2(320.0, 260.0));
        cat.set_manner(pet.manner.clone());
        Self {
            pet,
            cat,
            shakes: ShakeDetector::default(),
            sounds: SoundEvents::default(),
            unit: 0.9,
            yarn_enabled: true,
            swipe_to_nest: true,
            sound_enabled: false,
            loading: false,
            nest_screen: vec2(860.0, 520.0),
            nest_open: 0.0,
            pending_volume: None,
            pending_shake: None,
            pet_scene: Scene::zeroed(),
            nest_scene: Scene::zeroed(),
            toy_scene: Scene::zeroed(),
            dot_scene: Scene::zeroed(),
            frame: FrameState::default(),
            preview_scene: Scene::zeroed(),
            preview_nest_scene: Scene::zeroed(),
            preview_has_nest: 0,
            validated: None,
            last_json: Vec::new(),
        }
    }

    fn set_json(&mut self, value: &impl Serialize) -> u32 {
        self.last_json = serde_json::to_vec(value).unwrap_or_default();
        self.last_json.len() as u32
    }

    fn install_pet(&mut self, pet: Pet) {
        self.cat.set_manner(pet.manner.clone());
        self.sounds.reset();
        self.pet = pet;
    }

    fn pack_preview(&mut self, text: &str, mode: u32, size_px: f32) -> bool {
        let parsed;
        let pet = match &self.validated {
            Some((draft, pet)) if draft == text => pet,
            _ => {
                let Ok(fresh) = Pet::from_toml("preview", text) else { return false };
                parsed = fresh;
                &parsed
            }
        };
        self.preview_has_nest = 0;
        self.preview_nest_scene = Scene::zeroed();

        match mode {
            // 0 = crisp head icon badge
            0 => {
                let fig = pet.icon();
                let (origin, unit) = fitted_transform(fig.bounds(), size_px, 0.80);
                self.preview_scene = pack_scene(&fig, origin, unit, size_px, size_px);
            }
            // 2 = nest + curled sleeping pet
            2 => {
                let mut cat = Cat::new(Vec2::ZERO);
                cat.set_manner(pet.manner.clone());
                cat.go_to_nest(Vec2::ZERO);
                for _ in 0..240 {
                    cat.update(1.0 / 60.0, Input::at(Vec2::ZERO));
                }
                let nest_fig = pet.nest_figure(1.0);
                let pet_fig = pet.figure(&cat);
                let bounds = union_bounds(nest_fig.bounds(), pet_fig.bounds());
                let (origin, unit) = fitted_transform(bounds, size_px, 0.84);
                self.preview_nest_scene = pack_scene(&nest_fig, origin, unit, size_px, size_px);
                self.preview_scene = pack_scene(&pet_fig, origin, unit, size_px, size_px);
                self.preview_has_nest = 1;
            }
            // 1 = facing viewer full body, 3 = relaxed 3/4 standing pose
            _ => {
                let mut cat = if mode == 1 {
                    Cat::facing_viewer(pet.manner.clone())
                } else {
                    let mut c = Cat::new(Vec2::ZERO);
                    c.set_manner(pet.manner.clone());
                    for _ in 0..45 {
                        c.update(1.0 / 60.0, Input::at(vec2(34.0, 12.0)));
                    }
                    c
                };
                if mode == 1 {
                    cat.update(1.0 / 60.0, Input::at(vec2(0.0, 40.0)));
                }
                let fig = pet.figure(&cat);
                let (origin, unit) = fitted_transform(fig.bounds(), size_px, 0.80);
                self.preview_scene = pack_scene(&fig, origin, unit, size_px, size_px);
            }
        }
        true
    }
}

// SAFETY: The host owns the initialized buffer for the entire borrow. Never
// store the slice across an ABI call. An empty buffer may use a null pointer.
unsafe fn bytes_to_str<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    if len == 0 {
        return Ok("");
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(slice).map_err(|_| "invalid UTF-8 text".to_string())
}

// The C ABI is exported by symbol name, not through the Rust API. The host
// must pair allocations with their original length, free each handle once,
// and pass a live, exclusively owned engine for mutations. Input buffers
// must not overlap the engine. Reacquire views after mutation or memory growth.
// Keep raw pointer entry points unsafe even when called from Rust tests.

// --- Memory management ---

#[unsafe(no_mangle)]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[unsafe(no_mangle)]
unsafe extern "C" fn wasm_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
        }
    }
}

// --- Engine lifecycle ---

#[unsafe(no_mangle)]
pub extern "C" fn engine_new() -> *mut Engine {
    Box::into_raw(Box::new(Engine::new()))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_free(ptr: *mut Engine) {
    if !ptr.is_null() {
        unsafe {
            let _ = Box::from_raw(ptr);
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_json_ptr(engine: *const Engine) -> *const u8 {
    unsafe { (*engine).last_json.as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_json_len(engine: *const Engine) -> u32 {
    unsafe { (*engine).last_json.len() as u32 }
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_scene_size() -> u32 {
    size_of::<Scene>() as u32
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_pet_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).pet_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_nest_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).nest_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_toy_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).toy_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_dot_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).dot_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_frame_state_ptr(engine: *const Engine) -> *const FrameState {
    unsafe { &(*engine).frame as *const FrameState }
}

// --- Pet loading & validation ---

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_load_toml(
    engine: *mut Engine,
    id_ptr: *const u8,
    id_len: usize,
    text_ptr: *const u8,
    text_len: usize,
) -> u32 {
    let engine = unsafe { &mut *engine };
    let res = (|| -> Result<ValidationResult, String> {
        let id = unsafe { bytes_to_str(id_ptr, id_len) }?;
        let text = unsafe { bytes_to_str(text_ptr, text_len) }?;
        let pet = Pet::from_toml(id, text)?;
        let meta = meta_from_pet(&pet);
        engine.install_pet(pet);
        Ok(meta)
    })();
    match res {
        Ok(meta) => engine.set_json(&meta),
        Err(err) => engine.set_json(&err_result(err)),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_validate_toml(
    engine: *mut Engine,
    id_ptr: *const u8,
    id_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    check_id: u32,
) -> u32 {
    let engine = unsafe { &mut *engine };
    let res = (|| -> Result<ValidationResult, String> {
        let id = unsafe { bytes_to_str(id_ptr, id_len) }?;
        if check_id != 0 {
            validate_id(id)?;
        }
        let text = unsafe { bytes_to_str(text_ptr, text_len) }?;
        let pet = Pet::from_toml(id, text)?;
        let meta = meta_from_pet(&pet);
        engine.validated = Some((text.to_owned(), pet));
        Ok(meta)
    })();
    match res {
        Ok(meta) => engine.set_json(&meta),
        Err(err) => engine.set_json(&err_result(err)),
    }
}

// --- Offscreen thumbnail & pose preview packing ---

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_preview_toml(
    engine: *mut Engine,
    text_ptr: *const u8,
    text_len: usize,
    mode: u32,
    size_px: f32,
) -> u32 {
    let engine = unsafe { &mut *engine };
    let Ok(text) = (unsafe { bytes_to_str(text_ptr, text_len) }) else {
        return 0;
    };
    u32::from(engine.pack_preview(text, mode, size_px))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_preview_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).preview_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_preview_nest_scene_ptr(engine: *const Engine) -> *const u8 {
    unsafe { bytemuck::bytes_of(&(*engine).preview_nest_scene).as_ptr() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_preview_has_nest(engine: *const Engine) -> u32 {
    unsafe { (*engine).preview_has_nest }
}

// --- Interactive controls & simulation commands ---

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_set_options(engine: *mut Engine, yarn: u32, swipe_to_nest: u32, sound: u32) {
    let engine = unsafe { &mut *engine };
    engine.yarn_enabled = yarn != 0;
    engine.swipe_to_nest = swipe_to_nest != 0;
    engine.sound_enabled = sound != 0;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_set_nest_pos(engine: *mut Engine, x: f32, y: f32) {
    let engine = unsafe { &mut *engine };
    engine.nest_screen = vec2(x, y);
    if engine.cat.is_resting_in_nest() {
        engine.cat.set_nest_screen(engine.nest_screen / engine.unit);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_go_to_nest(engine: *mut Engine, x: f32, y: f32) {
    let engine = unsafe { &mut *engine };
    engine.nest_screen = vec2(x, y);
    engine.cat.go_to_nest(engine.nest_screen / engine.unit);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_wake_from_nest(engine: *mut Engine) {
    let engine = unsafe { &mut *engine };
    engine.cat.wake_from_nest();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_set_loading(engine: *mut Engine, loading: u32) {
    let engine = unsafe { &mut *engine };
    engine.loading = loading != 0;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_trigger_volume(engine: *mut Engine, change: u32, level: f32) {
    let engine = unsafe { &mut *engine };
    let kind = match change {
        0 => Change::Up,
        1 => Change::Down,
        2 => Change::Muted,
        3 => Change::Unmuted,
        _ => Change::ToggleMute,
    };
    let lvl = if level >= 0.0 { Some(level.clamp(0.0, 1.0)) } else { None };
    engine.pending_volume = Some(Volume { change: kind, level: lvl });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_trigger_shake(engine: *mut Engine, hard: u32) {
    let engine = unsafe { &mut *engine };
    engine.pending_shake = Some(if hard != 0 { Shake::Hard } else { Shake::Gentle });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_trigger_posture(engine: *mut Engine, posture: u32) {
    let engine = unsafe { &mut *engine };
    if engine.cat.is_resting_in_nest() {
        engine.cat.wake_from_nest();
    }
    match posture {
        1 => engine.cat.rest(Trigger::Sitting),
        2 => engine.cat.rest(Trigger::Lying),
        3 => engine.cat.rest(Trigger::Sleeping),
        4 => engine.cat.begin_stretch(),
        _ => engine.cat.rest(Trigger::Standing),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_perform_action(engine: *mut Engine, index: u32) {
    let engine = unsafe { &mut *engine };
    if (index as usize) < engine.pet.manner.actions.len() {
        if engine.cat.is_resting_in_nest() {
            engine.cat.wake_from_nest();
        }
        engine.cat.perform(index as usize);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_toss_yarn(engine: *mut Engine, x: f32, y: f32, vx: f32, vy: f32) {
    let engine = unsafe { &mut *engine };
    engine.yarn_enabled = true;
    engine.cat.yarn_enabled = true;
    let from = if x >= 0.0 && y >= 0.0 { Some(vec2(x, y) / engine.unit) } else { None };
    engine.cat.toss_yarn(from, vec2(vx, vy) / engine.unit);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn engine_reset_pos(engine: *mut Engine, x: f32, y: f32) {
    let engine = unsafe { &mut *engine };
    let manner = engine.pet.manner.clone();
    engine.cat = Cat::new(vec2(x, y) / engine.unit);
    engine.cat.set_manner(manner);
    engine.nest_open = 0.0;
    engine.shakes = ShakeDetector::default();
}

// --- Per-frame update ---

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn engine_tick(
    engine: *mut Engine,
    dt: f32,
    now_sec: f64,
    ptr_x: f32,
    ptr_y: f32,
    btn_mask: u32,
    scroll: f32,
    size_percent: f32,
    view_w: f32,
    view_h: f32,
    dpr: f32,
    replace_cursor: u32,
) {
    let engine = unsafe { &mut *engine };
    let dt = dt.clamp(1.0 / 240.0, 0.08);
    let dpr = dpr.clamp(1.0, 4.0);
    let next_unit = (0.9 * size_percent.clamp(40.0, 300.0) / 100.0).max(0.2);

    if (next_unit - engine.unit).abs() > 1e-4 {
        engine.cat.rescale(engine.unit / next_unit);
        engine.unit = next_unit;
        if engine.cat.is_resting_in_nest() {
            engine.cat.set_nest_screen(engine.nest_screen / engine.unit);
        }
    }

    let buttons = [(btn_mask & 1) != 0, (btn_mask & 2) != 0, (btn_mask & 4) != 0];

    let detected_shake = if buttons.contains(&true) {
        engine.shakes = ShakeDetector::default();
        None
    } else {
        engine.shakes.detect(DVec2::new(f64::from(ptr_x), f64::from(ptr_y)), now_sec, engine.swipe_to_nest)
    };

    match engine.cat.nest_request(None, detected_shake) {
        Some(true) => engine.cat.go_to_nest(engine.nest_screen / engine.unit),
        Some(false) => engine.cat.wake_from_nest(),
        None => {}
    }

    let shake = engine.pending_shake.take().or_else(|| detected_shake.filter(|&s| s != Shake::Nest));
    let volume = engine.pending_volume.take();

    let input =
        Input { pointer: vec2(ptr_x, ptr_y) / engine.unit, buttons, scroll, loading: engine.loading, volume, shake };

    engine.cat.yarn_enabled = engine.yarn_enabled;
    engine.cat.set_screen_bounds(ScreenBounds::all_edges(
        Vec2::ZERO,
        vec2((view_w / engine.unit).max(96.0), (view_h / engine.unit).max(96.0)),
    ));
    let max_x = (view_w / engine.unit - 16.0).max(80.0);
    let max_y = (view_h / engine.unit - 16.0).max(80.0);
    engine.cat.set_bounds(vec2(16.0, 16.0), vec2(max_x, max_y));
    engine.cat.update(dt, input);

    let (sound_cue, sound_stop) = engine.sounds.step(&engine.cat, dt, volume.is_some(), engine.sound_enabled);

    engine.nest_open = engine.cat.advance_nest_open(engine.nest_open, dt);

    let width_px = (view_w * dpr).max(1.0);
    let height_px = (view_h * dpr).max(1.0);
    let render_unit = engine.unit * dpr;

    let draw_nest = engine.nest_open > 0.005;
    if draw_nest {
        let bed = engine.pet.nest_figure(engine.nest_open);
        engine.nest_scene = pack_scene(&bed, engine.nest_screen * dpr, render_unit, width_px, height_px);
    }

    let figure = engine.pet.figure(&engine.cat);
    let cat_css = engine.cat.screen() * engine.unit;
    engine.pet_scene = pack_scene(&figure, cat_css * dpr, render_unit, width_px, height_px);

    let draw_toy = if let Some(yarn) = engine.cat.yarn.filter(|y| y.opacity > 0.01) {
        let toy_fig = engine.pet.toy_figure(yarn);
        let toy_css = yarn.pos * engine.unit;
        engine.toy_scene = pack_scene(&toy_fig, toy_css * dpr, render_unit, width_px, height_px);
        if yarn.pos.y < engine.cat.screen().y { 2 } else { 1 }
    } else {
        0
    };

    let draw_dot = replace_cursor != 0 && !engine.cat.is_resting_in_nest();
    if draw_dot {
        let dot = Figure::dot();
        engine.dot_scene = pack_scene(&dot, vec2(ptr_x, ptr_y) * dpr, dpr, width_px, height_px);
    }

    let posture = if engine.cat.is_resting_in_nest() {
        4
    } else if engine.cat.fall > 0.3 {
        7
    } else if engine.cat.ball > 0.3 {
        6
    } else if engine.cat.speed > 12.0 {
        5
    } else if engine.cat.sleep > 0.5 {
        3
    } else if engine.cat.lie > 0.5 {
        2
    } else if engine.cat.sit > 0.5 {
        1
    } else {
        0
    };

    let activity = match engine.cat.activity() {
        Activity::Asleep => 0,
        Activity::Idle => 1,
        Activity::Settling => 2,
        Activity::Moving => 3,
    };

    engine.frame = FrameState {
        cat_x: cat_css.x,
        cat_y: cat_css.y,
        nest_open: engine.nest_open,
        draw_nest: u32::from(draw_nest),
        draw_dot: u32::from(draw_dot),
        sound_cue,
        sound_stop,
        is_resting: u32::from(engine.cat.is_resting_in_nest()),
        is_settled_in_nest: u32::from(engine.cat.is_settled_in_nest()),
        activity,
        posture,
        draw_toy,
    };
}

#[test]
fn previews_reuse_only_exact_validated_text() {
    let mut engine = Engine::new();
    let text = include_str!("../../pets/orange/pet.toml");
    let id = "draft";
    // Both strings live across the call and are independent of the engine.
    unsafe { engine_validate_toml(&mut engine, id.as_ptr(), id.len(), text.as_ptr(), text.len(), 1) };
    assert!(engine.validated.is_some());
    assert!(engine.pack_preview(text, 3, 240.0));
    let original = engine.preview_scene;
    let edited = text.replace("#EE8E35", "#653BAB");
    assert!(engine.pack_preview(&edited, 3, 240.0));
    assert!(bytemuck::bytes_of(&original) != bytemuck::bytes_of(&engine.preview_scene));
    assert!(!engine.pack_preview("format =", 3, 240.0));
    assert!(engine.pack_preview(text, 3, 240.0));
    assert!(bytemuck::bytes_of(&original) == bytemuck::bytes_of(&engine.preview_scene));
    let reserved = "orange";
    unsafe { engine_validate_toml(&mut engine, reserved.as_ptr(), reserved.len(), text.as_ptr(), text.len(), 1) };
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&engine.last_json).unwrap()["ok"], false);
}

#[test]
fn frame_words_match_the_browser_data_view() {
    use std::mem::offset_of;
    let offsets = [
        offset_of!(FrameState, cat_x),
        offset_of!(FrameState, cat_y),
        offset_of!(FrameState, nest_open),
        offset_of!(FrameState, draw_nest),
        offset_of!(FrameState, draw_dot),
        offset_of!(FrameState, sound_cue),
        offset_of!(FrameState, sound_stop),
        offset_of!(FrameState, is_resting),
        offset_of!(FrameState, is_settled_in_nest),
        offset_of!(FrameState, activity),
        offset_of!(FrameState, posture),
        offset_of!(FrameState, draw_toy),
    ];
    assert_eq!(offsets, std::array::from_fn(|i| i * 4));
}
