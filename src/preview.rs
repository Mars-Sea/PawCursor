//! Puts pets in many poses into one image, to look at without a window.

use crate::cat::{Cat, GROUND_Y, Input, ScreenBounds, dir};
use crate::figure::{ANCHOR, Figure, HALF_SIZE};
use crate::pet::{Action, EdgeIdle, EdgeSide, Manner, Pet, Posture, Trigger};
use crate::render::{Error, Renderer};
use crate::signals::Shake;
use crate::volume::{Change, Volume};
use glam::{Vec2, vec2};
use std::{f32::consts::PI, fs::File, io, path::Path, sync::Arc};

/// As much of the desktop as a pet at its usual size takes up.
const LIFE_SIZE: u32 = 112;

const DT: f32 = 1.0 / 120.0;
/// As light as many a window is, and dark enough to see white fur on.
const PAPER: u8 = 226;
/// The screen that the pets at an edge are on, far enough across that they are
/// only ever at one edge of it at a time.
const SCREEN: Vec2 = vec2(1000.0, 700.0);

/// An opaque image to put others on.
pub struct Sheet {
    width: u32,
    pixels: Vec<u8>,
}

impl Sheet {
    pub fn new(width: u32, height: u32, [r, g, b]: [u8; 3]) -> Self {
        Sheet { width, pixels: [r, g, b, 255].repeat((width * height) as usize) }
    }

    pub fn grey(width: u32, height: u32) -> Self {
        Self::new(width, height, [PAPER; 3])
    }

    /// Puts a square image, as premultiplied RGBA, over what is at `x` and `y`.
    pub fn put(&mut self, x: u32, y: u32, side: u32, image: &[u8]) {
        for (line, from) in image.chunks(side as usize * 4).enumerate() {
            let at = ((y as usize + line) * self.width as usize + x as usize) * 4;
            let Some(to) = self.pixels.get_mut(at..) else { return };
            let room = (self.width - x) as usize;
            for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().take(room).zip(from.as_chunks::<4>().0) {
                let left = u32::from(255 - from[3]);
                for c in 0..3 {
                    to[c] = (u32::from(from[c]) + u32::from(to[c]) * left / 255).min(255) as u8;
                }
            }
        }
    }

    /// Darkens what is outside of the screen in a square at `x` and `y`, which
    /// has the screen from `min` to `max` in it.
    fn frame(&mut self, x: u32, y: u32, side: u32, min: Vec2, max: Vec2) {
        for v in 0..side {
            for u in 0..side {
                let at = vec2(u as f32, v as f32) + 0.5;
                if at.cmplt(min).any() || at.cmpgt(max).any() {
                    let i = ((y + v) * self.width + x + u) as usize * 4;
                    for c in &mut self.pixels[i..i + 3] {
                        *c = (u32::from(*c) * 3 / 10 + 38) as u8;
                    }
                }
            }
        }
    }

    /// Fills a rectangle with one color.
    fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, [r, g, b]: [u8; 3]) {
        for v in y..y + height {
            let from = (v * self.width + x) as usize * 4;
            self.pixels[from..from + width as usize * 4].copy_from_slice(&[r, g, b, 255].repeat(width as usize));
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let height = self.pixels.len() as u32 / 4 / self.width;
        let mut encoder = png::Encoder::new(io::BufWriter::new(File::create(path)?), self.width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header()?.write_image_data(&self.pixels)?;
        Ok(())
    }
}

/// The picture somebody drew of a pet, to hold next to it.
pub struct Design {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
}

impl Design {
    pub fn open(path: &Path) -> Result<Self, String> {
        let wrong = |e: &dyn std::fmt::Display| format!("cannot read {}: {e} (it has to be a PNG)", path.display());
        let mut decoder = png::Decoder::new(io::BufReader::new(File::open(path).map_err(|e| wrong(&e))?));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(|e| wrong(&e))?;
        let mut data = vec![0; reader.output_buffer_size().ok_or_else(|| wrong(&"it is too large"))?];
        let info = reader.next_frame(&mut data).map_err(|e| wrong(&e))?;
        let pixels = match info.color_type {
            png::ColorType::GrayscaleAlpha => {
                data[..info.buffer_size()].as_chunks::<2>().0.iter().map(|&[v, a]| [v, v, v, a]).collect()
            }
            _ => data[..info.buffer_size()].as_chunks::<4>().0.to_vec(),
        };
        Ok(Design { width: info.width as usize, height: info.height as usize, pixels })
    }

    /// As it looks on `sheet`, no larger than `width` and `height`, and how high that is.
    fn put(&self, sheet: &mut Sheet, width: u32, height: u32) -> u32 {
        let scale = (width as f32 / self.width as f32).min(height as f32 / self.height as f32);
        let (wide, high) = ((self.width as f32 * scale) as u32, (self.height as f32 * scale) as u32);
        let from = |at: u32, all: usize| {
            let a = (at as f32 / scale) as usize;
            a.min(all - 1)..((((at + 1) as f32 / scale) as usize).max(a + 1)).min(all)
        };
        for y in 0..high {
            for x in 0..wide {
                let (rows, columns) = (from(y, self.height), from(x, self.width));
                let (mut sum, mut count) = ([0; 3], 0);
                for v in rows {
                    for [r, g, b, a] in &self.pixels[v * self.width..][columns.clone()] {
                        for (sum, c) in sum.iter_mut().zip([r, g, b]) {
                            *sum += (u32::from(*c) * u32::from(*a) + u32::from(PAPER) * u32::from(255 - a)) / 255;
                        }
                        count += 1;
                    }
                }
                let [r, g, b] = sum.map(|c| (c / count.max(1)) as u8);
                sheet.fill((width - wide) / 2 + x, y, 1, 1, [r, g, b]);
            }
        }
        high
    }
}

/// `pet` under the design it was made from: large from each side, and then as
/// small as it is on the screen, on something light and on something dark.
pub fn preview_design(renderer: &mut Renderer, pet: &Pet, design: &Design) -> Result<Preview, Error> {
    let manner = &pet.manner;
    let mut front = Actor::settled(manner, 2.2, 0.5);
    front.cat = Cat::facing_viewer(manner.clone());
    let mut sitting = Actor::settled(manner, PI / 2.0, 0.4);
    sitting.cat.rest(Trigger::Sitting);
    sitting.wait(2.5);
    let rate = 1.0 / Actor::moving(manner, 0.0, 320.0, 2.0).cat.stride_rate();
    let mut stride: Vec<Actor> = (0..12).map(|i| Actor::moving(manner, 0.0, 320.0, 2.0 + i as f32 / 12.0 * rate)).collect();
    stride.sort_by(|a, b| a.reach().total_cmp(&b.reach()));
    let (gathered, stretched) = (stride.remove(0), stride.pop().expect("there are 12"));
    let views = [
        ("front", front),
        ("sit", sitting),
        ("standing", Actor::settled(manner, 2.2, 0.9)),
        ("side", Actor::moving(manner, 0.0, 55.0, 2.4)),
        ("run", stretched),
        ("run, gathered", gathered),
    ];
    let side = WIDTH / 3;
    let top = 700;
    let mut sheet = Sheet::grey(WIDTH, top + side * 2 + LIFE_SIZE);
    let used = design.put(&mut sheet, WIDTH, top);
    let small = top + side * 2;
    sheet.fill(WIDTH / 2, small, WIDTH / 2, LIFE_SIZE, [38; 3]);
    for (i, (label, actor)) in views.iter().enumerate() {
        let i = i as u32;
        let figure = pet.figure(&actor.cat);
        let mut shown = |x: u32, y: u32, side: u32| -> Result<(), Error> {
            let unit = side as f32 / (HALF_SIZE * 2.0);
            let image = renderer.image(&figure, ANCHOR * unit, unit, side)?;
            sheet.put(x, y, side, &image);
            Ok(())
        };
        shown(i % 3 * side, top + i / 3 * side, side)?;
        shown(i * LIFE_SIZE + 40, small, LIFE_SIZE)?;
        shown(WIDTH / 2 + i * LIFE_SIZE + 40, small, LIFE_SIZE)?;
        let text = renderer.image(&Figure::text(&label.to_uppercase()), vec2(8.0, 12.0), 1.7, side)?;
        sheet.put(i % 3 * side, top + i / 3 * side, side, &text);
    }
    debug_assert!(used <= top);
    let legend = vec![
        "top: the design".into(),
        "below: front, sit, standing; side, the longest and the shortest moment of running".into(),
        "last row: as small as on the screen, on light and on dark".into(),
    ];
    Ok(Preview { sheet, legend, warnings: vec![] })
}

/// Whether anything in a square image runs off its edge.
pub fn is_cut_off(image: &[u8], side: u32) -> bool {
    let side = side as usize;
    let shows = |x: usize, y: usize| image[(y * side + x) * 4 + 3] > 0;
    (0..side).any(|i| shows(i, 0) || shows(i, side - 1) || shows(0, i) || shows(side - 1, i))
}

/// A pet that is told what to do instead of watching the mouse.
#[derive(Clone)]
pub struct Actor {
    pub cat: Cat,
    pub input: Input,
}

impl Actor {
    fn new(manner: &Arc<Manner>) -> Self {
        let mut cat = Cat::new(Vec2::ZERO);
        cat.set_manner(manner.clone());
        Actor { cat, input: Input::at(Vec2::ZERO) }
    }

    fn step(&mut self) {
        self.cat.update(DT, self.input);
        (self.input.shake, self.input.volume) = (None, None);
    }

    pub fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            self.step();
        }
    }

    /// Goes along `way` at `speed`, on the ground.
    pub fn go(&mut self, way: f32, speed: f32, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            self.input.pointer += dir(way) * vec2(1.0, GROUND_Y) * speed * DT;
            self.step();
        }
    }

    /// Has something happen for a moment, and `seconds` go by.
    pub fn after(mut self, change: impl FnOnce(&mut Input), seconds: f32) -> Self {
        change(&mut self.input);
        self.step();
        self.wait(seconds);
        self
    }

    /// One that has walked to the pointer from `way` around, and then waited.
    pub fn settled(manner: &Arc<Manner>, way: f32, wait: f32) -> Self {
        let mut actor = Self::new(manner);
        for _ in 0..40 {
            actor.input.pointer += dir(way) * vec2(1.0, GROUND_Y) * 6.0;
            actor.step();
        }
        actor.wait(wait);
        actor
    }

    /// One on its way along `way`, at `speed`, for `seconds`.
    pub fn moving(manner: &Arc<Manner>, way: f32, speed: f32, seconds: f32) -> Self {
        let mut actor = Self::new(manner);
        actor.go(way, speed, seconds);
        actor
    }

    /// One that rests the way `trigger` says.
    /// How far its front paws are ahead of the others.
    fn reach(&self) -> f32 {
        let [a, b, c, d] = self.cat.pose.paws.map(|paw| paw.z);
        a + b - c - d
    }

    fn resting(manner: &Arc<Manner>, trigger: Trigger) -> Self {
        let mut actor = Self::settled(manner, 2.2, 0.4);
        actor.cat.rest(trigger);
        actor.wait(if trigger == Trigger::Sleeping { 5.0 } else { 2.5 });
        actor
    }

    /// One that has just come to `spot`, which is at an edge of the screen.
    fn at_edge(manner: &Arc<Manner>, spot: Vec2) -> Self {
        let mut actor = Self::new(manner);
        let from = spot.lerp(SCREEN / 2.0, 0.3);
        actor.cat = Cat::new(from);
        actor.cat.set_manner(manner.clone());
        actor.cat.set_screen_bounds(ScreenBounds::all_edges(Vec2::ZERO, SCREEN));
        actor.input.pointer = from;
        actor.to(spot, 420.0);
        actor
    }

    /// Goes to `spot` in a straight line, at `speed`.
    fn to(&mut self, spot: Vec2, speed: f32) {
        while self.input.pointer != spot {
            let gap = spot - self.input.pointer;
            self.input.pointer += gap.clamp_length_max(speed * DT);
            if gap.length() < speed * DT {
                self.input.pointer = spot;
            }
            self.step();
        }
    }

    /// `count` moments of one step as it goes along the edge it is at.
    fn along_edge(mut self, way: Vec2, count: usize) -> Vec<Self> {
        let speed = 110.0;
        self.to(self.input.pointer + way * speed, speed);
        let (mut phase, mut last, mut out) = (0.0, self.cat.stride, vec![self.clone()]);
        // Pets that glide have no steps, and are done after a while.
        for _ in 0..(1.6 / DT) as usize {
            self.input.pointer += way * speed * DT;
            self.step();
            phase += (self.cat.stride - last).rem_euclid(1.0);
            last = self.cat.stride;
            if phase >= out.len() as f32 / count as f32 {
                out.push(self.clone());
                if out.len() == count {
                    break;
                }
            }
        }
        out
    }

    /// One curled up asleep inside its corner nest.
    pub fn in_nest(manner: &Arc<Manner>) -> Self {
        let mut actor = Self::new(manner);
        actor.cat = Cat::new(vec2(-200.0, -100.0));
        actor.cat.set_manner(manner.clone());
        actor.input.pointer = vec2(-200.0, -100.0);
        actor.cat.go_to_nest(Vec2::ZERO);
        actor.wait(3.0);
        actor
    }
}

enum Content {
    Pet(Actor),
    Nest,
    PetInNest(Actor),
}

/// A picture of a pet, and what it is of.
struct Tile {
    label: String,
    content: Content,
}

fn tile(label: &str, actor: Actor) -> Tile {
    Tile { label: label.to_uppercase().replace('_', " "), content: Content::Pet(actor) }
}

fn nest_tile(label: &str, actor: Option<Actor>) -> Tile {
    Tile { label: label.to_uppercase().replace('_', " "), content: actor.map_or(Content::Nest, Content::PetInNest) }
}

const LEFT: Vec2 = vec2(6.0, 380.0);
const RIGHT: Vec2 = vec2(SCREEN.x - 6.0, 380.0);
const TOP: Vec2 = vec2(420.0, 6.0);
const BOTTOM: Vec2 = vec2(420.0, SCREEN.y - 4.0);

/// The pet at every edge of the screen, and all it does there.
fn edges(manner: &Arc<Manner>) -> Vec<Vec<Tile>> {
    let at = |spot| Actor::at_edge(manner, spot);
    let along = |label: &str, spot: Vec2, way: Vec2| -> Vec<Tile> {
        let steps = at(spot).along_edge(way, EDGE_COLUMNS as usize);
        steps.into_iter().enumerate().map(|(i, a)| tile(if i == 0 { label } else { "" }, a)).collect()
    };
    let still = [("left wall", LEFT), ("right wall", RIGHT), ("ceiling", TOP), ("floor", BOTTOM)];
    let mut rows: Vec<Vec<Tile>> = vec![
        still
            .into_iter()
            .map(|(label, spot)| {
                let mut actor = at(spot);
                actor.wait(0.9);
                tile(label, actor)
            })
            .collect(),
    ];
    if !manner.does(Trigger::WallMove) {
        rows.push(along("up the wall", LEFT, vec2(0.0, -1.0)));
    }
    if !manner.does(Trigger::CeilingMove) {
        rows.push(along("along the top", TOP, vec2(1.0, 0.0)));
    }
    let own = manner.actions.iter().enumerate().filter(|(_, a)| a.on.at_edge());
    rows.extend(own.map(|(i, _)| moments(manner, i, EDGE_COLUMNS as usize)));
    rows
}

/// The rest an action is for, if it is for one.
fn resting_at(action: &Action) -> Option<Trigger> {
    match action.when.as_ref().and_then(|when| when.posture) {
        Some(Posture::Sit) => Some(Trigger::Sitting),
        Some(Posture::Lie) => Some(Trigger::Lying),
        Some(Posture::Sleep) => Some(Trigger::Sleeping),
        _ => action.on.rests().then_some(action.on),
    }
}

/// The pet doing its action number `index`, in `count` moments of it.
fn moments(manner: &Arc<Manner>, index: usize, count: usize) -> Vec<Tile> {
    let action = &manner.actions[index];
    let moment = |i: usize| i as f32 / count as f32;
    let actors: Vec<Actor> = match action.on {
        Trigger::Walk => {
            let rate = 1.0 / Actor::moving(manner, 0.0, 55.0, 2.4).cat.stride_rate();
            (0..count).map(|i| Actor::moving(manner, 0.0, 55.0, 2.4 + moment(i) * rate)).collect()
        }
        Trigger::Run => {
            let rate = 1.0 / Actor::moving(manner, 0.0, 320.0, 2.0).cat.stride_rate();
            (0..count).map(|i| Actor::moving(manner, 0.0, 320.0, 2.0 + moment(i) * rate)).collect()
        }
        Trigger::WallMove => Actor::at_edge(manner, LEFT).along_edge(vec2(0.0, -1.0), count),
        Trigger::CeilingMove => Actor::at_edge(manner, TOP).along_edge(vec2(1.0, 0.0), count),
        on => {
            let edge = match on.idles_at() {
                Some(EdgeSide::Wall) => Some(LEFT),
                Some(EdgeSide::Ceiling) => Some(TOP),
                Some(EdgeSide::Floor) => Some(BOTTOM),
                None if on == Trigger::EdgeEnter => Some(LEFT),
                None => None,
            };
            let mut actor = if let Some(spot) = edge {
                let mut actor = Actor::at_edge(manner, spot);
                actor.wait(if on == Trigger::EdgeEnter { 0.1 } else { 1.0 });
                actor
            } else if let Some(rest) = resting_at(action) {
                Actor::resting(manner, rest)
            } else {
                Actor::settled(manner, 2.2, 0.5)
            };
            actor.cat.perform(index);
            (0..count)
                .map(|_| {
                    // Between the edges of the action, where there is something to see.
                    actor.wait(action.seconds / (count + 1) as f32);
                    actor.clone()
                })
                .collect()
        }
    };
    let name = action.on.name();
    actors.into_iter().enumerate().map(|(i, a)| tile(if i == 0 { name } else { "" }, a)).collect()
}

/// What to look at to know a pet: large ones, what it does of itself, and then
/// each of its own actions.
fn overview(manner: &Arc<Manner>) -> (Vec<Tile>, Vec<Vec<Tile>>) {
    let settled = || Actor::settled(manner, 2.2, 0.5);
    let rests = |trigger| Actor::resting(manner, trigger);
    let mut front = settled();
    front.cat = Cat::facing_viewer(manner.clone());
    let large = vec![
        tile("front", front),
        tile("standing", Actor::settled(manner, 2.2, 0.9)),
        tile("side", Actor::moving(manner, 0.0, 55.0, 2.4)),
        tile("back", Actor::moving(manner, -PI / 2.2, 55.0, 2.4)),
    ];
    let mut rows =
        vec![
            (0..4)
                .map(|i| (if i == 0 { "walk" } else { "" }, Actor::moving(manner, 0.0, 55.0, 2.4 + i as f32 * 0.16)))
                .chain((0..4).map(|i| {
                    (if i == 0 { "run" } else { "" }, Actor::moving(manner, 0.0, 320.0, 2.0 + i as f32 * 0.06))
                }))
                .map(|(label, actor)| tile(label, actor))
                .collect(),
            vec![
                tile("sit", rests(Trigger::Sitting)),
                tile("lie", rests(Trigger::Lying)),
                tile("sleep", rests(Trigger::Sleeping)),
                tile("left click", settled().after(|input| input.buttons[0] = true, 0.13)),
                tile("right click", settled().after(|input| input.buttons[1] = true, 0.13)),
                tile("middle click", settled().after(|input| input.buttons[2] = true, 0.13)),
                tile("scroll", settled().after(|input| input.scroll = 40.0, 0.4)),
                tile("volume", settled().after(|input| input.volume = Some(Volume::key(Change::Up)), 0.35)),
            ],
            vec![
                tile("shake", settled().after(|input| input.shake = Some(Shake::Gentle), 1.0)),
                tile("hard shake", settled().after(|input| input.shake = Some(Shake::Hard), 1.4)),
                tile("loading", settled().after(|input| input.loading = true, 1.5)),
                tile("drag", {
                    let mut actor = settled();
                    actor.input.buttons[0] = true;
                    actor.go(0.0, 125.0, 0.5);
                    actor
                }),
                tile("yarn", {
                    let mut actor = settled();
                    actor.cat.yarn_enabled = true;
                    actor.input.buttons[0] = true;
                    actor.go(0.0, 125.0, 0.5);
                    actor
                }),
                nest_tile("nest", None),
                nest_tile("in nest", Some(Actor::in_nest(manner))),
            ],
        ];
    rows.extend((0..manner.actions.len()).map(|i| moments(manner, i, 8)));
    (large, rows)
}

/// An image of a pet, what is in it, and what is wrong with that.
pub struct Preview {
    pub sheet: Sheet,
    pub legend: Vec<String>,
    pub warnings: Vec<String>,
}

const WIDTH: u32 = 1568;
const EDGE_COLUMNS: u32 = 7;

fn draw(renderer: &mut Renderer, pet: &Pet, rows: Vec<Vec<Tile>>, columns: &[u32]) -> Result<Preview, Error> {
    let height = columns.iter().map(|c| WIDTH / c).sum();
    let mut sheet = Sheet::grey(WIDTH, height);
    let (mut legend, mut warnings) = (vec![], vec![]);
    let mut y = 0;
    for (n, (row, columns)) in rows.iter().zip(columns).enumerate() {
        let side = WIDTH / columns;
        let unit = side as f32 / (HALF_SIZE * 2.0);
        let mut last = "";
        for (x, Tile { label, content }) in row.iter().enumerate() {
            if !label.is_empty() {
                last = label;
            }
            let cut_off = match content {
                Content::Pet(actor) => {
                    let figure = pet.figure(&actor.cat);
                    if figure.overflowed {
                        warnings.push(format!("row {}, picture {} exceeded drawing limits", n + 1, x + 1));
                    }
                    let image = renderer.image(&figure, ANCHOR * unit, unit, side)?;
                    let cut = is_cut_off(&image, side);
                    sheet.put(x as u32 * side, y, side, &image);
                    if let Some(screen) = actor.cat.screen_bounds() {
                        let from = ANCHOR - actor.cat.screen();
                        sheet.frame(x as u32 * side, y, side, (from + screen.min) * unit, (from + screen.max) * unit);
                    }
                    cut
                }
                Content::Nest => {
                    let bed = renderer.image(&pet.nest_figure(1.0), ANCHOR * unit, unit, side)?;
                    let cut = is_cut_off(&bed, side);
                    sheet.put(x as u32 * side, y, side, &bed);
                    cut
                }
                Content::PetInNest(actor) => {
                    let bed = renderer.image(&pet.nest_figure(1.0), ANCHOR * unit, unit, side)?;
                    let figure = pet.figure(&actor.cat);
                    if figure.overflowed {
                        warnings.push(format!("row {}, picture {} exceeded drawing limits", n + 1, x + 1));
                    }
                    let image = renderer.image(&figure, ANCHOR * unit, unit, side)?;
                    let cut = is_cut_off(&bed, side) || is_cut_off(&image, side);
                    sheet.put(x as u32 * side, y, side, &bed);
                    sheet.put(x as u32 * side, y, side, &image);
                    cut
                }
            };
            if !label.is_empty() {
                let text = renderer.image(&Figure::text(label), vec2(8.0, 12.0), 1.7, side)?;
                sheet.put(x as u32 * side, y, side, &text);
            }
            if cut_off {
                warnings.push(format!("row {}, picture {} ({last}) is cut off at its edge", n + 1, x + 1));
            }
        }
        let names: Vec<&str> = row.iter().map(|t| t.label.as_str()).filter(|l| !l.is_empty()).collect();
        legend.push(format!("row {}: {}", n + 1, names.join(", ").to_lowercase()));
        y += side;
    }
    Ok(Preview { sheet, legend, warnings })
}

/// Output feedback without accessing the system volume or playing sounds.
pub fn preview_volume(renderer: &mut Renderer, pet: &Pet) -> Result<Preview, Error> {
    let rows = [
        ("up", Change::Up, Some(0.76)),
        ("down", Change::Down, Some(0.28)),
        ("mute", Change::Muted, Some(0.28)),
        ("key only", Change::Up, None),
    ]
    .into_iter()
    .map(|(label, change, level)| {
        let mut actor = Actor::settled(&pet.manner, 2.2, 0.8);
        actor.input.volume = Some(Volume { change, level });
        [0.08, 0.15, 0.22, 0.3, 0.34]
            .into_iter()
            .enumerate()
            .map(|(i, dt)| {
                actor.wait(dt);
                tile(if i == 0 { label } else { "" }, actor.clone())
            })
            .collect()
    })
    .collect();
    draw(renderer, pet, rows, &[5; 4])
}

/// Everything about `pet`, or only its action number `action`, closer up.
pub fn preview(renderer: &mut Renderer, pet: &Pet, action: Option<usize>) -> Result<Preview, Error> {
    if let Some(action) = action {
        let mut tiles = moments(&pet.manner, action, 15);
        let rows = (0..3).map(|_| tiles.drain(..5).collect()).collect();
        return draw(renderer, pet, rows, &[5; 3]);
    }
    let (large, small) = overview(&pet.manner);
    let columns: Vec<u32> = std::iter::once(4).chain(small.iter().map(|_| 8)).collect();
    draw(renderer, pet, std::iter::once(large).chain(small).collect(), &columns)
}

/// Close-up of `pet`'s nest, empty and with the pet curled asleep inside it.
pub fn preview_nest(renderer: &mut Renderer, pet: &Pet) -> Result<Preview, Error> {
    let row = vec![nest_tile("nest", None), nest_tile("in nest", Some(Actor::in_nest(&pet.manner)))];
    draw(renderer, pet, vec![row], &[2])
}

/// `pet` at every edge of the screen, which is where it is dark beyond.
pub fn preview_edges(renderer: &mut Renderer, pet: &Pet) -> Result<Preview, Error> {
    let rows = edges(&pet.manner);
    let columns: Vec<u32> = std::iter::once(4).chain(rows.iter().skip(1).map(|_| EDGE_COLUMNS)).collect();
    draw(renderer, pet, rows, &columns)
}

/// Where the pointer is after `t` seconds of going around the screen, with a
/// stop of `pause` seconds at every edge.
fn around_the_edges(t: f32, pause: f32) -> Vec2 {
    let stops = [
        (SCREEN / 2.0, 0.5),
        (vec2(4.0, 420.0), 0.0),
        (vec2(4.0, 260.0), pause),
        (vec2(4.0, 60.0), 0.0),
        (vec2(120.0, 4.0), 0.0),
        (vec2(480.0, 4.0), pause),
        (vec2(SCREEN.x - 120.0, 4.0), 0.0),
        (vec2(SCREEN.x - 4.0, 60.0), 0.0),
        (vec2(SCREEN.x - 4.0, 400.0), pause),
        (vec2(SCREEN.x - 160.0, SCREEN.y - 4.0), 0.0),
        (vec2(520.0, SCREEN.y - 4.0), pause),
    ];
    let mut left = t;
    let mut from = stops[0].0;
    for (to, stop) in stops {
        let travel = from.distance(to) / 300.0;
        if left < travel {
            return from.lerp(to, left / travel);
        }
        left -= travel;
        if left < stop {
            return to;
        }
        left -= stop;
        from = to;
    }
    from
}

/// Replay real input through the controller, including all eligibility checks.
pub fn simulate(pet: &Pet, scenario: &str) -> Result<String, String> {
    let mut a = Actor::new(&pet.manner);
    let habits = pet.manner.edge_habits();
    let pause = if habits.idle == EdgeIdle::Drop { habits.drop_after + 2. } else { 6. };
    if scenario == "edges" {
        a.cat = Cat::new(around_the_edges(0., pause));
        a.cat.set_manner(pet.manner.clone());
        a.cat.set_screen_bounds(ScreenBounds::all_edges(Vec2::ZERO, SCREEN));
    }
    let duration = match scenario {
        "edges" => 13. + 4. * pause,
        "idle" => pet.manner.habits.lie_after + 2.,
        "sleep-cycle" => pet.manner.habits.sleep_after + 5.,
        "nest" => 6.,
        "interactions" => 12.,
        "rapid-click" | "drag" => 4.,
        _ => return Err("choose idle, sleep-cycle, nest, edges, rapid-click, drag or interactions".into()),
    };
    let mut last = String::new();
    let mut lines = Vec::new();
    for i in 0..(duration.min(180.) * 60.) as usize {
        match scenario {
            "interactions" => {
                a.input.buttons = [(90..130).contains(&i), i == 12, i == 54];
                a.input.scroll = match i {
                    160..=164 => -6.,
                    205..=209 => 6.,
                    _ => 0.,
                };
                a.input.loading = (250..330).contains(&i);
                a.input.volume = match i {
                    350 => Some(Change::Up),
                    385 => Some(Change::Down),
                    420 => Some(Change::Muted),
                    455 => Some(Change::Unmuted),
                    _ => None,
                }
                .map(Volume::key);
                a.input.pointer.x += match i {
                    480..=495 => 10.,
                    496..=511 => -10.,
                    _ => 0.,
                };
                a.input.shake = match i {
                    535 => Some(Shake::Gentle),
                    635 => Some(Shake::Hard),
                    _ => None,
                };
            }
            "nest" if i == 30 => a.cat.go_to_nest(vec2(240., 100.)),
            "nest" if i == 270 => a.cat.wake_from_nest(),
            "edges" => a.input.pointer = around_the_edges(i as f32 / 60., pause),
            "rapid-click" => a.input.buttons[0] = matches!(i, 30 | 36 | 42),
            "drag" => {
                a.input.buttons[0] = (30..100).contains(&i);
                if (31..100).contains(&i) {
                    a.input.pointer.x += 3.;
                }
            }
            _ => {}
        }
        a.cat.update(1. / 60., a.input);
        let c = &a.cat;
        let state = if c.is_settled_in_nest() {
            "in_nest"
        } else if c.is_resting_in_nest() {
            "going_home"
        } else if c.sleep > 0.5 {
            "sleep"
        } else if c.lie > 0.5 {
            "lie"
        } else if c.sit > 0.5 {
            "sit"
        } else if c.is_dragging() {
            "drag"
        } else if c.speed > 14. {
            "move"
        } else if c.tap[0] > 0. {
            "tap"
        } else {
            "stand"
        };
        let mut label = state.to_string();
        if let Some(side) = c.edge_side() {
            label += match side {
                EdgeSide::Wall => " at wall",
                EdgeSide::Ceiling => " at ceiling",
                EdgeSide::Floor => " at floor",
            };
        }
        if let Some(n) = c.action_index() {
            label += &format!(" #{} {}", n + 1, pet.manner.actions[n].on.name());
        }
        for n in c.layer_indices() {
            label += &format!(" +{} {}", n + 1, pet.manner.actions[n].on.name());
        }
        for on in Trigger::ALL {
            if c.fired(on) {
                lines.push(format!("{:.2}s event {}", i as f32 / 60., on.name()));
            }
        }
        if label != last {
            lines.push(format!("{:.2}s {label}", i as f32 / 60.));
            last = label;
        }
    }
    if duration > 180. {
        lines.push("trace limited to 180s".into());
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_images_over_each_other() {
        let mut sheet = Sheet::new(4, 2, [100, 0, 0]);
        let half = [0, 64, 0, 128].repeat(4);
        sheet.put(1, 0, 2, &half);
        sheet.put(3, 1, 2, &half);
        let red = |x: usize, y: usize| (sheet.pixels[(y * 4 + x) * 4], sheet.pixels[(y * 4 + x) * 4 + 1]);
        assert_eq!(
            [red(0, 0), red(1, 0), red(2, 1), red(3, 0), red(3, 1)],
            [(100, 0), (49, 64), (49, 64), (100, 0), (49, 64)]
        );
    }

    #[test]
    fn reads_a_design_of_any_kind_of_png() {
        let path = std::env::temp_dir().join(format!("cat-cursor-design-{}.png", std::process::id()));
        for (color, data) in [
            (png::ColorType::Grayscale, vec![0, 255]),
            (png::ColorType::Rgb, vec![0, 0, 0, 255, 255, 255]),
            (png::ColorType::Rgba, vec![0, 0, 0, 255, 9, 9, 9, 0]),
        ] {
            let mut encoder = png::Encoder::new(File::create(&path).unwrap(), 2, 1);
            encoder.set_color(color);
            encoder.write_header().unwrap().write_image_data(&data).unwrap();
            let mut sheet = Sheet::new(8, 4, [1, 2, 3]);
            assert_eq!(Design::open(&path).unwrap().put(&mut sheet, 4, 4), 2);
            let red = |x: usize, y: usize| sheet.pixels[(y * 8 + x) * 4];
            // Paper shows where nothing is drawn.
            let right = if color == png::ColorType::Rgba { PAPER } else { 255 };
            assert_eq!([red(0, 0), red(1, 1), red(2, 0), red(3, 1), red(4, 0), red(0, 2)], [0, 0, right, right, 1, 1]);
        }
        std::fs::write(&path, b"JFIF").unwrap();
        assert!(Design::open(&path).err().unwrap().contains("has to be a PNG"));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn sees_what_runs_off_the_edge() {
        let mut image = vec![0; 5 * 5 * 4];
        image[(2 * 5 + 2) * 4 + 3] = 255;
        assert!(!is_cut_off(&image, 5));
        image[(2 * 5 + 4) * 4 + 3] = 1;
        assert!(is_cut_off(&image, 5));
    }
}
