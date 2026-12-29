//! Morphology drivers: maps abstract behavioral semantics (standing, walking,
//! running, hopping, sitting, sleeping, slapping, falling) to 3D spring poses
//! for each supported skeletal archetype (`Quadruped`, `Biped`, `Avian`, `Blob`).

use crate::pet::Morphology;
use crate::pose::{self, Pose, deg, hermite};
use glam::{Vec3, vec2, vec3};
use std::f32::consts::{PI, TAU};

/// Which paw slots (`0..4`) are ground-contacting feet eligible for world-pinned micro-steps.
pub fn ground_paw_indices(morphology: Morphology) -> &'static [usize] {
    match morphology {
        Morphology::Quadruped => &[0, 1, 2, 3],
        Morphology::Biped | Morphology::Avian => &[2, 3],
        Morphology::Blob => &[],
    }
}

/// Whether this morphology takes flight during fast movement (lifting off ground & tucking feet).
pub fn flies_when_running(morphology: Morphology) -> bool {
    matches!(morphology, Morphology::Avian)
}

pub fn stand(morphology: Morphology) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::stand(),
        Morphology::Biped => biped_stand(),
        Morphology::Avian => avian_stand(),
        Morphology::Blob => blob_stand(),
    }
}

pub fn sit(morphology: Morphology, side: f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::sit(side),
        Morphology::Biped => biped_sit(side),
        Morphology::Avian => avian_sit(side),
        Morphology::Blob => blob_sit(),
    }
}

pub fn loaf(morphology: Morphology, side: f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::loaf(side),
        Morphology::Biped => biped_loaf(side),
        Morphology::Avian => avian_loaf(side),
        Morphology::Blob => blob_loaf(),
    }
}

pub fn sleep(morphology: Morphology, side: f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::sleep(side),
        Morphology::Biped => biped_sleep(side),
        Morphology::Avian => avian_sleep(side),
        Morphology::Blob => blob_sleep(),
    }
}

pub fn stretch(morphology: Morphology) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::stretch(),
        Morphology::Biped => biped_stretch(),
        Morphology::Avian => avian_stretch(),
        Morphology::Blob => blob_stretch(),
    }
}

pub fn ball(morphology: Morphology) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::ball(),
        Morphology::Biped => biped_ball(),
        Morphology::Avian => avian_ball(),
        Morphology::Blob => blob_ball(),
    }
}

pub fn fallen_toward(morphology: Morphology, side: f32, phase: impl Fn(f32) -> f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::fallen_toward(side, phase),
        Morphology::Biped => biped_fallen_toward(side, phase),
        Morphology::Avian => avian_fallen_toward(side, phase),
        Morphology::Blob => blob_fallen_toward(side, phase),
    }
}

pub fn walk(morphology: Morphology, phase: f32, stride_scale: f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::walk(phase, stride_scale),
        Morphology::Biped => biped_walk(phase, stride_scale),
        Morphology::Avian => avian_walk(phase, stride_scale),
        Morphology::Blob => blob_hop(phase, stride_scale, false),
    }
}

pub fn run(morphology: Morphology, phase: f32, stride_scale: f32) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::gallop(phase, stride_scale),
        Morphology::Biped => biped_run(phase, stride_scale),
        Morphology::Avian => avian_fly(phase, stride_scale),
        Morphology::Blob => blob_hop(phase, stride_scale, true),
    }
}

pub fn hop(morphology: Morphology, phase: f32, stride_scale: f32, fast: bool) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::hop(phase, stride_scale, fast),
        Morphology::Biped => biped_hop(phase, stride_scale, fast),
        Morphology::Avian => avian_walk(phase, stride_scale * if fast { 1.35 } else { 1.0 }),
        Morphology::Blob => blob_hop(phase, stride_scale, fast),
    }
}

pub fn paw_slap(morphology: Morphology, mask: u8, u: f32, target: Vec3) -> Pose {
    match morphology {
        Morphology::Quadruped => pose::paw_slap(mask, u, target),
        Morphology::Biped => biped_slap(mask, u, target),
        Morphology::Avian => avian_slap(mask, u, target),
        Morphology::Blob => blob_slap(mask, u, target),
    }
}

/// Tree/wall-climbing and upside-down ceiling-crawling pose.
pub fn edge_climb(morphology: Morphology, phase: f32, moving: f32, breath: f32) -> Pose {
    let mut p = stand(morphology);
    let cyc = (phase * TAU).sin();
    let alt = ((phase + 0.5) * TAU).sin();
    let lift_a = (phase * TAU).cos().max(0.0) * moving;
    let lift_b = ((phase + 0.5) * TAU).cos().max(0.0) * moving;

    match morphology {
        Morphology::Quadruped => {
            // Hug torso snugly against the wall/ceiling and reach limbs wide along it.
            p.pelvis.y = 19.5 + cyc * 1.4 * moving;
            p.chest.y = 20.5 - cyc * 1.4 * moving;
            p.head.y = 30.5 + breath.sin() * 0.8;
            p.head.z = 33.5;
            p.head_pitch = deg(-14.0);
            p.head_roll = cyc * deg(7.0) * moving;
            p.pelvis.x = cyc * 2.2 * moving;
            p.chest.x = -cyc * 2.2 * moving;

            let stride = 11.5 * moving;
            // Front left & back right move together in an energetic climbing rhythm.
            p.paws[0] = vec3(10.5, lift_a * 4.5, 19.0 + cyc * stride);
            p.paws[1] = vec3(-10.5, lift_b * 4.5, 19.0 + alt * stride);
            p.paws[2] = vec3(10.5, lift_b * 4.5, -18.5 + alt * stride);
            p.paws[3] = vec3(-10.5, lift_a * 4.5, -18.5 + cyc * stride);
            p.paw_curl = [0.35 + lift_a * 0.35, 0.35 + lift_b * 0.35, 0.35, 0.35];
            p.tail_lift = deg(-10.0) + breath.sin() * deg(6.0);
            p.tail_side = cyc * deg(18.0) * moving + (breath * 0.8).sin() * deg(10.0);
        }
        Morphology::Biped => {
            p.pelvis.y = 18.0;
            p.chest.y = 33.0;
            p.head.y = 46.0;
            p.head_pitch = deg(-10.0);
            let stride = 9.0 * moving;
            p.paws[0] = vec3(13.0, lift_a * 4.0 + 4.0, 16.0 + cyc * stride);
            p.paws[1] = vec3(-13.0, lift_b * 4.0 + 4.0, 16.0 + alt * stride);
            p.paws[2] = vec3(10.0, lift_b * 4.0, -10.0 + alt * stride);
            p.paws[3] = vec3(-10.0, lift_a * 4.0, -10.0 + cyc * stride);
            p.tail_side = cyc * deg(20.0) * moving;
        }
        Morphology::Avian => {
            p = edge_hover(morphology, phase, moving, breath);
        }
        Morphology::Blob => {
            p = edge_cling(morphology, phase, moving);
        }
    }
    p.shadow_alpha = 0.0;
    p
}

/// Two-handed / front-paw monkey-bar hanging & brachiating pose along the top bezel.
pub fn edge_hang(morphology: Morphology, phase: f32, moving: f32, swing: f32) -> Pose {
    let mut p = stand(morphology);
    let cyc = (phase * TAU).sin();
    let alt = ((phase + 0.5) * TAU).sin();
    let reach_a = (phase * TAU).cos().max(0.0) * moving;
    let reach_b = ((phase + 0.5) * TAU).cos().max(0.0) * moving;

    match morphology {
        Morphology::Quadruped | Morphology::Biped => {
            // Upright suspended torso hanging from high overhead gripping paws.
            p.pelvis = vec3(0.0, 11.0, -4.0);
            p.chest = vec3(0.0, 29.0, 1.0);
            p.head = vec3(0.0, 41.0, 8.0);
            p.head_pitch = deg(6.0);
            p.head_roll = -swing * 0.45;
            p.root_roll = swing;
            p.squash = 1.08;

            // Hands grip high at the top edge (~54 units) and swing hand-over-hand when moving.
            let hand_span = 11.0 * moving;
            p.paws[0] = vec3(11.5 + cyc * hand_span, 53.5 - reach_a * 6.0, 4.0 + cyc * 6.0 * moving);
            p.paws[1] = vec3(-11.5 + alt * hand_span, 53.5 - reach_b * 6.0, 4.0 + alt * 6.0 * moving);
            // Hind legs dangle relaxed underneath with playful kick/pendulum motion.
            let kick = cyc * 4.5 * moving + swing * 10.0;
            p.paws[2] = vec3(8.0 + swing * 6.0, -3.5 + (cyc * 3.0 * moving).max(0.0), -6.0 + kick);
            p.paws[3] = vec3(-8.0 + swing * 6.0, -3.5 + (alt * 3.0 * moving).max(0.0), -6.0 - kick);
            p.paw_curl = [0.65, 0.65, 0.15, 0.15];
            p.tail_lift = deg(-55.0);
            p.tail_side = swing * 1.4 + cyc * deg(16.0) * moving;
        }
        Morphology::Avian => {
            p = edge_hover(morphology, phase, moving, phase * TAU);
        }
        Morphology::Blob => {
            p = edge_cling(morphology, phase, moving);
        }
    }
    p.shadow_alpha = 0.0;
    p
}

/// Squished adhesive cling & ooze-slide pose for slimes and soft-bodied creatures.
pub fn edge_cling(morphology: Morphology, phase: f32, moving: f32) -> Pose {
    let mut p = stand(morphology);
    let pulse = (phase * TAU).sin() * moving;
    p.squash = (0.80 + pulse * 0.08).clamp(0.72, 1.05);
    p.wobble = vec2(pulse * 2.5, pulse * 5.0);
    if morphology == Morphology::Quadruped {
        p.pelvis.y = 17.5;
        p.chest.y = 18.0;
        p.head.y = 26.5;
        for paw in &mut p.paws {
            paw.y = 0.0;
        }
    }
    p.shadow_alpha = 0.0;
    p
}

/// Graceful upright edge-hovering pose for birds and floating/gliding creatures.
pub fn edge_hover(morphology: Morphology, phase: f32, moving: f32, breath: f32) -> Pose {
    let mut p = if morphology == Morphology::Avian {
        avian_fly(phase, 0.9 + 0.35 * moving)
    } else {
        stand(morphology)
    };
    let bob = (breath * 1.6).sin() * 3.5;
    if morphology != Morphology::Avian {
        p.pelvis.y += 10.0 + bob;
        p.chest.y += 10.0 + bob;
        p.head.y += 10.0 + bob;
        for paw in &mut p.paws {
            paw.y += 8.0 + bob;
        }
        p.root_roll = (breath * 0.9).sin() * deg(6.0);
    }
    p.shadow_alpha = 0.25;
    p
}

// =============================================================================
// Biped (upright torso, 2 IK legs in paws[2..4], 2 arms/flippers in paws[0..2])
// =============================================================================

fn biped_stand() -> Pose {
    Pose {
        squash: 1.0,
        pelvis: vec3(0.0, 15.0, -1.5),
        chest: vec3(0.0, 34.5, 0.5),
        head: vec3(0.0, 52.5, 1.8),
        paws: [
            vec3(18.5, 22.0, 3.0),  // Left arm / flipper tip
            vec3(-18.5, 22.0, 3.0), // Right arm / flipper tip
            vec3(8.5, 0.0, 2.0),    // Left foot
            vec3(-8.5, 0.0, 2.0),   // Right foot
        ],
        tail_lift: deg(-20.0),
        tail_curl_up: deg(12.0),
        wing_flap: [deg(-55.0); 2],
        wing_sweep: [deg(0.0); 2],
        eye_open: 1.0,
        shadow_scale: 0.92,
        shadow_alpha: 1.0,
        ..Default::default()
    }
}

fn biped_sit(side: f32) -> Pose {
    Pose {
        pelvis: vec3(0.0, 9.5, -2.0),
        chest: vec3(0.0, 27.5, -0.5),
        head: vec3(0.0, 45.5, 1.5),
        head_pitch: deg(3.0),
        paws: [
            vec3(15.5, 16.5, 8.5),
            vec3(-15.5, 16.5, 8.5),
            vec3(9.5, 1.8, 15.0),
            vec3(-9.5, 1.8, 15.0),
        ],
        paw_curl: [0.1, 0.1, 0.45, 0.45],
        tail_lift: deg(-18.0),
        tail_side: deg(18.0 * side),
        tail_curl_side: deg(28.0 * side),
        wing_flap: [deg(-62.0); 2],
        wing_sweep: [deg(18.0); 2],
        eye_open: 0.96,
        shadow_scale: 0.95,
        shadow_alpha: 1.0,
        ..biped_stand()
    }
}

fn biped_loaf(side: f32) -> Pose {
    Pose {
        pelvis: vec3(0.0, 11.5, -10.5),
        chest: vec3(0.0, 18.0, 6.5),
        head: vec3(0.0, 33.0, 14.0),
        head_pitch: deg(-4.0),
        paws: [
            vec3(15.0, 10.0, 16.5),
            vec3(-15.0, 10.0, 16.5),
            vec3(9.0, 2.0, -18.0),
            vec3(-9.0, 2.0, -18.0),
        ],
        paw_curl: [0.25, 0.25, 0.5, 0.5],
        tail_lift: deg(-12.0),
        tail_side: deg(24.0 * side),
        wing_flap: [deg(-42.0); 2],
        wing_sweep: [deg(28.0); 2],
        eye_open: 0.78,
        shadow_scale: 1.06,
        shadow_alpha: 1.0,
        ..biped_stand()
    }
}

fn biped_sleep(side: f32) -> Pose {
    Pose {
        pelvis: vec3(0.0, 9.0, -5.0),
        chest: vec3(0.0, 15.0, 6.0),
        head: vec3(3.0 * side, 23.0, 15.0),
        head_yaw: deg(24.0 * side),
        head_pitch: deg(24.0),
        head_roll: deg(-14.0 * side),
        ear_pitch: [deg(14.0); 2],
        paws: [
            vec3(12.5, 7.0, 13.0),
            vec3(-12.5, 7.0, 13.0),
            vec3(9.0, 1.5, -10.0),
            vec3(-9.0, 1.5, -10.0),
        ],
        tail_side: deg(35.0 * side),
        wing_flap: [deg(-68.0); 2],
        wing_sweep: [deg(22.0); 2],
        eye_open: 0.08,
        shadow_scale: 1.05,
        shadow_alpha: 1.0,
        ..biped_stand()
    }
}

fn biped_stretch() -> Pose {
    Pose {
        squash: 1.12,
        pelvis: vec3(0.0, 17.0, -1.5),
        chest: vec3(0.0, 39.0, 0.0),
        head: vec3(0.0, 57.5, 1.0),
        head_pitch: deg(-16.0),
        paws: [
            vec3(17.0, 54.0, 5.0),
            vec3(-17.0, 54.0, 5.0),
            vec3(9.5, 0.0, 2.0),
            vec3(-9.5, 0.0, 2.0),
        ],
        wing_flap: [deg(52.0); 2],
        eye_happy: 0.75,
        ..biped_stand()
    }
}

fn biped_ball() -> Pose {
    Pose {
        squash: 0.88,
        pelvis: vec3(0.0, 15.0, -4.0),
        chest: vec3(0.0, 21.0, 4.0),
        head: vec3(0.0, 24.0, 9.0),
        head_pitch: deg(34.0),
        paws: [
            vec3(11.0, 18.0, 8.0),
            vec3(-11.0, 18.0, 8.0),
            vec3(7.0, 10.0, 5.0),
            vec3(-7.0, 10.0, 5.0),
        ],
        wing_flap: [deg(-72.0); 2],
        eye_open: 0.1,
        shadow_scale: 0.82,
        ..biped_stand()
    }
}

fn biped_fallen_toward(side: f32, phase: impl Fn(f32) -> f32) -> Pose {
    let kick = phase(7.5);
    Pose {
        root_roll: PI * side,
        pelvis: vec3(0.0, 15.0, -4.0),
        chest: vec3(0.0, 31.0, 0.0),
        head: vec3(0.0, 47.0, 3.0),
        head_pitch: deg(-12.0),
        paws: [
            vec3(24.0, 26.0 + kick.sin() * 4.0, 8.0),
            vec3(-24.0, 26.0 - kick.sin() * 4.0, 8.0),
            vec3(10.0, 10.0 + kick.sin() * 5.0, 8.0),
            vec3(-10.0, 10.0 - kick.sin() * 5.0, 8.0),
        ],
        wing_flap: [deg(20.0) + kick.sin() * 0.25, deg(20.0) - kick.sin() * 0.25],
        eye_open: 0.95,
        shadow_scale: 1.15,
        shadow_alpha: 0.9,
        ..biped_stand()
    }
}

fn biped_walk(phase: f32, stride_scale: f32) -> Pose {
    let mut p = biped_stand();
    let a = phase * TAU;
    let s = stride_scale.clamp(0.7, 1.5);
    let stride = 12.5 * s;

    // Alternating left (2) and right (3) foot arcs.
    for (idx, off, sx) in [(2usize, 0.0f32, 1.0f32), (3, 0.5, -1.0)] {
        let u = (phase + off).fract();
        let (dz, lift) = if u < 0.45 {
            let t = u / 0.45;
            ((-0.5 + t) * stride, (t * PI).sin() * 7.5 * s.min(1.2))
        } else {
            let t = (u - 0.45) / 0.55;
            ((0.5 - t) * stride, 0.0)
        };
        p.paws[idx] = vec3(sx * 8.5, lift, 2.0 + dz);
        p.paw_curl[idx] = (lift / 10.0).clamp(0.0, 0.6);
    }

    // Adorable waddle roll + subtle double-frequency vertical bob.
    let bob = (a * 2.0).cos().abs() * 2.4;
    let waddle = a.sin();
    p.root_roll = waddle * deg(8.0);
    p.pelvis.y += bob;
    p.chest.y += bob;
    p.head.y += bob * 1.05;
    p.chest.x = waddle * 1.4;
    p.head.x = waddle * 1.8;
    p.head_roll = -waddle * deg(4.5);

    // Counter-swinging arms/flippers for balance.
    p.paws[0] = vec3(19.5 + waddle.max(0.0) * 2.5, 22.5 + bob, 3.0 - waddle * 9.5 * s.min(1.2));
    p.paws[1] = vec3(-19.5 - (-waddle).max(0.0) * 2.5, 22.5 + bob, 3.0 + waddle * 9.5 * s.min(1.2));
    p.wing_flap = [deg(-46.0) + waddle * deg(14.0), deg(-46.0) - waddle * deg(14.0)];
    p.wing_sweep = [-waddle * deg(18.0), waddle * deg(18.0)];
    p.tail_side = -waddle * deg(14.0);
    p
}

fn biped_run(phase: f32, stride_scale: f32) -> Pose {
    let mut p = biped_stand();
    let a = phase * TAU;
    let s = stride_scale.clamp(0.85, 1.5);
    let stride = 18.0 * s;

    for (idx, off, sx) in [(2usize, 0.0f32, 1.0f32), (3, 0.5, -1.0)] {
        let u = (phase + off).fract();
        let (dz, lift) = if u < 0.52 {
            let t = u / 0.52;
            ((-0.5 + t) * stride, (t * PI).sin() * 12.5 * s.min(1.25))
        } else {
            let t = (u - 0.52) / 0.48;
            ((0.5 - t) * stride, 0.0)
        };
        p.paws[idx] = vec3(sx * 8.5, lift, 1.5 + dz);
        p.paw_curl[idx] = (lift / 12.0).clamp(0.0, 0.8);
    }

    let bounce = (a * 2.0).sin().abs() * 5.2;
    let swing = a.sin();
    p.root_pitch = deg(11.0);
    p.root_roll = swing * deg(7.5);
    p.squash = 1.0 + (a * 2.0).sin() * 0.07;
    p.pelvis.y += bounce;
    p.chest.y += bounce - 1.5;
    p.chest.z += 5.5;
    p.head.y += bounce - 2.0;
    p.head.z += 8.5;
    p.head_pitch = deg(-6.0);

    // Enthusiastic raised running arms / flapping flippers.
    p.paws[0] = vec3(22.5, 29.0 + bounce + swing * 5.0, -3.5 - swing * 12.0);
    p.paws[1] = vec3(-22.5, 29.0 + bounce - swing * 5.0, -3.5 + swing * 12.0);
    p.wing_flap = [deg(-10.0) + swing * deg(24.0), deg(-10.0) - swing * deg(24.0)];
    p.wing_sweep = [deg(-26.0) - swing * deg(16.0), deg(-26.0) + swing * deg(16.0)];
    p.shadow_scale = 0.86 - bounce * 0.015;
    p
}

fn biped_hop(phase: f32, stride_scale: f32, fast: bool) -> Pose {
    let mut p = biped_stand();
    let s = stride_scale.clamp(0.8, 1.45);
    let height = if fast { 17.0 } else { 10.5 } * s.min(1.25);
    let air = if phase < 0.65 { (phase / 0.65 * PI).sin() } else { 0.0 };
    let crouch = if phase >= 0.65 { ((phase - 0.65) / 0.35 * PI).sin() } else { 0.0 };
    let lift = air * height;
    p.pelvis.y += lift - crouch * 4.5;
    p.chest.y += lift - crouch * 5.0;
    p.head.y += lift - crouch * 5.5;
    p.squash = 1.0 + air * 0.12 - crouch * 0.14;
    for idx in [2, 3] {
        p.paws[idx].y += lift * 0.92;
        p.paws[idx].z += (air - 0.3) * 6.0;
    }
    p.paws[0].y += lift + air * 14.0;
    p.paws[1].y += lift + air * 14.0;
    p.wing_flap = [deg(-55.0) + air * deg(75.0); 2];
    p.shadow_scale = (0.92 - lift * 0.012).max(0.65);
    p
}

fn biped_slap(mask: u8, u: f32, target: Vec3) -> Pose {
    let mut p = biped_stand();
    let t = u.clamp(0.0, 1.0);
    let aim = vec3(target.x.clamp(-22.0, 22.0), 14.0, target.z.clamp(20.0, 42.0));
    let both = (mask & 0b11) == 0b11;

    if both {
        let lift = hermite(&[(0.0, 0.0, false), (0.26, 12.0, false), (0.42, 0.0, true), (1.0, 0.0, false)], t);
        p.pelvis.y += lift * 0.5;
        p.chest.y += lift * 0.6;
        p.head.y += lift * 0.7;
        p.squash = hermite(&[(0.0, 1.0, false), (0.26, 1.1, false), (0.42, 0.88, true), (1.0, 1.0, false)], t);
        for (idx, sx) in [(0usize, 1.0f32), (1, -1.0)] {
            p.paws[idx] = vec3(
                hermite(&[(0.0, sx * 18.5, false), (0.26, sx * 23.0, false), (0.42, aim.x + sx * 6.5, true), (1.0, sx * 18.5, false)], t),
                hermite(&[(0.0, 22.0, false), (0.26, 52.0, false), (0.42, aim.y, true), (0.60, aim.y, false), (1.0, 22.0, false)], t),
                hermite(&[(0.0, 3.0, false), (0.26, 8.0, false), (0.42, aim.z, true), (0.60, aim.z, false), (1.0, 3.0, false)], t),
            );
            p.wing_flap[idx] = hermite(&[(0.0, deg(-55.0), false), (0.26, deg(55.0), false), (0.42, deg(-12.0), true), (1.0, deg(-55.0), false)], t);
            p.wing_sweep[idx] = hermite(&[(0.0, 0.0, false), (0.42, deg(52.0), true), (0.60, deg(45.0), false), (1.0, 0.0, false)], t);
        }
    } else {
        let idx = usize::from((mask & 0b01) == 0);
        let sx = if idx == 0 { 1.0f32 } else { -1.0 };
        let twist = hermite(&[(0.0, 0.0, false), (0.24, deg(22.0) * sx, false), (0.40, deg(-12.0) * sx, true), (1.0, 0.0, false)], t);
        p.root_yaw = twist;
        p.head_yaw = -twist * 0.7;
        p.head_roll = hermite(&[(0.0, 0.0, false), (0.24, deg(-10.0) * sx, false), (0.40, deg(8.0) * sx, true), (1.0, 0.0, false)], t);
        p.squash = hermite(&[(0.0, 1.0, false), (0.24, 1.06, false), (0.40, 0.91, true), (1.0, 1.0, false)], t);
        p.paws[idx] = vec3(
            hermite(&[(0.0, sx * 18.5, false), (0.24, sx * 27.0, false), (0.40, aim.x, true), (0.58, aim.x, false), (1.0, sx * 18.5, false)], t),
            hermite(&[(0.0, 22.0, false), (0.24, 50.0, false), (0.40, aim.y, true), (0.58, aim.y, false), (1.0, 22.0, false)], t),
            hermite(&[(0.0, 3.0, false), (0.24, 4.0, false), (0.40, aim.z, true), (0.58, aim.z, false), (1.0, 3.0, false)], t),
        );
        p.wing_flap[idx] = hermite(&[(0.0, deg(-55.0), false), (0.24, deg(52.0), false), (0.40, deg(-8.0), true), (1.0, deg(-55.0), false)], t);
        p.wing_sweep[idx] = hermite(&[(0.0, 0.0, false), (0.24, deg(-18.0), false), (0.40, deg(56.0), true), (0.58, deg(48.0), false), (1.0, 0.0, false)], t);
    }
    p
}

// =============================================================================
// Avian (plump round bird body, animated 3D wings, petite feet, fan tail, beak)
// =============================================================================

fn avian_stand() -> Pose {
    Pose {
        squash: 1.0,
        pelvis: vec3(0.0, 16.0, -9.0),
        chest: vec3(0.0, 26.0, 5.5),
        head: vec3(0.0, 41.5, 11.5),
        paws: [
            vec3(18.0, 22.0, -5.0),  // Left wing tip reference
            vec3(-18.0, 22.0, -5.0), // Right wing tip reference
            vec3(6.8, 0.0, 1.5),     // Left foot
            vec3(-6.8, 0.0, 1.5),    // Right foot
        ],
        tail_lift: deg(12.0),
        tail_curl_up: deg(4.0),
        wing_flap: [deg(-38.0); 2],
        wing_sweep: [deg(-36.0); 2],
        eye_open: 1.0,
        shadow_scale: 0.90,
        shadow_alpha: 1.0,
        ..Default::default()
    }
}

fn avian_sit(side: f32) -> Pose {
    // Fluffed-up cozy "borb" posture!
    Pose {
        squash: 0.90,
        pelvis: vec3(0.0, 11.5, -8.5),
        chest: vec3(0.0, 20.5, 5.0),
        head: vec3(0.0, 34.5, 10.5),
        head_roll: deg(6.0 * side),
        paws: [
            vec3(17.0, 17.5, -5.0),
            vec3(-17.0, 17.5, -5.0),
            vec3(6.5, 0.0, 1.0),
            vec3(-6.5, 0.0, 1.0),
        ],
        tail_lift: deg(6.0),
        wing_flap: [deg(-52.0); 2],
        wing_sweep: [deg(-46.0); 2],
        eye_open: 0.92,
        shadow_scale: 0.96,
        ..avian_stand()
    }
}

fn avian_loaf(side: f32) -> Pose {
    Pose {
        squash: 0.84,
        pelvis: vec3(0.0, 10.0, -8.5),
        chest: vec3(0.0, 17.0, 5.5),
        head: vec3(0.0, 29.0, 11.5),
        head_pitch: deg(10.0),
        head_roll: deg(10.0 * side),
        paws: [
            vec3(16.0, 15.0, -5.0),
            vec3(-16.0, 15.0, -5.0),
            vec3(6.0, 2.0, 0.0),
            vec3(-6.0, 2.0, 0.0),
        ],
        wing_flap: [deg(-58.0); 2],
        wing_sweep: [deg(-50.0); 2],
        eye_open: 0.65,
        shadow_scale: 1.0,
        ..avian_stand()
    }
}

fn avian_sleep(side: f32) -> Pose {
    Pose {
        squash: 0.82,
        pelvis: vec3(0.0, 9.5, -7.5),
        chest: vec3(0.0, 16.0, 4.5),
        head: vec3(5.0 * side, 26.5, 7.5),
        head_yaw: deg(42.0 * side),
        head_pitch: deg(24.0),
        head_roll: deg(-16.0 * side),
        paws: [
            vec3(15.5, 14.0, -5.0),
            vec3(-15.5, 14.0, -5.0),
            vec3(6.0, 2.0, 0.0),
            vec3(-6.0, 2.0, 0.0),
        ],
        wing_flap: [deg(-60.0); 2],
        wing_sweep: [deg(-52.0); 2],
        eye_open: 0.06,
        shadow_scale: 1.0,
        ..avian_stand()
    }
}

fn avian_stretch() -> Pose {
    Pose {
        squash: 1.08,
        chest: vec3(0.0, 29.5, 6.5),
        head: vec3(0.0, 45.5, 12.5),
        head_pitch: deg(-14.0),
        wing_flap: [deg(44.0); 2],
        wing_sweep: [deg(-6.0); 2],
        tail_lift: deg(32.0),
        eye_happy: 0.7,
        ..avian_stand()
    }
}

fn avian_ball() -> Pose {
    Pose {
        squash: 0.86,
        pelvis: vec3(0.0, 16.0, -5.0),
        chest: vec3(0.0, 20.0, 4.0),
        head: vec3(0.0, 24.0, 10.0),
        head_pitch: deg(26.0),
        paws: [
            vec3(15.0, 18.0, -2.0),
            vec3(-15.0, 18.0, -2.0),
            vec3(5.5, 9.0, 1.0),
            vec3(-5.5, 9.0, 1.0),
        ],
        wing_flap: [deg(-65.0); 2],
        wing_sweep: [deg(-55.0); 2],
        eye_open: 0.1,
        shadow_scale: 0.82,
        ..avian_stand()
    }
}

fn avian_fallen_toward(side: f32, phase: impl Fn(f32) -> f32) -> Pose {
    let f = phase(9.0).sin();
    Pose {
        root_roll: PI * side,
        pelvis: vec3(0.0, 15.0, -7.0),
        chest: vec3(0.0, 23.0, 5.0),
        head: vec3(0.0, 36.0, 11.0),
        paws: [
            vec3(24.0, 22.0, 0.0),
            vec3(-24.0, 22.0, 0.0),
            vec3(7.0, 9.0 + f * 3.5, 4.0),
            vec3(-7.0, 9.0 - f * 3.5, 4.0),
        ],
        wing_flap: [deg(18.0) + f * deg(20.0), deg(18.0) - f * deg(20.0)],
        wing_sweep: [deg(-12.0); 2],
        eye_open: 0.95,
        shadow_scale: 1.12,
        ..avian_stand()
    }
}

fn avian_walk(phase: f32, stride_scale: f32) -> Pose {
    // Classic playful bird hop with cute mini wing-flutters!
    let mut p = avian_stand();
    let s = stride_scale.clamp(0.75, 1.45);
    let air = if phase < 0.62 { (phase / 0.62 * PI).sin() } else { 0.0 };
    let crouch = if phase >= 0.62 { ((phase - 0.62) / 0.38 * PI).sin() } else { 0.0 };
    let lift = air * 9.5 * s.min(1.25);

    p.pelvis.y += lift - crouch * 2.5;
    p.chest.y += lift - crouch * 2.8;
    p.head.y += lift - crouch * 3.0;
    p.head.z += air * 2.5 - crouch * 1.5;
    p.squash = 1.0 + air * 0.09 - crouch * 0.11;
    for idx in [2, 3] {
        p.paws[idx].y += lift * 0.90;
        p.paws[idx].z += (air - 0.25) * 7.0 * s.min(1.2);
    }
    // Brief wing flare mid-hop!
    p.wing_flap = [deg(-38.0) + air * deg(42.0); 2];
    p.wing_sweep = [deg(-36.0) + air * deg(18.0); 2];
    p.tail_lift += air * deg(16.0);
    p.shadow_scale = (0.90 - lift * 0.012).max(0.68);
    p
}

fn avian_fly(phase: f32, stride_scale: f32) -> Pose {
    // Full aerial flight: sleek horizontal body, tucked feet, wide rhythmic wingbeats!
    let mut p = avian_stand();
    let a = phase * TAU;
    let s = stride_scale.clamp(0.9, 1.5);
    let flap = a.sin();
    let lift = 18.0 - flap * 3.6;

    p.root_pitch = deg(10.0) - flap * deg(4.0);
    p.pelvis = vec3(0.0, 14.0 + lift, -11.5);
    p.chest = vec3(0.0, 19.5 + lift, 8.0);
    p.head = vec3(0.0, 28.0 + lift, 19.5);
    p.head_pitch = deg(-12.0);

    // Tuck petite feet snugly under belly while flying.
    p.paws[2] = vec3(5.5, 9.0 + lift, -6.5);
    p.paws[3] = vec3(-5.5, 9.0 + lift, -6.5);
    p.paw_curl = [0.0, 0.0, 0.75, 0.75];

    // Expressive full-span flapping!
    p.wing_flap = [flap * deg(52.0) * s.min(1.15); 2];
    p.wing_sweep = [deg(-8.0) + a.cos() * deg(18.0); 2];
    p.tail_lift = deg(2.0) - flap * deg(10.0);
    p.shadow_scale = 0.72;
    p.shadow_alpha = 0.62;
    p
}

fn avian_slap(mask: u8, u: f32, target: Vec3) -> Pose {
    let mut p = avian_stand();
    let t = u.clamp(0.0, 1.0);
    let aim_z = target.z.clamp(18.0, 40.0);
    let both = (mask & 0b11) == 0b11;

    // Energetic wing swoop + peck toward the pointer dot!
    let lunge = hermite(&[(0.0, 0.0, false), (0.25, -4.0, false), (0.40, 11.0, true), (0.60, 9.0, false), (1.0, 0.0, false)], t);
    let hop = hermite(&[(0.0, 0.0, false), (0.25, 11.0, false), (0.40, 2.0, true), (1.0, 0.0, false)], t);
    p.pelvis.y += hop * 0.7;
    p.chest.y += hop * 0.8;
    p.chest.z += lunge * 0.55;
    p.head.y += hop * 0.6 - lunge * 0.55;
    p.head.z += lunge * 0.95 + (aim_z - 26.0).max(0.0) * 0.25 * (lunge / 11.0).max(0.0);
    p.head_pitch = hermite(&[(0.0, 0.0, false), (0.25, deg(-16.0), false), (0.40, deg(24.0), true), (1.0, 0.0, false)], t);

    if both {
        let f = hermite(&[(0.0, deg(-38.0), false), (0.25, deg(56.0), false), (0.40, deg(-10.0), true), (1.0, deg(-38.0), false)], t);
        let sw = hermite(&[(0.0, deg(-36.0), false), (0.40, deg(38.0), true), (1.0, deg(-36.0), false)], t);
        p.wing_flap = [f, f];
        p.wing_sweep = [sw, sw];
    } else {
        let idx = usize::from((mask & 0b01) == 0);
        let sx = if idx == 0 { 1.0f32 } else { -1.0 };
        p.root_yaw = hermite(&[(0.0, 0.0, false), (0.25, deg(18.0) * sx, false), (0.40, deg(-10.0) * sx, true), (1.0, 0.0, false)], t);
        p.wing_flap[idx] = hermite(&[(0.0, deg(-38.0), false), (0.25, deg(58.0), false), (0.40, deg(-6.0), true), (1.0, deg(-38.0), false)], t);
        p.wing_sweep[idx] = hermite(&[(0.0, deg(-36.0), false), (0.25, deg(-20.0), false), (0.40, deg(46.0), true), (1.0, deg(-36.0), false)], t);
    }
    p
}

// =============================================================================
// Blob (legless mochi/slime/ghost soft-body with elastic squash & wobble)
// =============================================================================

fn blob_stand() -> Pose {
    Pose {
        squash: 1.0,
        pelvis: vec3(0.0, 12.0, 0.0),
        chest: vec3(0.0, 23.0, 0.0),
        head: vec3(0.0, 23.0, 2.0),
        paws: [
            vec3(18.5, 16.0, 5.0),
            vec3(-18.5, 16.0, 5.0),
            vec3(0.0, 0.0, 0.0),
            vec3(0.0, 0.0, 0.0),
        ],
        tail_lift: deg(-10.0),
        eye_open: 1.0,
        shadow_scale: 1.02,
        shadow_alpha: 1.0,
        ..Default::default()
    }
}

fn blob_sit() -> Pose {
    Pose {
        squash: 0.88,
        pelvis: vec3(0.0, 10.5, 0.0),
        chest: vec3(0.0, 19.5, 0.0),
        head: vec3(0.0, 19.5, 2.0),
        eye_open: 0.94,
        shadow_scale: 1.08,
        ..blob_stand()
    }
}

fn blob_loaf() -> Pose {
    Pose {
        squash: 0.78,
        pelvis: vec3(0.0, 9.0, 0.0),
        chest: vec3(0.0, 16.0, 0.0),
        head: vec3(0.0, 16.0, 2.0),
        eye_open: 0.65,
        shadow_scale: 1.16,
        ..blob_stand()
    }
}

fn blob_sleep() -> Pose {
    Pose {
        squash: 0.73,
        pelvis: vec3(0.0, 8.2, 0.0),
        chest: vec3(0.0, 14.5, 0.0),
        head: vec3(0.0, 14.5, 2.0),
        head_pitch: deg(12.0),
        eye_open: 0.06,
        shadow_scale: 1.22,
        ..blob_stand()
    }
}

fn blob_stretch() -> Pose {
    Pose {
        squash: 1.26,
        pelvis: vec3(0.0, 14.0, 0.0),
        chest: vec3(0.0, 30.0, 0.0),
        head: vec3(0.0, 31.0, 2.0),
        head_pitch: deg(-12.0),
        eye_happy: 0.85,
        shadow_scale: 0.86,
        ..blob_stand()
    }
}

fn blob_ball() -> Pose {
    Pose {
        squash: 1.0,
        pelvis: vec3(0.0, 16.0, 0.0),
        chest: vec3(0.0, 20.0, 0.0),
        head: vec3(0.0, 20.0, 1.0),
        eye_open: 0.12,
        shadow_scale: 0.88,
        ..blob_stand()
    }
}

fn blob_fallen_toward(side: f32, phase: impl Fn(f32) -> f32) -> Pose {
    let j = phase(11.0);
    Pose {
        root_roll: PI * 0.85 * side,
        squash: 0.82 + j.sin() * 0.06,
        pelvis: vec3(0.0, 13.0, 0.0),
        chest: vec3(0.0, 21.0, 0.0),
        head: vec3(0.0, 21.0, 2.0),
        wobble: vec2(j.sin() * 4.5, j.cos() * 2.5),
        eye_open: 0.95,
        shadow_scale: 1.15,
        ..blob_stand()
    }
}

fn blob_hop(phase: f32, stride_scale: f32, fast: bool) -> Pose {
    let mut p = blob_stand();
    let s = stride_scale.clamp(0.8, 1.45);
    let height = if fast { 24.0 } else { 13.0 } * s.min(1.25);

    // 0.0..0.18: deep squash anticipation -> 0.18..0.78: parabolic spring arc -> 0.78..1.0: juicy splat!
    let (lift, sq, lean_z) = if phase < 0.18 {
        let u = phase / 0.18;
        let k = (u * PI).sin();
        (0.0, 1.0 - 0.22 * k, -2.5 * k)
    } else if phase < 0.78 {
        let u = (phase - 0.18) / 0.60;
        let arc = (u * PI).sin();
        let vel = (u * PI).cos();
        (arc * height, 1.0 + 0.22 * arc, vel * 5.0)
    } else {
        let u = (phase - 0.78) / 0.22;
        let k = (u * PI).sin();
        (0.0, 1.0 - 0.24 * k, 3.5 * k)
    };

    p.pelvis.y += lift;
    p.chest.y += lift;
    p.head.y += lift;
    p.squash = sq.clamp(0.72, 1.30);
    p.wobble = vec2(0.0, lean_z);
    p.paws[0].y += lift + (lift * 0.25);
    p.paws[1].y += lift + (lift * 0.25);
    p.shadow_scale = (1.04 - lift * 0.015).max(0.62);
    p.shadow_alpha = (1.0 - lift * 0.012).max(0.55);
    p
}

fn blob_slap(mask: u8, u: f32, target: Vec3) -> Pose {
    let mut p = blob_stand();
    let t = u.clamp(0.0, 1.0);
    let aim = vec3(target.x.clamp(-20.0, 20.0), 8.0, target.z.clamp(20.0, 42.0));
    let both = (mask & 0b11) == 0b11;

    // Elastic gelatinous lunge & boop!
    let lunge = hermite(&[(0.0, 0.0, false), (0.22, -6.0, false), (0.40, 14.0, true), (0.58, 10.0, false), (1.0, 0.0, false)], t);
    let sq = hermite(&[(0.0, 1.0, false), (0.22, 0.80, false), (0.40, 1.18, true), (0.60, 0.86, false), (1.0, 1.0, false)], t);
    p.squash = sq;
    p.wobble = vec2(aim.x * 0.22 * (lunge / 14.0).max(0.0), lunge * 0.65);
    p.chest.z += lunge * 0.55;
    p.head.z += lunge * 0.70;
    p.head_pitch = hermite(&[(0.0, 0.0, false), (0.22, deg(-12.0), false), (0.40, deg(16.0), true), (1.0, 0.0, false)], t);

    if both {
        for (idx, sx) in [(0usize, 1.0f32), (1, -1.0)] {
            p.paws[idx] = vec3(
                hermite(&[(0.0, sx * 18.5, false), (0.40, aim.x + sx * 6.0, true), (1.0, sx * 18.5, false)], t),
                hermite(&[(0.0, 16.0, false), (0.22, 28.0, false), (0.40, aim.y, true), (1.0, 16.0, false)], t),
                hermite(&[(0.0, 5.0, false), (0.40, aim.z, true), (1.0, 5.0, false)], t),
            );
        }
    } else {
        let idx = usize::from((mask & 0b01) == 0);
        let sx = if idx == 0 { 1.0f32 } else { -1.0 };
        p.paws[idx] = vec3(
            hermite(&[(0.0, sx * 18.5, false), (0.22, sx * 24.0, false), (0.40, aim.x, true), (1.0, sx * 18.5, false)], t),
            hermite(&[(0.0, 16.0, false), (0.22, 28.0, false), (0.40, aim.y, true), (1.0, 16.0, false)], t),
            hermite(&[(0.0, 5.0, false), (0.40, aim.z, true), (1.0, 5.0, false)], t),
        );
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cat::{Cat, Input};
    use crate::pet::Pet;
    use glam::Vec2;
    use std::path::Path;

    #[test]
    fn all_example_morphologies_switch_and_animate_cleanly() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pets");
        let mut cat = Cat::new(Vec2::ZERO);
        for (folder, expected) in [
            ("shiba", Morphology::Quadruped),
            ("penguin", Morphology::Biped),
            ("bluebird", Morphology::Avian),
            ("slime", Morphology::Blob),
        ] {
            let pet = Pet::open(&dir.join(folder)).unwrap_or_else(|e| panic!("{folder}: {e}"));
            assert_eq!(pet.rig.morphology, expected);
            cat.set_manner(pet.manner.clone());
            // Run fast chase, stop, click, and rest through the morphology driver.
            let mut input = Input::at(Vec2::ZERO);
            for _ in 0..90 {
                input.pointer.x += 6.0;
                cat.update(1.0 / 60.0, input);
            }
            if expected == Morphology::Avian {
                assert!(cat.pose.pelvis.y > 24.0, "avian should lift into flight when running");
            }
            let fig = pet.figure(&cat);
            assert!(!fig.prims.is_empty() && !fig.overflowed, "{folder}: invalid figure");
            let icon = pet.icon();
            assert!(!icon.prims.is_empty(), "{folder}: empty icon");
        }
    }

    #[test]
    fn ground_paw_slots_match_morphology_anatomy() {
        assert_eq!(ground_paw_indices(Morphology::Quadruped), &[0, 1, 2, 3]);
        assert_eq!(ground_paw_indices(Morphology::Biped), &[2, 3]);
        assert_eq!(ground_paw_indices(Morphology::Avian), &[2, 3]);
        assert!(ground_paw_indices(Morphology::Blob).is_empty());
        assert!(flies_when_running(Morphology::Avian));
        assert!(!flies_when_running(Morphology::Biped));
    }
}
