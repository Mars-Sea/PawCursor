//! Pointer travel, steering and foot cadence are distinct. In particular, the
//! velocity created by changing sides must never feed back into steering.
use super::*;
use crate::pet::EdgeSide;

impl Cat {
    pub(super) fn track(&mut self, delta: Vec2, dt: f32) {
        let screen = to_screen(delta, 0.0);
        let travel = screen.length();
        // A nudge after the cat has settled starts at its current stance,
        // rather than sending it back to the direction of the previous chase.
        if self.is_repositioning() && travel > 0.15 && !self.resting() {
            self.way = self.heading;
            self.trail = Vec2::ZERO;
        }
        let rate = travel / dt.max(0.0001);
        self.pace = ease(self.pace, rate.min(MAX_SPEED), if rate > self.pace { 22.0 } else { 10.0 }, dt);
        self.pointer_vel = self.pointer_vel.lerp(delta / dt.max(0.0001), 1.0 - (-30.0 * dt).exp());
        // A short stroke in screen space rejects jitter equally along both axes.
        self.trail = (self.trail * (-6.0 * dt).exp() + screen).clamp_length_max(10.0);
        if self.trail.length() > 3.5 {
            self.way = to_ground(self.trail).to_angle();
        }
    }

    fn steer(&mut self, goal: f32, rate: f32, dt: f32) {
        let mut error = wrap(goal - self.heading);
        // Commit to one arc across the angle discontinuity. Prefer showing
        // the face on a horizontal reversal, even with a noisy Y sample.
        if error.abs() > 2.67 && self.turn_side == 0.0 {
            self.turn_side = if self.heading.cos().abs() > 0.25 { self.heading.cos().signum() } else { error.signum() };
        }
        if error.abs() < 1.1 {
            self.turn_side = 0.0;
        }
        if self.turn_side != 0.0 && error.abs() > 2.15 && error.signum() != self.turn_side {
            error += self.turn_side * TAU;
        }
        let wanted = (error * rate).clamp(-rate, rate);
        self.yaw_rate = ease(self.yaw_rate, wanted, 38.0, dt);
        let step = self.yaw_rate * dt;
        if step * error >= 0.0 && step.abs() >= error.abs() {
            self.heading = wrap(goal);
            self.yaw_rate = 0.0;
        } else {
            self.heading = wrap(self.heading + step);
        }
    }

    pub(super) fn pursuit_cap(&self) -> f32 {
        let s = self.follow_speed;
        let sprint = (self.pace * 1.15 - 1200.0).clamp(0.0, 600.0);
        (1200.0 + sprint * s.min(1.0)) * s * s * s.min(1.0).sqrt()
    }

    /// Screen-space travel toward the desired stance, shared by ground and bezel.
    /// At 100% the old post-animation gallop closed 17.5% of the gap per 60 Hz tick.
    /// Convert that fraction to a time constant so higher refresh rates feel the same.
    pub(super) fn pursuit_step(&self, lag: f32, facing_error: f32, dt: f32) -> f32 {
        let s = self.follow_speed;
        let scale = s * s;
        let rate = -60.0 * 0.825_f32.ln() * scale * s.max(1.0);
        let launch = mix(1.0, 0.25, smooth(0.45, 1.45, facing_error.abs()));
        // Give slow pets room to trail. Even a sustained sweep across monitors
        // must eventually raise the speed budget enough to keep up.
        let cap = self.pursuit_cap() + (lag - 360.0).max(0.0) + (lag - 700.0).max(0.0) * 3.0;
        (lag * (1.0 - (-rate * dt).exp())).min(cap * dt) * launch
    }

    /// Keep walking until close enough to settle into the idle stance.
    pub(super) fn trailing_pointer(&self) -> bool {
        // At the top it cannot get any nearer to the pointer, and has arrived.
        let kept_off = self.edge.side == Some(EdgeSide::Ceiling);
        if self.resting()
            || self.stays()
            || self.chasing_yarn()
            || self.on_edge()
            || kept_off
            || self.nest != NestMode::Active
        {
            return false;
        }
        let offset = self.pointer - self.at;
        let dist = offset.length();
        let reach = self.manner.motion.follow_distance;
        if dist <= reach {
            return false;
        }
        let screen_lag = to_screen(offset, 0.0).length() * (1.0 - reach / dist);
        screen_lag > 12.0
    }

    pub(super) fn follow(&mut self, dt: f32) {
        let before = self.at;
        let chasing = self.chasing_yarn();
        let target = if chasing { self.chase_target() } else { self.edge_target(self.chase_target()) };
        let gap = target - self.at;
        let dist = gap.length();
        let reach = if chasing { 24.0 } else { self.manner.motion.follow_distance };
        let pull = (dist - reach).max(0.0);
        let screen_dist = to_screen(gap, 0.0).length();
        let screen_lag = if dist > 1e-4 { screen_dist * (pull / dist) } else { 0.0 };
        let resting = self.resting() && !chasing;
        let trailing = !chasing && !resting && !self.stays() && screen_lag > 20.0;
        if trailing {
            self.way = gap.to_angle();
        }
        let side = if self.way.cos() < -0.01 { 1.0 } else { -1.0 };
        let face = FRAC_PI_2 + side * 0.65;
        let stopped = !chasing && !trailing && (self.still > 0.46 || self.loading > 0.1);
        let calling = self.meow.is_some() && self.pace < 25.0 && !chasing && !trailing;
        let goal = if matches!(self.act, Some((Act::Stretch, _))) {
            FRAC_PI_2 + side * 1.05
        } else if (self.aims() || chasing || trailing) && dist > 4.0 {
            gap.to_angle()
        } else if calling {
            FRAC_PI_2 + side * 0.22
        } else if stopped {
            self.faces_wall().unwrap_or(face)
        } else {
            self.way
        };
        if !self.stays() || matches!(self.act, Some((Act::Stretch, _))) {
            let s = self.follow_speed;
            let turn_boost = if s > 1.0 { 1.0 + (s - 1.0) * 0.6 } else { 1.0 };
            let rate = if self.aims() || calling || chasing || trailing {
                19.0
            } else if stopped {
                5.5
            } else {
                // A vertical stroke crosses the same projected body length sooner.
                // At walking pace, pivot promptly, then ease into the last steps.
                let projected = to_screen(dir(goal), 0.0).length();
                let turn = smooth(1.2, 2.2, wrap(goal - self.heading).abs());
                let walking = mix(1.55, 5.8, turn) / projected;
                mix(walking, 17.0, smooth(95.0, 290.0, self.pace))
            };
            self.steer(goal, rate * turn_boost * self.manner.motion.turn_speed, dt);
        } else {
            self.yaw_rate = 0.0;
        }
        if !resting && !self.stays() {
            // Pull only when the target has cleared the nose. Inside reach,
            // give the cat time to pivot and step aside instead of backing up.
            let s = self.follow_speed;
            if chasing {
                // Toy play has its own sprint limit.
                let slow = ((1.0 - s) / 0.6).clamp(0.0, 1.0);
                let scale = if s < 1.0 { 0.045_f32.powf(slow) } else { s * s };
                let rate = 11.0 * scale.clamp(0.45, 1.8);
                let cap = if s < 1.0 {
                    let walk = 170.0 * 5.7_f32.powf(1.0 - slow) + (screen_lag - 700.0).max(0.0) * (0.16 * s);
                    (walk * 1.45).min(980.0)
                } else {
                    980.0 * s
                };
                let desired = gap.normalize_or_zero() * pull * (1.0 - (-rate * dt).exp());
                let step = desired.clamp_length_max(cap * dt);
                self.at += step;
            } else {
                let step = self.pursuit_step(screen_lag, wrap(gap.to_angle() - self.heading), dt);
                if screen_lag > 0.0 {
                    self.at += gap * (step / screen_dist);
                }
                // Local stance adjustments must not drag a distant pet toward the cursor.
                let orbit_weight = 1.0 - smooth(8.0, 24.0, screen_lag);
                if orbit_weight > 0.001 {
                    let orbit =
                        stopped || calling || (self.pace < 130.0 && self.yaw_rate.abs() > 0.8 && self.still < 0.05);
                    let angle = if orbit { self.heading } else { self.way };
                    let mut residual = target - self.at - dir(angle) * reach;
                    // A grounded pet below the top must not back out of the edge
                    // zone while it is still facing up. Match edge_target's offset.
                    if self.edge.side == Some(EdgeSide::Ceiling) {
                        residual.y = target.y - self.at.y - reach * edge::TOP_REACH;
                    }
                    // A little clearance for the pointer during a fast horizontal pivot.
                    if !orbit && self.way.sin().abs() < 0.25 && self.turn_side != 0.0 {
                        residual.y -= self.heading.sin().max(0.0) * 13.0;
                    }
                    let orbit_scale = s.max(0.5);
                    let limit =
                        if stopped || calling { 225.0 } else { mix(165.0, 28.0, smooth(80.0, 360.0, self.pace)) }
                            * orbit_scale;
                    let shift = residual * (1.0 - (-14.0 * orbit_scale * dt).exp()) * orbit_weight;
                    self.at += shift.clamp_length_max(limit * dt);
                }
            }
        }
        // Before the speed is known, or it would walk on the spot against a wall.
        self.clamp_ground_to_edges();
        let instant = (self.at - before) / dt.max(0.0001);
        self.vel = self.vel.lerp(instant.clamp_length_max(MAX_SPEED), 1.0 - (-24.0 * dt).exp());
        self.vel_lag.step(self.vel, 300.0, 17.0, dt);
        self.speed = to_screen(self.vel, 0.0).length();
        if self.speed < 0.8 {
            self.speed = 0.0;
        }
        let was_running = self.running;
        if self.speed > 180.0 {
            self.run_hold += dt;
            self.running |= self.run_hold > 0.04;
        } else {
            self.run_hold = 0.0;
            if self.speed < 120.0 {
                self.running = false;
            }
        }
        if was_running != self.running && self.manner.habits.gait == Gait::Step && self.speed > 15.0 {
            self.match_footfalls();
        }
        self.run_blend = ease(self.run_blend, f32::from(self.running), 16.0, dt);
        let alignment = self.vel.normalize_or_zero().dot(dir(self.heading));
        let travel = if alignment < -0.35 {
            -1.0
        } else if alignment.abs() < 0.35 {
            0.0
        } else {
            1.0
        };
        self.stride = (self.stride + travel * dt * self.stride_rate()).rem_euclid(1.0);
        let h = dt / 4.0;
        for _ in 0..4 {
            let acc = (self.yaw_rate.clamp(-8.0, 8.0) - self.yaw_lag) * 210.0 - self.yaw_lag_vel * 13.0;
            self.yaw_lag_vel += acc * h;
            self.yaw_lag += self.yaw_lag_vel * h;
        }
    }

    fn match_footfalls(&mut self) {
        // Preserve the support feet when switching between four-beat and rotary gaits.
        let mut best = f32::INFINITY;
        for i in 0..24 {
            let phase = i as f32 / 24.0;
            let pose = if self.running { pose::gallop(phase, 1.0) } else { pose::walk(phase, 1.3) };
            let error: f32 = pose
                .paws
                .iter()
                .zip(self.pose.paws)
                .map(|(foot, now)| {
                    let d = *foot - now;
                    d.z * d.z + 3.0 * d.y * d.y
                })
                .sum();
            if error < best {
                best = error;
                self.stride = phase;
            }
        }
    }
}
