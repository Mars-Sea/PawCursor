//! An independent, interactive desktop toy (default: coral yarn ball) with
//! 2.5D bounce physics, screen-edge rebounds, cursor grab/throw/nudge, and
//! playful pet chasing & paw batting.
//!
//! Positions (`pos`) and velocities (`velocity`) live in screen-space cat units
//! (the same space as `Cat::screen()` and `Input::pointer`), completely
//! decoupled from the pet's skeletal paws so fast movement never jerks the toy.
use super::*;

const GRAVITY: f32 = 680.0;
const BALL_RADIUS: f32 = 10.5;
const GRAB_RADIUS: f32 = 24.0;
const CURSOR_HIT_RADIUS: f32 = 16.5;
const PET_BAT_RADIUS: f32 = 34.0;
const PET_NUDGE_RADIUS: f32 = 22.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Yarn {
    /// World screen-space ground position (cat units).
    pub pos: Vec2,
    /// Height above the desk ground (>= 0).
    pub height: f32,
    /// Rolling rotation angle (radians).
    pub angle: f32,
    /// Smooth appear opacity (`0..1`).
    pub opacity: f32,
    /// 2D screen-space velocity (cat units / sec).
    pub velocity: Vec2,
    /// Vertical velocity (cat units / sec).
    rise: f32,
    /// True while grabbed under the user's cursor.
    pub held: bool,
    /// Cooldown between pet paw bats / nudges.
    bat_cooldown: f32,
    /// Brief grace period after a throw/flick so residual throw `pace` doesn't cancel the chase.
    launch_grace: f32,
    /// Remaining playful chase-and-bat rallies.
    pub(super) rallies: u8,
    /// Countdown until the idle pet trots over to bat a nearby resting ball.
    idle_play: f32,
    /// True while the pet is actively chasing the ball instead of the cursor.
    pub chasing: bool,
}

impl Yarn {
    /// True while the toy is moving, airborne, held, fading in, or being chased.
    pub fn is_active(self) -> bool {
        self.held
            || self.chasing
            || self.velocity.length_squared() > 1.0
            || self.height > 0.1
            || self.opacity < 0.99
    }
}

impl Cat {
    /// Sets the playable screen-space bounds (in cat units) for wall rebounds.
    pub fn set_bounds(&mut self, min: Vec2, max: Vec2) {
        if max.x > min.x + 40.0 && max.y > min.y + 40.0 {
            self.desk_bounds = Some((min, max));
        }
    }

    /// True when the pet's movement & paw targeting are currently locked onto the ball.
    pub(super) fn chasing_yarn(&self) -> bool {
        self.yarn.is_some_and(|y| y.chasing && !y.held) && self.nest == NestMode::Active
    }

    /// World ground target the pet should follow / aim at right now.
    pub(super) fn chase_target(&self) -> Vec2 {
        if let Some(yarn) = self.yarn
            && yarn.chasing
            && !yarn.held
            && self.nest == NestMode::Active
        {
            to_ground(yarn.pos)
        } else {
            self.pointer
        }
    }

    /// World ground target the pet's eyes & head should watch.
    pub(super) fn gaze_target(&self) -> (Vec2, Vec2) {
        if let Some(yarn) = self.yarn
            && self.nest == NestMode::Active
            && (yarn.chasing || yarn.held || yarn.velocity.length() > 35.0 || yarn.height > 3.0)
        {
            return (to_ground(yarn.pos), to_ground(yarn.velocity));
        }
        (self.pointer, self.pointer_vel)
    }

    /// Spawns (if needed) and playfully tosses the standalone toy with initial velocity `vel`
    /// (in screen-space cat units/sec) so the pet immediately sprints after it.
    pub fn toss_yarn(&mut self, from: Option<Vec2>, vel: Vec2) {
        if !self.yarn_enabled || self.feedback().prop == crate::pet::Prop::Off {
            return;
        }
        let origin = self.clamp_to_bounds(from.unwrap_or_else(|| {
            self.yarn.map_or_else(|| self.screen() + vec2(36.0, 8.0), |y| y.pos)
        }));
        let yarn = self.yarn.get_or_insert(Yarn {
            pos: origin,
            opacity: 1.0,
            idle_play: 6.0,
            ..Default::default()
        });
        yarn.pos = origin;
        yarn.height = yarn.height.max(12.0);
        yarn.velocity = vel.clamp_length_max(980.0);
        yarn.rise = (130.0 + yarn.velocity.length() * 0.16).min(230.0);
        yarn.held = false;
        yarn.rallies = 3;
        yarn.launch_grace = 0.45;
        yarn.chasing = self.nest == NestMode::Active;
        yarn.bat_cooldown = 0.25;
        yarn.opacity = yarn.opacity.max(0.85);
    }

    fn clamp_to_bounds(&self, pos: Vec2) -> Vec2 {
        if let Some((min, max)) = self.desk_bounds {
            pos.clamp(min + Vec2::splat(BALL_RADIUS), max - Vec2::splat(BALL_RADIUS))
        } else {
            pos
        }
    }

    /// Step 1 (before `follow`): spawn/despawn, mouse grab/throw/swipe, free 2.5D physics,
    /// wall rebounds, and chase activation.
    pub(super) fn update_yarn(&mut self, dt: f32, input: Input, prev_held_left: bool) {
        if self.feedback().prop == crate::pet::Prop::Off || !self.yarn_enabled {
            self.yarn = None;
            return;
        }

        // Spawn once when enabled and persist on the desk until toggled off.
        if self.yarn.is_none() {
            let cat_pos = self.screen();
            let preferred = cat_pos + vec2(62.0, 12.0);
            let mut spawn = self.clamp_to_bounds(preferred);
            if (spawn - cat_pos).length() < 34.0 {
                spawn = self.clamp_to_bounds(cat_pos + vec2(-62.0, 12.0));
            }
            self.yarn = Some(Yarn {
                pos: spawn,
                height: 30.0,
                rise: 45.0,
                velocity: vec2(24.0, 0.0),
                opacity: 0.0,
                idle_play: 4.5,
                ..Default::default()
            });
        }

        let bounds = self.desk_bounds;
        let ptr = to_screen(self.pointer, 0.0);
        let ptr_vel = to_screen(self.pointer_vel, 0.0);
        let cat_pos = self.screen();
        let just_pressed = input.buttons[0] && !prev_held_left;
        let user_busy = self.pace > 95.0
            || input.buttons.contains(&true)
            || input.scroll.abs() > 1e-3
            || input.shake.is_some();
        let can_chase = self.nest == NestMode::Active
            && !self.stays()
            && !self.on_edge()
            && self.ball < 0.1
            && self.dizzy < 0.1
            && self.fall < 0.1
            && self.loading < 0.1;
        let sit_after = self.manner.habits.sit_after;
        let still = self.still;
        let pace = self.pace;
        let next_idle_wait = mix(6.5, 12.0, self.roll_dice());

        let Some(yarn) = self.yarn.as_mut() else { return };
        yarn.opacity = (yarn.opacity + dt * 6.0).min(1.0);
        yarn.bat_cooldown = (yarn.bat_cooldown - dt).max(0.0);
        yarn.launch_grace = (yarn.launch_grace - dt).max(0.0);

        // 1. Direct mouse grab on left press near the ball.
        if just_pressed && (ptr - yarn.pos).length() <= GRAB_RADIUS && yarn.height < 42.0 {
            yarn.held = true;
            yarn.chasing = false;
            yarn.rallies = 0;
            yarn.launch_grace = 0.0;
            yarn.rise = 0.0;
        }

        if yarn.held {
            if input.buttons[0] {
                let prev = yarn.pos;
                let target = if let Some((min, max)) = bounds {
                    ptr.clamp(min + Vec2::splat(BALL_RADIUS), max - Vec2::splat(BALL_RADIUS))
                } else {
                    ptr
                };
                yarn.pos = yarn.pos.lerp(target, 1.0 - (-34.0 * dt).exp());
                let step = yarn.pos - prev;
                yarn.height = ease(yarn.height, 14.0, 18.0, dt);
                yarn.velocity = ptr_vel.clamp_length_max(980.0);
                yarn.angle += step.x / 9.5 + step.y / 24.0;
                yarn.bat_cooldown = 0.22;
                return;
            } else {
                // Released: throw with cursor momentum, or playful pop-kick on a stationary click.
                yarn.held = false;
                if yarn.velocity.length() < 65.0 {
                    let away = (yarn.pos - cat_pos).normalize_or_zero();
                    let kick_dir = if away.length_squared() > 0.1 { away } else { vec2(1.0, -0.2).normalize() };
                    yarn.velocity = kick_dir * 240.0;
                    yarn.rise = 155.0;
                } else {
                    yarn.rise = (95.0 + yarn.velocity.length() * 0.20).min(240.0);
                }
                yarn.rallies = 3;
                yarn.launch_grace = 0.45;
                yarn.bat_cooldown = 0.22;
            }
        } else {
            // 2. Cursor swipe / flick through the ball kicks it physically.
            let ptr_speed = ptr_vel.length();
            if (ptr - yarn.pos).length() < CURSOR_HIT_RADIUS && yarn.height < 26.0 && ptr_speed > 60.0 {
                let push = ptr_vel.clamp_length_max(780.0);
                if (yarn.velocity - push).length() > 45.0 {
                    yarn.velocity = yarn.velocity * 0.2 + push * 0.88;
                    yarn.rise = yarn.rise.max((55.0 + push.length() * 0.14).min(170.0));
                    yarn.rallies = yarn.rallies.max(2);
                    yarn.launch_grace = 0.45;
                    yarn.bat_cooldown = yarn.bat_cooldown.max(0.16);
                }
            }
        }

        // 3. Free 2.5D gravity, bounce, rolling friction, and screen-edge rebounds.
        yarn.rise -= GRAVITY * dt;
        yarn.height += yarn.rise * dt;
        if yarn.height < 0.0 {
            yarn.height = 0.0;
            if yarn.rise.abs() > 28.0 {
                yarn.rise = -yarn.rise * 0.56;
                yarn.velocity *= 0.90;
            } else {
                yarn.rise = 0.0;
            }
        }

        yarn.pos += yarn.velocity * dt;

        if let Some((min, max)) = bounds {
            let lo = min + Vec2::splat(BALL_RADIUS);
            let hi = max - Vec2::splat(BALL_RADIUS);
            if yarn.pos.x < lo.x {
                yarn.pos.x = lo.x;
                yarn.velocity.x = yarn.velocity.x.abs() * 0.78;
                yarn.rise = yarn.rise.max((yarn.velocity.x.abs() * 0.16).min(95.0));
            } else if yarn.pos.x > hi.x {
                yarn.pos.x = hi.x;
                yarn.velocity.x = -yarn.velocity.x.abs() * 0.78;
                yarn.rise = yarn.rise.max((yarn.velocity.x.abs() * 0.16).min(95.0));
            }
            if yarn.pos.y < lo.y {
                yarn.pos.y = lo.y;
                yarn.velocity.y = yarn.velocity.y.abs() * 0.78;
            } else if yarn.pos.y > hi.y {
                yarn.pos.y = hi.y;
                yarn.velocity.y = -yarn.velocity.y.abs() * 0.78;
            }
        }

        let drag = if yarn.height > 0.5 { 0.28 } else { 1.45 };
        yarn.velocity *= (-drag * dt).exp();
        if yarn.height == 0.0 && yarn.velocity.length() < 3.5 {
            yarn.velocity = Vec2::ZERO;
        }
        yarn.angle += yarn.velocity.x * dt / 9.5 + yarn.velocity.y * dt / 24.0;

        // 4. Decide whether the pet should chase the ball (user cursor always keeps priority).
        let active_user = (yarn.launch_grace <= 0.0 && user_busy)
            || input.buttons.contains(&true)
            || input.scroll.abs() > 1e-3
            || input.shake.is_some();
        if active_user || !can_chase {
            yarn.chasing = false;
            if (yarn.launch_grace <= 0.0 && pace > 140.0) || !can_chase {
                yarn.rallies = 0;
            }
        } else if yarn.rallies > 0 {
            yarn.chasing = true;
        } else if still > 2.6
            && still < (sit_after - 0.5).max(3.0)
            && yarn.velocity.length() < 10.0
            && (yarn.pos - cat_pos).length() < 260.0
        {
            yarn.idle_play -= dt;
            if yarn.idle_play <= 0.0 {
                yarn.rallies = 2;
                yarn.chasing = true;
                yarn.idle_play = next_idle_wait;
            }
        } else {
            yarn.chasing = false;
        }
    }

    /// Step 2 (after `follow`): pet paw-bats the ball when chasing, or nudges it
    /// physically when walking/running past it.
    pub(super) fn interact_yarn(&mut self) {
        if self.nest != NestMode::Active || self.ball > 0.1 || self.dizzy > 0.1 || self.fall > 0.1 {
            return;
        }
        let Some(yarn) = self.yarn else { return };
        if yarn.held || yarn.bat_cooldown > 0.0 {
            return;
        }

        let cat_pos = self.screen();
        let to_ball = yarn.pos - cat_pos;
        let dist = to_ball.length();

        if yarn.chasing && yarn.height < 28.0 && dist < PET_BAT_RADIUS {
            let local = self.local(to_ground(yarn.pos));
            let mask = if local.x >= 0.0 { 1 } else { 2 };
            if !matches!(self.act, Some((Act::Paw(_), _))) {
                self.begin(Act::Paw(mask));
                self.paw_speed = 1.25;
                self.body.kick(|p| p.squash -= 0.07 * self.manner.motion.bounce);
            }
            self.impact = self.impact.max(0.85);

            // Bat away from the pet, gently steered toward screen center so it stays in play.
            let mut bat_dir = to_ball.normalize_or_zero();
            if bat_dir.length_squared() < 0.1 {
                bat_dir = dir(self.heading);
            }
            if let Some((min, max)) = self.desk_bounds {
                let center = (min + max) * 0.5;
                let to_center = (center - yarn.pos).normalize_or_zero();
                let edge_x = (yarn.pos.x - min.x).min(max.x - yarn.pos.x);
                let edge_y = (yarn.pos.y - min.y).min(max.y - yarn.pos.y);
                let near_edge = 1.0 - smooth(24.0, 120.0, edge_x.min(edge_y));
                bat_dir = (bat_dir + to_center * (0.28 + 0.95 * near_edge)).normalize_or_zero();
            }
            // Add a playful slight lateral curve.
            let curve = mix(-0.42, 0.42, self.roll_dice());
            bat_dir = Vec2::from_angle(curve).rotate(bat_dir);

            let speed = mix(270.0, 390.0, self.roll_dice());
            let rise = mix(115.0, 165.0, self.roll_dice());
            if let Some(y) = self.yarn.as_mut() {
                y.velocity = bat_dir * speed;
                y.rise = rise;
                y.rallies = y.rallies.saturating_sub(1);
                y.bat_cooldown = 0.58;
                if y.rallies == 0 {
                    y.chasing = false;
                }
            }
        } else if !yarn.chasing && yarn.height < 22.0 && self.speed > 45.0 && dist < PET_NUDGE_RADIUS {
            let cat_vel = to_screen(self.vel, 0.0).clamp_length_max(480.0);
            if let Some(y) = self.yarn.as_mut() {
                y.velocity = y.velocity * 0.25 + cat_vel * 0.75;
                y.rise = y.rise.max(68.0);
                y.bat_cooldown = 0.28;
            }
        }
    }
}
