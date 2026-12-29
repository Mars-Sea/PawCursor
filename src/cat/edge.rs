//! Screen-edge physical surfaces: treats outer monitor bezels as walls, ceiling
//! bars, and floor so pets climb, cling, hang, or hover according to their
//! declared physical habits (falling back cleanly to morphology + gait defaults),
//! while passing freely across inner borders shared by adjacent displays.

use super::*;
use crate::pet::{CeilingMode, EdgeIdle, ResolvedEdgeHabits, WallMode};
use glam::DVec2;

/// Distance from an outer screen edge (in cat units) to latch onto it.
const EDGE_ENTER: f32 = 30.0;
/// Distance from an outer screen edge (in cat units) to detach back to desktop ground.
const EDGE_EXIT: f32 = 56.0;
/// Wall/ceiling inset so paws sit flush against the screen bezel.
const BEZEL_INSET: f32 = 4.0;
/// Extra vertical center offset on ceiling crawl/cling so inverted bodies stay
/// centered inside the 196x196 overlay window while paws touch the top bezel.
const CEILING_CRAWL_OFFSET: f32 = 24.0;
/// Vertical offset for `CeilingMode::Hang` so raised hands grip the top bezel.
const CEILING_HANG_OFFSET: f32 = 52.0;
/// Vertical offset for `CeilingMode::Hover` or `CeilingMode::None` below the top bezel.
const CEILING_UPRIGHT_OFFSET: f32 = 52.0;
/// Ground margin from outer left/right bezels for upright pets (`None` / `Hover`).
const SIDE_UPRIGHT_MARGIN: f32 = 42.0;
/// Bottom-edge ground padding so paws rest cleanly on the bottom bezel.
const BOTTOM_FLOOR_MARGIN: f32 = 6.0;

/// Outer physical boundaries of the active display in cat-unit screen coordinates.
/// Each boolean is `true` only when no adjacent display sits across that edge at
/// the pointer's cross-axis position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenBounds {
    pub min: Vec2,
    pub max: Vec2,
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ScreenBounds {
    /// Bounds where all four sides are outer physical bezels (e.g. single display or web viewport).
    pub fn all_edges(min: Vec2, max: Vec2) -> Self {
        Self { min, max, left: true, right: true, top: true, bottom: true }
    }

    /// Computes outer-edge flags for the monitor containing `pointer` from a list
    /// of `(origin, size)` desktop monitor rects, dividing coordinates by `unit`.
    pub fn from_monitors(monitors: &[(DVec2, DVec2)], pointer: DVec2, unit: f64) -> Option<Self> {
        if monitors.is_empty() || unit <= 0.0 {
            return None;
        }
        let active_idx = monitors
            .iter()
            .position(|(p, s)| {
                pointer.x >= p.x && pointer.x < p.x + s.x && pointer.y >= p.y && pointer.y < p.y + s.y
            })
            .unwrap_or_else(|| {
                monitors
                    .iter()
                    .enumerate()
                    .min_by(|(_, (pa, sa)), (_, (pb, sb))| {
                        let ca = *pa + *sa * 0.5;
                        let cb = *pb + *sb * 0.5;
                        ca.distance_squared(pointer).total_cmp(&cb.distance_squared(pointer))
                    })
                    .map_or(0, |(i, _)| i)
            });

        let (ap, asz) = monitors[active_idx];
        if asz.x <= 40.0 || asz.y <= 40.0 {
            return None;
        }
        const TOUCH_TOL: f64 = 24.0;
        const SPAN_PAD: f64 = 16.0;

        let mut has_left = false;
        let mut has_right = false;
        let mut has_top = false;
        let mut has_bottom = false;

        for (idx, &(bp, bsz)) in monitors.iter().enumerate() {
            if idx == active_idx || bsz.x <= 0.0 || bsz.y <= 0.0 {
                continue;
            }
            if pointer.y >= bp.y - SPAN_PAD && pointer.y <= bp.y + bsz.y + SPAN_PAD {
                if ((bp.x + bsz.x) - ap.x).abs() <= TOUCH_TOL {
                    has_left = true;
                }
                if ((ap.x + asz.x) - bp.x).abs() <= TOUCH_TOL {
                    has_right = true;
                }
            }
            if pointer.x >= bp.x - SPAN_PAD && pointer.x <= bp.x + bsz.x + SPAN_PAD {
                if ((bp.y + bsz.y) - ap.y).abs() <= TOUCH_TOL {
                    has_top = true;
                }
                if ((ap.y + asz.y) - bp.y).abs() <= TOUCH_TOL {
                    has_bottom = true;
                }
            }
        }

        let min = (ap / unit).as_vec2();
        let max = ((ap + asz) / unit).as_vec2();
        Some(Self { min, max, left: !has_left, right: !has_right, top: !has_top, bottom: !has_bottom })
    }
}

/// Which outer physical screen surface the pet is currently latched onto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurfaceEdge {
    #[default]
    Ground,
    LeftWall,
    RightWall,
    Ceiling,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EdgeState {
    pub surface: SurfaceEdge,
    /// Smooth visual blend (`0` = desktop ground, `1` = fully latched on wall/ceiling).
    pub blend: f32,
    /// Smooth screen-plane rotation in radians (`0` = floor, `+PI/2` = left wall, `-PI/2` = right wall, `±PI` = ceiling).
    pub tilt: f32,
    /// Smooth ceiling monkey-bar hang blend (`0..1`).
    pub hang: f32,
    /// Smooth wall/ceiling squish-cling blend (`0..1`).
    pub cling: f32,
    /// Smooth edge-hover blend (`0..1`).
    pub hover: f32,
    /// World `+Z` screen-up lift applied after tilt so inverted ceiling paws sit flush on the top bezel.
    pub render_lift: f32,
    /// Seconds spent still while latched on an edge (drives `EdgeIdle::Drop`).
    pub idle_time: f32,
    /// Remaining seconds of graceful drop-hop back to desktop ground.
    pub drop_timer: f32,
    /// Edge recently dropped from; cleared once pointer moves away or sweeps along it.
    pub dropped_edge: Option<SurfaceEdge>,
    /// Climb/crawl/hang animation phase (`0..1`).
    pub climb_phase: f32,
    /// Travel direction along the current edge (`+1` = up on walls / right on ceiling, `-1` = down / left).
    pub along_dir: f32,
    /// Pendulum sway angle & angular velocity for `CeilingMode::Hang`.
    pub swing: f32,
    pub swing_vel: f32,
    /// Last pointer screen position when a drop occurred, to detect deliberate re-engagement.
    pub drop_pointer: Vec2,
}

impl Default for EdgeState {
    fn default() -> Self {
        Self {
            surface: SurfaceEdge::Ground,
            blend: 0.0,
            tilt: 0.0,
            hang: 0.0,
            cling: 0.0,
            hover: 0.0,
            render_lift: 0.0,
            idle_time: 0.0,
            drop_timer: 0.0,
            dropped_edge: None,
            climb_phase: 0.0,
            along_dir: 1.0,
            swing: 0.0,
            swing_vel: 0.0,
            drop_pointer: Vec2::ZERO,
        }
    }
}

impl Cat {
    /// Updates the active display's outer physical boundaries (in cat-unit screen coordinates).
    pub fn set_screen_bounds(&mut self, bounds: ScreenBounds) {
        if bounds.max.x > bounds.min.x + 80.0 && bounds.max.y > bounds.min.y + 80.0 {
            self.screen_bounds = Some(bounds);
        }
    }

    /// Which outer screen surface the pet is currently latched onto.
    pub fn surface_edge(&self) -> SurfaceEdge {
        self.edge.surface
    }

    pub(crate) fn edge_tilt(&self) -> f32 {
        self.edge.tilt
    }

    pub(crate) fn edge_lift(&self) -> f32 {
        self.edge.render_lift
    }

    pub(crate) fn edge_shadow_fade(&self) -> f32 {
        // Fade out the horizontal floor shadow while tilted on a wall/ceiling or hanging.
        let non_floor = self.edge.blend.max(self.edge.hang).max(self.edge.hover * 0.65);
        (1.0 - non_floor).clamp(0.0, 1.0)
    }

    pub(super) fn reset_edge(&mut self) {
        self.edge = EdgeState::default();
    }

    pub(super) fn on_edge(&self) -> bool {
        self.edge.surface != SurfaceEdge::Ground
    }

    fn edge_distance(bounds: ScreenBounds, ptr: Vec2, edge: SurfaceEdge) -> f32 {
        match edge {
            SurfaceEdge::LeftWall => (ptr.x - bounds.min.x).max(0.0),
            SurfaceEdge::RightWall => (bounds.max.x - ptr.x).max(0.0),
            SurfaceEdge::Ceiling => (ptr.y - bounds.min.y).max(0.0),
            SurfaceEdge::Ground => f32::INFINITY,
        }
    }

    fn edge_eligible(bounds: ScreenBounds, habits: ResolvedEdgeHabits, edge: SurfaceEdge) -> bool {
        match edge {
            SurfaceEdge::LeftWall => bounds.left && habits.wall != WallMode::None,
            SurfaceEdge::RightWall => bounds.right && habits.wall != WallMode::None,
            SurfaceEdge::Ceiling => bounds.top && habits.ceiling != CeilingMode::None,
            SurfaceEdge::Ground => false,
        }
    }

    pub(super) fn update_edge(&mut self, dt: f32, input: Input) {
        let Some(bounds) = self.screen_bounds else {
            self.blend_edge_visuals(dt, ResolvedEdgeHabits {
                wall: WallMode::None,
                ceiling: CeilingMode::None,
                idle: EdgeIdle::Drop,
                drop_after: 5.5,
            });
            return;
        };

        let habits = self.manner.edge_habits();
        let ptr = to_screen(self.pointer, 0.0);
        self.edge.drop_timer = (self.edge.drop_timer - dt).max(0.0);

        // Clear a previous drop latch block once the pointer leaves that edge or moves purposefully.
        if let Some(dropped) = self.edge.dropped_edge {
            let d = Self::edge_distance(bounds, ptr, dropped);
            if d > EDGE_EXIT || ptr.distance(self.edge.drop_pointer) > 36.0 {
                self.edge.dropped_edge = None;
            }
        }

        let blocked = self.nest != NestMode::Active
            || self.chasing_yarn()
            || self.stays()
            || self.ball > 0.1
            || self.fall > 0.1
            || self.dizzy > 0.1;

        if blocked {
            if self.edge.surface != SurfaceEdge::Ground {
                self.edge.surface = SurfaceEdge::Ground;
                self.edge.idle_time = 0.0;
            }
            self.blend_edge_visuals(dt, habits);
            return;
        }

        // Choose closest eligible outer edge.
        let candidates = [SurfaceEdge::Ceiling, SurfaceEdge::LeftWall, SurfaceEdge::RightWall];
        let best = candidates
            .into_iter()
            .filter(|&e| Self::edge_eligible(bounds, habits, e))
            .map(|e| (e, Self::edge_distance(bounds, ptr, e)))
            .min_by(|a, b| a.1.total_cmp(&b.1));

        let cat_pos = self.screen();
        let pet_enter = (self.manner.motion.follow_distance + 24.0).max(58.0);
        let max_pointer_gap = self.manner.motion.follow_distance + 45.0;

        match self.edge.surface {
            SurfaceEdge::Ground => {
                if self.edge.drop_timer <= 0.0
                    && let Some((cand, dist)) = best
                    && dist <= EDGE_ENTER
                    && Self::edge_distance(bounds, cat_pos, cand) <= pet_enter
                    && cat_pos.distance(ptr) <= max_pointer_gap
                    && self.edge.dropped_edge != Some(cand)
                {
                    self.edge.surface = cand;
                    self.edge.idle_time = 0.0;
                    self.dash = 0.0;
                    self.catch_up = false;
                    self.still = 0.0;
                    self.rest_at = self.pointer;
                    // Pick an intuitive initial travel direction when latching.
                    self.edge.along_dir = match cand {
                        SurfaceEdge::LeftWall | SurfaceEdge::RightWall => {
                            if ptr.y <= cat_pos.y { 1.0 } else { -1.0 }
                        }
                        SurfaceEdge::Ceiling => {
                            if ptr.x >= cat_pos.x { 1.0 } else { -1.0 }
                        }
                        SurfaceEdge::Ground => 1.0,
                    };
                    self.body.kick(|p| p.squash -= 0.06 * self.manner.motion.bounce);
                }
            }
            current => {
                let still_eligible = Self::edge_eligible(bounds, habits, current);
                let cur_dist = Self::edge_distance(bounds, ptr, current);

                // Smooth corner transition (e.g. climbing up a wall straight onto the ceiling),
                // only once the pet itself has reached the corner.
                if let Some((cand, dist)) = best
                    && cand != current
                    && dist <= 22.0
                    && dist + 10.0 < cur_dist
                    && Self::edge_distance(bounds, cat_pos, cand) <= pet_enter
                {
                    self.edge.surface = cand;
                    self.edge.idle_time = 0.0;
                } else if !still_eligible || cur_dist > EDGE_EXIT {
                    self.edge.surface = SurfaceEdge::Ground;
                    self.edge.idle_time = 0.0;
                    self.body.kick(|p| p.squash -= 0.06 * self.manner.motion.bounce);
                    self.start_catch_up();
                } else {
                    // Track idle time on the edge for explicit `EdgeIdle::Drop` pets.
                    let active = input.buttons.contains(&true) || self.pace > 18.0;
                    if active {
                        self.edge.idle_time = 0.0;
                    } else {
                        self.edge.idle_time += dt;
                    }
                    if habits.idle == EdgeIdle::Drop && self.edge.idle_time >= habits.drop_after {
                        self.edge.dropped_edge = Some(current);
                        self.edge.drop_pointer = ptr;
                        self.edge.surface = SurfaceEdge::Ground;
                        self.edge.idle_time = 0.0;
                        self.edge.drop_timer = 0.36;
                        // Give a lively hop off the bezel back into the safe desktop margin.
                        let mut landing = self.screen();
                        match current {
                            SurfaceEdge::LeftWall => landing.x = (bounds.min.x + SIDE_UPRIGHT_MARGIN + 10.0).min(bounds.max.x - SIDE_UPRIGHT_MARGIN),
                            SurfaceEdge::RightWall => landing.x = (bounds.max.x - SIDE_UPRIGHT_MARGIN - 10.0).max(bounds.min.x + SIDE_UPRIGHT_MARGIN),
                            SurfaceEdge::Ceiling => landing.y = (bounds.min.y + CEILING_UPRIGHT_OFFSET + 16.0).min(bounds.max.y - BOTTOM_FLOOR_MARGIN),
                            SurfaceEdge::Ground => {}
                        }
                        self.body.kick(|p| {
                            p.squash += 0.10;
                            p.pelvis.y += 8.0;
                            p.chest.y += 10.0;
                        });
                        // Smoothly drop toward the landing spot instead of snapping.
                        let dir_to = landing - self.screen();
                        if dir_to.length() > 4.0 {
                            self.at = to_ground(self.screen() + dir_to * 0.25);
                        }
                    }
                }
            }
        }

        // Never enter sitting/lying/sleeping while latched on a wall or ceiling.
        if self.edge.surface != SurfaceEdge::Ground {
            self.still = 0.0;
            self.rest_at = self.pointer;
        }

        self.blend_edge_visuals(dt, habits);
    }

    fn blend_edge_visuals(&mut self, dt: f32, habits: ResolvedEdgeHabits) {
        let (goal_blend, goal_tilt, goal_hang, goal_cling, goal_hover, goal_lift) = match self.edge.surface {
            SurfaceEdge::Ground => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            SurfaceEdge::LeftWall => match habits.wall {
                WallMode::Climb => (1.0, FRAC_PI_2, 0.0, 0.0, 0.0, 0.0),
                WallMode::Cling => (1.0, FRAC_PI_2, 0.0, 1.0, 0.0, 0.0),
                WallMode::Hover => (1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                WallMode::None => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            },
            SurfaceEdge::RightWall => match habits.wall {
                WallMode::Climb => (1.0, -FRAC_PI_2, 0.0, 0.0, 0.0, 0.0),
                WallMode::Cling => (1.0, -FRAC_PI_2, 0.0, 1.0, 0.0, 0.0),
                WallMode::Hover => (1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                WallMode::None => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            },
            SurfaceEdge::Ceiling => match habits.ceiling {
                CeilingMode::Crawl => {
                    let t = if self.edge.tilt >= 0.0 { PI } else { -PI };
                    (1.0, t, 0.0, 0.0, 0.0, CEILING_CRAWL_OFFSET / HEIGHT_Y)
                }
                CeilingMode::Cling => {
                    let t = if self.edge.tilt >= 0.0 { PI } else { -PI };
                    (1.0, t, 0.0, 1.0, 0.0, CEILING_CRAWL_OFFSET / HEIGHT_Y)
                }
                CeilingMode::Hang => (1.0, 0.0, 1.0, 0.0, 0.0, 0.0),
                CeilingMode::Hover => (1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                CeilingMode::None => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            },
        };

        let rate = 13.0;
        self.edge.blend = ease(self.edge.blend, goal_blend, rate, dt);
        self.edge.hang = ease(self.edge.hang, goal_hang, rate, dt);
        self.edge.cling = ease(self.edge.cling, goal_cling, rate, dt);
        self.edge.hover = ease(self.edge.hover, goal_hover, rate, dt);
        self.edge.render_lift = ease(self.edge.render_lift, goal_lift, rate, dt);

        // Shortest-arc tilt rotation (handles LeftWall <-> Ceiling and RightWall <-> Ceiling seamlessly).
        let diff = wrap(goal_tilt - self.edge.tilt);
        self.edge.tilt = wrap(self.edge.tilt + diff * (1.0 - (-rate * dt).exp()));
        if goal_tilt == 0.0 && self.edge.tilt.abs() < 0.004 {
            self.edge.tilt = 0.0;
        }
    }

    /// Locomotion while latched onto a left wall, right wall, or top ceiling edge.
    pub(super) fn follow_edge(&mut self, dt: f32) {
        let Some(bounds) = self.screen_bounds else { return };
        let habits = self.manner.edge_habits();
        let before = self.at;
        let ptr = to_screen(self.pointer, 0.0);
        let cur = self.screen();

        let (target_screen, goal_heading, along_delta) = match self.edge.surface {
            SurfaceEdge::LeftWall => {
                let dy = ptr.y - cur.y;
                if dy.abs() > 6.0 {
                    // Up on screen is negative dy -> `along_dir = +1.0` (climbing up).
                    self.edge.along_dir = if dy < 0.0 { 1.0 } else { -1.0 };
                }
                match habits.wall {
                    WallMode::Hover => {
                        let tx = (ptr.x + 36.0).clamp(bounds.min.x + SIDE_UPRIGHT_MARGIN, bounds.max.x - SIDE_UPRIGHT_MARGIN);
                        let ty = ptr.y.clamp(bounds.min.y + CEILING_UPRIGHT_OFFSET, bounds.max.y - BOTTOM_FLOOR_MARGIN);
                        let heading = (self.pointer - self.at).to_angle();
                        (vec2(tx, ty), heading, dy)
                    }
                    WallMode::Climb | WallMode::Cling | WallMode::None => {
                        let tx = bounds.min.x + BEZEL_INSET;
                        let standoff = self.edge.along_dir * 26.0;
                        let ty = (ptr.y + standoff).clamp(bounds.min.y + 42.0, bounds.max.y - 42.0);
                        // On LeftWall (`tilt = +PI/2`), facing PI points UP (+Z) and facing 0 points DOWN (-Z).
                        let heading = if self.edge.along_dir >= 0.0 { PI } else { 0.0 };
                        (vec2(tx, ty), heading, -dy)
                    }
                }
            }
            SurfaceEdge::RightWall => {
                let dy = ptr.y - cur.y;
                if dy.abs() > 6.0 {
                    self.edge.along_dir = if dy < 0.0 { 1.0 } else { -1.0 };
                }
                match habits.wall {
                    WallMode::Hover => {
                        let tx = (ptr.x - 36.0).clamp(bounds.min.x + SIDE_UPRIGHT_MARGIN, bounds.max.x - SIDE_UPRIGHT_MARGIN);
                        let ty = ptr.y.clamp(bounds.min.y + CEILING_UPRIGHT_OFFSET, bounds.max.y - BOTTOM_FLOOR_MARGIN);
                        let heading = (self.pointer - self.at).to_angle();
                        (vec2(tx, ty), heading, dy)
                    }
                    WallMode::Climb | WallMode::Cling | WallMode::None => {
                        let tx = bounds.max.x - BEZEL_INSET;
                        let standoff = self.edge.along_dir * 26.0;
                        let ty = (ptr.y + standoff).clamp(bounds.min.y + 42.0, bounds.max.y - 42.0);
                        // On RightWall (`tilt = -PI/2`), facing 0 points UP (+Z) and facing PI points DOWN (-Z).
                        let heading = if self.edge.along_dir >= 0.0 { 0.0 } else { PI };
                        (vec2(tx, ty), heading, -dy)
                    }
                }
            }
            SurfaceEdge::Ceiling => {
                let dx = ptr.x - cur.x;
                if dx.abs() > 6.0 {
                    self.edge.along_dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                }
                let min_x = bounds.min.x + SIDE_UPRIGHT_MARGIN;
                let max_x = bounds.max.x - SIDE_UPRIGHT_MARGIN;
                match habits.ceiling {
                    CeilingMode::Hang => {
                        let tx = (ptr.x - self.edge.along_dir * 24.0).clamp(min_x, max_x);
                        let ty = bounds.min.y + CEILING_HANG_OFFSET;
                        // Face 3/4 toward viewer so both gripping hands and face read clearly.
                        let heading = FRAC_PI_2 - self.edge.along_dir * 0.55;
                        (vec2(tx, ty), heading, dx)
                    }
                    CeilingMode::Hover => {
                        let tx = (ptr.x - self.edge.along_dir * 32.0).clamp(min_x, max_x);
                        let ty = bounds.min.y + CEILING_UPRIGHT_OFFSET;
                        let heading = (self.pointer - self.at).to_angle();
                        (vec2(tx, ty), heading, dx)
                    }
                    CeilingMode::Crawl | CeilingMode::Cling | CeilingMode::None => {
                        let tx = (ptr.x - self.edge.along_dir * 32.0).clamp(min_x, max_x);
                        let ty = bounds.min.y + CEILING_CRAWL_OFFSET;
                        // On Ceiling (`tilt = ±PI`), facing PI points RIGHT (+X) and facing 0 points LEFT (-X).
                        let heading = if self.edge.along_dir >= 0.0 { PI } else { 0.0 };
                        (vec2(tx, ty), heading, dx)
                    }
                }
            }
            SurfaceEdge::Ground => return,
        };

        // Match the user's configured follow speed so screen edges never feel
        // sluggish compared to open-desktop tracking (and slower presets stay relaxed).
        let s = self.follow_speed;
        let diff = target_screen - cur;
        let rate = 24.0 * self.follow_rate_scale();
        let max_speed = self
            .slow_screen_cap(diff.length())
            .unwrap_or_else(|| 1150.0_f32.max((self.pace * 1.15).min(2400.0)) * s);
        let step = (diff * (1.0 - (-rate * dt).exp())).clamp_length_max(max_speed * dt);
        let next_screen = cur + step;
        self.at = to_ground(next_screen);

        // Smooth heading turn along the surface.
        let turn_err = wrap(goal_heading - self.heading);
        let turn_step = (14.0 * self.manner.motion.turn_speed * dt).min(turn_err.abs());
        self.heading = wrap(self.heading + turn_err.signum() * turn_step);
        self.way = self.heading;
        self.yaw_rate = (turn_err * 8.0).clamp(-8.0, 8.0);
        self.yaw_lag = ease(self.yaw_lag, 0.0, 12.0, dt);

        let instant = (self.at - before) / dt.max(1e-4);
        self.vel = self.vel.lerp(instant.clamp_length_max(MAX_SPEED), 1.0 - (-20.0 * dt).exp());
        self.vel_lag.step(self.vel, 300.0, 17.0, dt);
        self.speed = to_screen(self.vel, 0.0).length();
        if self.speed < 0.8 {
            self.speed = 0.0;
        }
        self.running = false;
        self.run_hold = 0.0;
        self.run_blend = ease(self.run_blend, 0.0, 14.0, dt);

        // Advance climb/crawl/hang cycle proportionally to motion along the edge.
        let climb_hz = if self.speed > 4.0 {
            (self.speed / 58.0).clamp(1.2, 4.2) * self.manner.motion.stride_rate
        } else if self.edge.hover > 0.3 {
            2.6
        } else {
            0.0
        };
        let sign = if along_delta.abs() > 2.0 { 1.0 } else { 0.5 };
        self.edge.climb_phase = (self.edge.climb_phase + dt * climb_hz * sign).rem_euclid(1.0);
        self.stride = self.edge.climb_phase;

        // Pendulum spring sway for `CeilingMode::Hang`.
        let vx = (next_screen.x - cur.x) / dt.max(1e-4);
        let target_swing = (-vx * 0.00095).clamp(-0.42, 0.42) + (self.breath * 0.8).sin() * 0.05;
        let sub = 4;
        let h = dt / sub as f32;
        for _ in 0..sub {
            let acc = (target_swing - self.edge.swing) * 48.0 - self.edge.swing_vel * 5.2;
            self.edge.swing_vel += acc * h;
            self.edge.swing += self.edge.swing_vel * h;
        }
    }

    /// Keeps grounded pets cleanly inside outer screen borders (bottom floor and
    /// outer walls/ceiling for pets whose habits are `None` or right after a drop).
    pub(super) fn clamp_ground_to_edges(&mut self) {
        let Some(bounds) = self.screen_bounds else { return };
        if self.nest != NestMode::Active || self.edge.surface != SurfaceEdge::Ground {
            return;
        }
        let habits = self.manner.edge_habits();
        let mut s = self.screen();
        let mut changed = false;

        if bounds.bottom {
            let max_y = bounds.max.y - BOTTOM_FLOOR_MARGIN;
            if s.y > max_y {
                s.y = max_y;
                changed = true;
            }
        }
        if bounds.top && (habits.ceiling == CeilingMode::None || self.edge.dropped_edge == Some(SurfaceEdge::Ceiling)) {
            let min_y = bounds.min.y + CEILING_UPRIGHT_OFFSET;
            if s.y < min_y {
                s.y = min_y;
                changed = true;
            }
        }
        if bounds.left && (habits.wall == WallMode::None || self.edge.dropped_edge == Some(SurfaceEdge::LeftWall)) {
            let min_x = bounds.min.x + SIDE_UPRIGHT_MARGIN;
            if s.x < min_x {
                s.x = min_x;
                changed = true;
            }
        }
        if bounds.right && (habits.wall == WallMode::None || self.edge.dropped_edge == Some(SurfaceEdge::RightWall)) {
            let max_x = bounds.max.x - SIDE_UPRIGHT_MARGIN;
            if s.x > max_x {
                s.x = max_x;
                changed = true;
            }
        }
        if changed {
            self.at = to_ground(s);
        }
    }

    /// Blends wall-climbing, ceiling-hanging, clinging, or hovering pose deltas onto `pose`.
    pub(super) fn apply_edge_pose(&self, pose: &mut Pose) {
        if self.edge.blend <= 0.005 {
            return;
        }
        let morph = self.manner.morphology;
        let moving = smooth(4.0, 55.0, self.speed);
        let phase = self.edge.climb_phase;

        let target = if self.edge.hang > 0.5 {
            morphology::edge_hang(morph, phase, moving, self.edge.swing)
        } else if self.edge.cling > 0.5 {
            morphology::edge_cling(morph, phase, moving)
        } else if self.edge.hover > 0.5 {
            morphology::edge_hover(morph, phase, moving, self.breath)
        } else {
            morphology::edge_climb(morph, phase, moving, self.breath)
        };
        *pose = pose.lerp(&target, self.edge.blend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::Pet;
    use glam::dvec2;

    #[test]
    fn screen_bounds_only_flags_outer_physical_edges_across_multiple_monitors() {
        let single = [(dvec2(0.0, 0.0), dvec2(1440.0, 900.0))];
        let b = ScreenBounds::from_monitors(&single, dvec2(700.0, 450.0), 1.0).unwrap();
        assert!(b.left && b.right && b.top && b.bottom);

        // Two side-by-side monitors: right edge of left monitor and left edge of right monitor are open seams.
        // Left monitor is taller (1080px) than right monitor (800px, y=140..940).
        let dual = [(dvec2(0.0, 0.0), dvec2(1920.0, 1080.0)), (dvec2(1920.0, 140.0), dvec2(1440.0, 800.0))];
        // Pointer on left monitor at y=500 (overlaps right monitor): right edge is an open inner seam!
        let left_mid = ScreenBounds::from_monitors(&dual, dvec2(1900.0, 500.0), 1.0).unwrap();
        assert!(left_mid.left && !left_mid.right && left_mid.top && left_mid.bottom);
        // Pointer on left monitor at y=40 (above right monitor's top y=140): right edge IS an outer bezel!
        let left_top = ScreenBounds::from_monitors(&dual, dvec2(1900.0, 40.0), 1.0).unwrap();
        assert!(left_top.left && left_top.right);
        // Pointer on right monitor at y=500: left edge is an open inner seam, right edge is an outer bezel!
        let right_mid = ScreenBounds::from_monitors(&dual, dvec2(1940.0, 500.0), 1.0).unwrap();
        assert!(!right_mid.left && right_mid.right && right_mid.top && right_mid.bottom);
    }

    #[test]
    fn edge_habits_resolve_species_overrides_and_morphology_defaults() {
        let open = |name: &str| Pet::open(std::path::Path::new("examples/pets").join(name).as_path()).unwrap();
        let cat = Pet::built_in("black").unwrap().manner.edge_habits();
        assert_eq!((cat.wall, cat.ceiling, cat.idle), (WallMode::Climb, CeilingMode::Crawl, EdgeIdle::Stay));

        let shiba = open("shiba").manner.edge_habits();
        assert_eq!((shiba.wall, shiba.ceiling), (WallMode::None, CeilingMode::None));

        let slime = open("slime").manner.edge_habits();
        assert_eq!((slime.wall, slime.ceiling, slime.idle), (WallMode::Cling, CeilingMode::Cling, EdgeIdle::Stay));

        let bird = open("bluebird").manner.edge_habits();
        assert_eq!((bird.wall, bird.ceiling, bird.idle), (WallMode::Hover, CeilingMode::Hover, EdgeIdle::Hover));

        let penguin = open("penguin").manner.edge_habits();
        assert_eq!((penguin.wall, penguin.ceiling), (WallMode::None, CeilingMode::None));

        let rabbit = open("rabbit").manner.edge_habits();
        assert_eq!((rabbit.wall, rabbit.ceiling), (WallMode::None, CeilingMode::None));

        let monkey = Pet::from_toml(
            "monkey",
            "format = 2\nmorphology = \"biped\"\nname = \"Monkey\"\n[colors]\nfur = \"#8B5A2B\"\nline = \"#3A2010\"\neye = \"#222222\"\nlid = \"#5A3A1B\"\n[habits]\nwall = \"climb\"\nceiling = \"hang\"\nedge_idle = \"drop\"\nedge_drop_after = 4.0\n",
        )
        .unwrap()
        .manner
        .edge_habits();
        assert_eq!((monkey.wall, monkey.ceiling, monkey.idle), (WallMode::Climb, CeilingMode::Hang, EdgeIdle::Drop));
        assert!((monkey.drop_after - 4.0).abs() < 1e-4);
    }
}
