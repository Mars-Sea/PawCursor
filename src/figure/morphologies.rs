//! Procedural 2.5D SDF figure builders for non-quadruped morphologies:
//! `Biped` (upright 2-leg + 2-arm/flipper), `Avian` (plump bird + articulated 3D wings + beak + fan tail),
//! and `Blob` (legless squishy mochi/slime/ghost soft-body).

use super::*;

impl Figure {
    /// Computes the shared `CatSpace` with roll/flip/fall ground contact lifting.
    fn space_for(cat: &Cat, rig: &Rig, pivot_y: f32) -> (CatSpace, f32) {
        let pose = cat.pose;
        let facing = cat.facing();
        let shape = &rig.shape;
        let head_size = vec3(shape.head_width, shape.head_height, shape.head_depth);
        let flip = cat.flip + cat.extra(pet::Channel::Flip).to_radians();
        let barrel = cat.barrel + cat.extra(pet::Channel::Roll).to_radians();
        let rolled = cat.rolled + flip;
        let mut space = CatSpace::new(facing, &pose, rolled, barrel, 0.0);
        space.pivot_y = pivot_y;
        let tumbling = smooth(0.0, 0.4, wrap(flip).abs().max(wrap(barrel).abs()));
        let over = cat.ball.max(cat.fall).max(tumbling);
        if over > 0.02 {
            let mut low =
                (space.point(pose.pelvis).z - 15.0 * shape.hips).min(space.point(pose.chest).z - 14.5 * shape.chest);
            low = low.min(space.point(pose.head).z - SKULL.y * head_size.y);
            let lift = if cat.fall > 0.0 { -low * cat.fall } else { (-low * over).max(0.0) };
            space = CatSpace::new(facing, &pose, rolled, barrel, lift);
            space.pivot_y = pivot_y;
        }
        space = space.with_surface(cat.edge_tilt(), cat.edge_lift());
        (space, tumbling)
    }

    pub(super) fn configure_beak_group(&mut self, ball_fade: f32) {
        self.group_blend[Part::Beak as usize] = [0.8, 1.8, 0.25, GRP_ACTIVE as f32];
        self.group_crease[Part::Beak as usize] = [0.76 * ball_fade, 0.4, 2.6, Part::Beak.bit() as f32];
    }

    /// 3D articulated beak on the front of the skull; hinges open when speaking/meowing!
    pub(super) fn beak(&mut self, cat: &Cat, head: &HeadFrame, rig: &Rig) {
        let style = rig.beak_style();
        if style == BeakStyle::None {
            return;
        }
        let meow = cat.meow.map_or(0.0, |t| smooth(0.0, 0.15, t) * (1.0 - smooth(0.75, 1.05, t)));
        let intensity = if cat.volume.is_some_and(|v| !v.loud()) { 0.59 } else { 1.0 };
        let open = (meow * intensity).max(cat.mouth).clamp(0.0, 1.0);

        let len = rig.beak.length;
        let wid = rig.beak.width;
        let (base_z, base_y) = (head.radii.z * 0.86 + rig.mouth.forward * 0.4, -head.radii.y * 0.24 + rig.mouth.up);
        let (tip_len, half_w, drop_y) = match style {
            BeakStyle::Short => (10.5 * len, 4.8 * wid, -1.2),
            BeakStyle::Long => (17.5 * len, 4.0 * wid, -0.6),
            BeakStyle::Hooked => (12.5 * len, 5.2 * wid, -4.6),
            BeakStyle::None => return,
        };

        let left_b = head.place(vec3(half_w, base_y + 1.4, base_z));
        let right_b = head.place(vec3(-half_w, base_y + 1.4, base_z));
        let top_b = head.place(vec3(0.0, base_y + 3.2 * wid, base_z - 0.5));
        let upper_tip = head.place(vec3(0.0, base_y + drop_y + open * 3.4, base_z + tip_len));
        self.push_prim(make_tri(left_b, right_b, upper_tip, 1.5, Part::Beak));
        self.push_prim(make_tri(top_b, left_b.midpoint(right_b) + Vec3::new(0.0, -1.0, 0.0), upper_tip, 1.4, Part::Beak));

        // Lower mandible hinges downward cleanly when chirping or speaking!
        let lower_base = head.place(vec3(0.0, base_y - 1.4, base_z - 0.4));
        let lower_tip = head.place(vec3(0.0, base_y - 2.0 - open * 5.2, base_z + tip_len * 0.78));
        self.push_prim(make_capsule(lower_base, 2.4 * wid, lower_tip, 1.3 * wid, Part::Beak));
    }

    /// Draws an optional colored belly patch along the front of an upright or avian torso.
    fn belly_patch(&mut self, rig: &Rig, trunk: &Trunk, at_t: f32, size: Vec2) {
        let Some(Hex(color)) = rig.colors.belly else { return };
        let (mid, faces) = trunk.skin(at_t, PI);
        let (right_pt, _) = trunk.skin(at_t, PI + 0.55);
        let (up_pt, _) = trunk.skin((at_t + 0.35).min(1.15), PI);
        let alpha = smooth(-0.05, 0.20, faces);
        if alpha > 0.02 {
            let wide = (right_pt - mid).normalize_or_zero() * size.x;
            let tall = (up_pt - mid).normalize_or_zero() * size.y;
            self.ellipse([DISC, 0.0], [mid, wide, tall], color, alpha, Part::Body.bit() | ON_BODY);
        }
    }

    /// Articulated 3D wings for `Avian` (or winged `Biped`), driven by `pose.wing_flap` and `pose.wing_sweep`.
    fn wings(&mut self, rig: &Rig, space: &CatSpace, pose: &Pose) -> [Vec3; 2] {
        let style = rig.wing_style();
        let mut tips = [Vec3::ZERO; 2];
        if style == WingStyle::None {
            return tips;
        }
        let span = 31.0 * rig.wings.span;
        let width = rig.wings.width;
        let shoulder_y = pose.chest.y + 1.0;
        let shoulder_z = pose.chest.z - 1.5;

        for (idx, sx) in [(0usize, 1.0f32), (1, -1.0)] {
            let part = if idx == 0 { Part::LegFL } else { Part::LegFR };
            let root = vec3(sx * 13.0 * rig.shape.chest, shoulder_y, shoulder_z);
            let flap = pose.wing_flap[idx];
            let sweep = pose.wing_sweep[idx];

            // Rotate wing frame around shoulder: outward (+x*sx), swept (+z), flapped (+y).
            let wing_pt = |local: Vec3| -> Vec3 {
                let mut v = vec3(local.x * sx, local.y, local.z);
                v = rot_z(v, sx * flap);
                v = rot_y(v, -sx * sweep);
                root + v
            };

            let mid_lead = wing_pt(vec3(span * 0.52, 2.2, 4.5 * width));
            let mid_trail = wing_pt(vec3(span * 0.45, -1.5, -8.5 * width));
            let tip = wing_pt(vec3(span, 1.5, -3.5 * width));
            let inner_trail = wing_pt(vec3(span * 0.14, -2.5, -9.0 * width));
            tips[idx] = tip;

            match style {
                WingStyle::Feathered => {
                    // Plump layered wing: shoulder->elbow capsule + broad swept feather triangles!
                    self.push_prim(make_capsule(space.point(root), 5.6 * width, space.point(mid_lead), 4.6 * width, part));
                    self.push_prim(make_tri(space.point(root), space.point(mid_lead), space.point(inner_trail), 2.2 * width, part));
                    self.push_prim(make_tri(space.point(mid_lead), space.point(mid_trail), space.point(tip), 2.1 * width, part));
                    self.push_prim(make_capsule(space.point(mid_lead), 3.6 * width, space.point(tip), 2.3 * width, part));
                }
                WingStyle::Bat => {
                    let tip2 = wing_pt(vec3(span * 0.78, -5.5, -11.0 * width));
                    self.push_prim(make_capsule(space.point(root), 3.5 * width, space.point(mid_lead), 3.0 * width, part));
                    self.push_prim(make_capsule(space.point(mid_lead), 2.8 * width, space.point(tip), 1.8 * width, part));
                    self.push_prim(make_tri(space.point(root), space.point(mid_lead), space.point(tip2), 1.5, part));
                    self.push_prim(make_tri(space.point(mid_lead), space.point(tip), space.point(tip2), 1.4, part));
                }
                WingStyle::Fin => {
                    self.push_prim(make_capsule(space.point(root), 5.2 * width, space.point(tip), 2.6 * width, part));
                    self.push_prim(make_tri(space.point(root), space.point(inner_trail), space.point(tip), 2.0 * width, part));
                }
                WingStyle::None => {}
            }
        }
        tips
    }

    /// Sculpted fan tail (for birds) or standard cylindrical tail when `TailStyle != None`.
    fn fan_tail(&mut self, rig: &Rig, space: &CatSpace, pose: &Pose) -> Vec3 {
        let len = 24.0 * rig.tail.length;
        let root = pose.pelvis + vec3(0.0, 2.0, -7.5 * rig.shape.hips);
        let dir_v = rot_y(rot_x(vec3(0.0, 0.0, -1.0), -pose.tail_lift), pose.tail_side);
        let tip_c = root + dir_v * len;
        let side = dir_v.cross(Vec3::Y).normalize_or_zero();
        let spread = 9.5 * rig.tail.length.clamp(0.5, 1.3);
        let tip_l = root + dir_v * (len * 0.92) + side * spread;
        let tip_r = root + dir_v * (len * 0.92) - side * spread;

        let tip_group = if rig.colors.tail_tip.is_some() { TAIL_TIP } else { Part::Tail.color_group() };
        self.push_prim(make_tri(space.point(root), space.point(tip_l), space.point(tip_c), 2.1, Part::Tail));
        self.push_prim(make_tri(space.point(root), space.point(tip_c), space.point(tip_r), 2.1, Part::Tail));
        if rig.colors.tail_tip.is_some() {
            let mid_l = root.lerp(tip_l, 0.65);
            let mid_r = root.lerp(tip_r, 0.65);
            self.push_prim(make_capsule(space.point(mid_l), 2.2, space.point(tip_c), 2.4, Part::Tail).colored(tip_group).over());
            self.push_prim(make_capsule(space.point(mid_r), 2.2, space.point(tip_c), 2.4, Part::Tail).colored(tip_group).over());
        }
        tip_c
    }

    // =========================================================================
    // Biped Figure Builder (penguin, dino, chibi character, robot)
    // =========================================================================

    pub(super) fn of_biped(cat: &Cat, rig: &Rig) -> Self {
        let pose = cat.pose;
        let shape = &rig.shape;
        let head_size = vec3(shape.head_width, shape.head_height, shape.head_depth);
        let (space, tumbling) = Self::space_for(cat, rig, 22.0);
        let grounded = cat.ball.max(cat.fall).max(tumbling) < 0.1;

        let mut fig = Figure {
            prims: Vec::with_capacity(MAX_PRIMS),
            strokes: Vec::with_capacity(MAX_STROKES),
            outline_w: 3.1,
            shadow_radius: 1.0,
            ball: cat.ball,
            ..Default::default()
        };
        fig.paint(rig, &rig.parts);

        // 1. Upright chubby pear-shaped torso (pelvis -> belly -> chest).
        let spine_vec = pose.chest - pose.pelvis;
        let spine_dir = spine_vec.normalize_or_zero();
        let r_pelvis = 16.2 * shape.hips;
        let r_belly = 17.5 * shape.belly;
        let r_chest = 13.8 * shape.chest;
        let mid = pose.pelvis.lerp(pose.chest, 0.48) + vec3(0.0, 0.0, 1.5);
        let dorsal = vec3(0.0, 0.0, -1.0);
        let trunk = Trunk {
            space,
            spine: [pose.pelvis, mid, pose.chest],
            radii: [r_pelvis, r_belly, r_chest],
            dorsal,
            ahead: spine_dir,
        };
        for i in 0..4 {
            let [(p0, r0), (p1, r1)] =
                [i, i + 1].map(|i| i as f32 / 4.0).map(|t| (space.point(trunk.along(t)), trunk.radius(t)));
            fig.push_prim(make_capsule(p0, r0, p1, r1, Part::Body));
        }
        // Soft neck bridge into head.
        let raw_head = pose.chest.lerp(pose.head, 0.88);
        fig.push_prim(make_capsule(space.point(pose.chest), r_chest * 0.88, space.point(raw_head), 10.5 * shape.chest, Part::Body));

        // 2. Head, ears, optional beak.
        let head = HeadFrame::new(space, raw_head, head_size, &pose);
        fig.skull(&head);
        fig.ears(&head, rig, &pose, cat.ball);
        fig.beak(cat, &head, rig);

        // 3. Two 2-bone IK legs with cute forward feet (Part::LegBL, Part::LegBR).
        let leg_w = shape.leg_width;
        let foot_h = pose::FOOT * leg_w;
        let l1 = 10.5 * shape.leg_length;
        let l2 = 10.5 * shape.leg_length;
        let mut foot_tips = [Vec3::ZERO; 2];
        for (k, (idx, sx, part)) in [(2usize, 1.0f32, Part::LegBL), (3, -1.0, Part::LegBR)].into_iter().enumerate() {
            let root = pose.pelvis + vec3(sx * 8.2 * shape.hips, -3.5, 0.5);
            let paw = pose.paws[idx] + vec3(0.0, foot_h, 0.0);
            let knee = solve_ik(root, paw, l1, l2, vec3(sx * 0.15, 0.1, 1.0));
            let toe = paw + vec3(sx * 0.8, -1.2, 6.2 * leg_w);
            foot_tips[k] = paw;

            let leg_c = if rig.colors.back_legs.is_some() { Part::LegBL.color_group() } else { Part::Body.color_group() };
            let foot_c = if rig.colors.paws.is_some() { PAWS } else { leg_c };
            fig.push_prim(make_capsule(space.point(root), 6.2 * leg_w, space.point(knee), 5.2 * leg_w, part).colored(leg_c));
            fig.push_prim(make_capsule(space.point(knee), 5.0 * leg_w, space.point(paw), 4.2 * leg_w, part).colored(leg_c));
            fig.push_prim(make_capsule(space.point(paw), 4.4 * leg_w, space.point(toe), 3.6 * leg_w, part).colored(foot_c));

            let lift = pose.paws[idx].y;
            if grounded && lift < 7.0 {
                let s = space.seen(vec3(toe.x, 0.0, toe.z));
                fig.pads.push([s.x, s.y + 1.0, 5.2, 0.13 * (1.0 - lift / 7.0)]);
            }
        }

        // 4. Two arms or flippers (Part::LegFL, Part::LegFR).
        let arm_style = rig.arm_style();
        let arm_w = rig.arms.width;
        let arm_l = rig.arms.length;
        let mut arm_tips = [Vec3::ZERO; 2];
        if arm_style != ArmStyle::None {
            for (idx, sx, part) in [(0usize, 1.0f32, Part::LegFL), (1, -1.0, Part::LegFR)] {
                let shoulder = pose.chest + vec3(sx * 12.2 * shape.chest, -1.5, 0.5);
                let hand = pose.paws[idx];
                arm_tips[idx] = hand;
                match arm_style {
                    ArmStyle::Flipper => {
                        let elbow = shoulder.lerp(hand, 0.5) + vec3(sx * 2.5, 1.0, -2.5);
                        let tip = shoulder + (hand - shoulder) * arm_l.clamp(0.65, 1.35);
                        let trail = shoulder.lerp(tip, 0.45) + vec3(0.0, -2.0, -5.5 * arm_w);
                        fig.push_prim(make_capsule(space.point(shoulder), 4.8 * arm_w, space.point(elbow), 4.2 * arm_w, part));
                        fig.push_prim(make_capsule(space.point(elbow), 4.1 * arm_w, space.point(tip), 2.5 * arm_w, part));
                        fig.push_prim(make_tri(space.point(shoulder), space.point(trail), space.point(tip), 1.8 * arm_w, part));
                    }
                    ArmStyle::Arm => {
                        let elbow = solve_ik(shoulder, hand, 10.5 * arm_l, 10.0 * arm_l, vec3(sx * 0.6, -0.3, -0.8));
                        fig.push_prim(make_capsule(space.point(shoulder), 4.6 * arm_w, space.point(elbow), 3.9 * arm_w, part));
                        fig.push_prim(make_capsule(space.point(elbow), 3.8 * arm_w, space.point(hand), 4.2 * arm_w, part));
                    }
                    ArmStyle::Nub => {
                        let tip = shoulder.lerp(hand, 0.65 * arm_l);
                        fig.push_prim(make_capsule(space.point(shoulder), 5.0 * arm_w, space.point(tip), 4.2 * arm_w, part));
                    }
                    ArmStyle::None => {}
                }
            }
        }

        // 5. Optional tail.
        let mut tail_end_pt = pose.pelvis + vec3(0.0, 0.0, -14.0);
        match rig.tail_style() {
            TailStyle::Cylindrical => {
                let pts = fig.tail(cat, rig, &space, &pose);
                tail_end_pt = pts[pose::TAIL];
            }
            TailStyle::Fan => {
                tail_end_pt = fig.fan_tail(rig, &space, &pose);
            }
            TailStyle::None => {}
        }

        // 6. Custom parts attached to any bone.
        let attachments = |bone, at: Vec3| match bone {
            Bone::FrontLeft | Bone::ArmLeft | Bone::WingLeft => (space.point(arm_tips[0] + at), Part::LegFL, Part::LegFL.color_group()),
            Bone::FrontRight | Bone::ArmRight | Bone::WingRight => (space.point(arm_tips[1] + at), Part::LegFR, Part::LegFR.color_group()),
            Bone::BackLeft | Bone::FootLeft => (space.point(foot_tips[0] + at), Part::LegBL, Part::LegBL.color_group()),
            Bone::BackRight | Bone::FootRight => (space.point(foot_tips[1] + at), Part::LegBR, Part::LegBR.color_group()),
            Bone::EarLeft | Bone::EarRight => {
                let i = usize::from(bone == Bone::EarRight);
                let sx = if i == 0 { 1. } else { -1. };
                let part = if i == 0 { Part::EarL } else { Part::EarR };
                let offset = rot_x(rot_z(at, -sx * pose.ear_splay[i]), -pose.ear_pitch[i]);
                (head.place(vec3(sx * 14., 12., -2.) * HEAD_SCALE * head.size + offset), part, part.color_group())
            }
            Bone::Head => (head.place(at), Part::Skull, Part::Skull.color_group()),
            Bone::Chest => (space.point(pose.chest + at), Part::Body, Part::Body.color_group()),
            Bone::Hips => (space.point(pose.pelvis + at), Part::Body, Part::Body.color_group()),
            Bone::Tail => (space.point(tail_end_pt + at), Part::Tail, Part::Tail.color_group()),
        };
        fig.add_parts(&rig.parts, Some(cat), false, attachments);

        // 7. Data-driven 12-group SDF configuration.
        fig.crouch_g = (1.0 - smooth(10.0, 16.0, pose.pelvis.y)).clamp(0.0, 1.0);
        fig.configure_quadruped_groups();
        let ball_fade = 1.0 - smooth(0.45, 0.85, fig.ball);
        if arm_style == ArmStyle::None {
            fig.group_blend[Part::LegFL as usize] = [0.0; 4];
            fig.group_blend[Part::LegFR as usize] = [0.0; 4];
            fig.group_crease[Part::LegFL as usize] = [0.0; 4];
            fig.group_crease[Part::LegFR as usize] = [0.0; 4];
        } else {
            for part in [Part::LegFL, Part::LegFR] {
                fig.group_blend[part as usize] = [1.4, 2.6, 0.55, GRP_ACTIVE as f32];
                fig.group_crease[part as usize] = [0.85 * ball_fade, 0.5, 3.2, part.bit() as f32];
            }
        }
        if rig.tail_style() == TailStyle::None {
            fig.group_blend[Part::Tail as usize] = [0.0; 4];
        }
        if rig.beak_style() != BeakStyle::None {
            fig.configure_beak_group(ball_fade);
        }

        fig.dress(rig);

        // 8. Surface marks (belly patch, painted marks, face).
        fig.belly_patch(rig, &trunk, 0.45, vec2(12.5 * shape.belly, 14.0 * shape.belly));
        fig.painted(&rig.marks, &head, Some(&trunk));
        fig.face(cat, &head, rig);
        fig.marks = fig.strokes.len();

        // 9. Foreground parts & screen-space effects.
        let crown = head.seen(Vec3::ZERO).truncate();
        fig.add_parts(&rig.parts, Some(cat), true, attachments);
        fig.effects(cat, crown);

        // 10. Ground shadow.
        fig.shadow_center = vec2(0.0, 3.0);
        fig.shadow_radii = vec2(21.0 * pose.shadow_scale, 9.5 * pose.shadow_scale);
        fig.shadow_alpha = shadow_alpha(cat);
        fig
    }

    // =========================================================================
    // Avian Figure Builder (songbird, owl, chibi dragon)
    // =========================================================================

    pub(super) fn of_avian(cat: &Cat, rig: &Rig) -> Self {
        let pose = cat.pose;
        let shape = &rig.shape;
        let head_size = vec3(shape.head_width, shape.head_height, shape.head_depth);
        let (space, tumbling) = Self::space_for(cat, rig, 22.0);
        let grounded = cat.ball.max(cat.fall).max(tumbling) < 0.1;

        let mut fig = Figure {
            prims: Vec::with_capacity(MAX_PRIMS),
            strokes: Vec::with_capacity(MAX_STROKES),
            outline_w: 3.1,
            shadow_radius: 1.0,
            ball: cat.ball,
            ..Default::default()
        };
        fig.paint(rig, &rig.parts);

        // 1. Plump aerodynamic bird torso (tail-base pelvis -> plump belly -> rounded chest).
        let spine_vec = pose.chest - pose.pelvis;
        let spine_dir = spine_vec.normalize_or_zero();
        let mut dorsal = spine_dir.cross(Vec3::X).normalize_or_zero();
        if dorsal.y < 0.0 {
            dorsal = -dorsal;
        }
        let r_pelvis = 11.5 * shape.hips;
        let r_belly = 16.8 * shape.belly;
        let r_chest = 16.0 * shape.chest;
        let mid = pose.pelvis.lerp(pose.chest, 0.52) - dorsal * 1.5;
        let trunk = Trunk {
            space,
            spine: [pose.pelvis, mid, pose.chest],
            radii: [r_pelvis, r_belly, r_chest],
            dorsal,
            ahead: spine_dir,
        };
        for i in 0..4 {
            let [(p0, r0), (p1, r1)] =
                [i, i + 1].map(|i| i as f32 / 4.0).map(|t| (space.point(trunk.along(t)), trunk.radius(t)));
            fig.push_prim(make_capsule(p0, r0, p1, r1, Part::Body));
        }

        // 2. Round avian head seated directly on chest + optional crest/ear tufts + 3D beak!
        let raw_head = pose.chest.lerp(pose.head, 0.85);
        fig.push_prim(make_capsule(space.point(pose.chest), r_chest * 0.82, space.point(raw_head), 11.5 * shape.chest, Part::Body));
        let head = HeadFrame::new(space, raw_head, head_size, &pose);
        fig.skull(&head);
        fig.ears(&head, rig, &pose, cat.ball);
        fig.beak(cat, &head, rig);

        // 3. Articulated 3D wings (Part::LegFL, Part::LegFR).
        let wing_tips = fig.wings(rig, &space, &pose);

        // 4. Petite bird feet (Part::LegBL, Part::LegBR).
        let leg_w = shape.leg_width;
        let mut foot_tips = [Vec3::ZERO; 2];
        for (k, (idx, sx, part)) in [(2usize, 1.0f32, Part::LegBL), (3, -1.0, Part::LegBR)].into_iter().enumerate() {
            let root = pose.pelvis.lerp(pose.chest, 0.55) + vec3(sx * 6.5 * shape.hips, -10.5, -1.0);
            let foot = pose.paws[idx] + vec3(0.0, 2.8, 0.0);
            let ankle = solve_ik(root, foot, 8.0 * shape.leg_length, 8.0 * shape.leg_length, vec3(0.0, 0.0, -1.0));
            let toe_f = foot + vec3(sx * 0.5, -0.8, 5.8 * leg_w);
            let toe_b = foot + vec3(0.0, -0.6, -3.5 * leg_w);
            foot_tips[k] = foot;

            let foot_c = if rig.colors.paws.is_some() { PAWS } else { BEAK_COLOR };
            fig.push_prim(make_capsule(space.point(root), 3.0 * leg_w, space.point(ankle), 2.2 * leg_w, part).colored(foot_c));
            fig.push_prim(make_capsule(space.point(ankle), 2.1 * leg_w, space.point(foot), 2.0 * leg_w, part).colored(foot_c));
            fig.push_prim(make_capsule(space.point(foot), 2.1 * leg_w, space.point(toe_f), 1.8 * leg_w, part).colored(foot_c));
            fig.push_prim(make_capsule(space.point(foot), 1.8 * leg_w, space.point(toe_b), 1.4 * leg_w, part).colored(foot_c));

            let lift = pose.paws[idx].y;
            if grounded && lift < 5.0 {
                let s = space.seen(vec3(foot.x, 0.0, foot.z + 1.5));
                fig.pads.push([s.x, s.y + 1.0, 4.0, 0.11 * (1.0 - lift / 5.0)]);
            }
        }

        // 5. Fan tail feathers (or cylindrical tail).
        let tail_end_pt = match rig.tail_style() {
            TailStyle::Fan => fig.fan_tail(rig, &space, &pose),
            TailStyle::Cylindrical => fig.tail(cat, rig, &space, &pose)[pose::TAIL],
            TailStyle::None => pose.pelvis + vec3(0.0, 0.0, -12.0),
        };

        // 6. Custom parts.
        let attachments = |bone, at: Vec3| match bone {
            Bone::FrontLeft | Bone::ArmLeft | Bone::WingLeft => (space.point(wing_tips[0] + at), Part::LegFL, Part::LegFL.color_group()),
            Bone::FrontRight | Bone::ArmRight | Bone::WingRight => (space.point(wing_tips[1] + at), Part::LegFR, Part::LegFR.color_group()),
            Bone::BackLeft | Bone::FootLeft => (space.point(foot_tips[0] + at), Part::LegBL, Part::LegBL.color_group()),
            Bone::BackRight | Bone::FootRight => (space.point(foot_tips[1] + at), Part::LegBR, Part::LegBR.color_group()),
            Bone::EarLeft | Bone::EarRight => {
                let i = usize::from(bone == Bone::EarRight);
                let sx = if i == 0 { 1. } else { -1. };
                let part = if i == 0 { Part::EarL } else { Part::EarR };
                let offset = rot_x(rot_z(at, -sx * pose.ear_splay[i]), -pose.ear_pitch[i]);
                (head.place(vec3(sx * 12., 12., -2.) * HEAD_SCALE * head.size + offset), part, part.color_group())
            }
            Bone::Head => (head.place(at), Part::Skull, Part::Skull.color_group()),
            Bone::Chest => (trunk.place(pose.chest, at), Part::Body, Part::Body.color_group()),
            Bone::Hips => (trunk.place(pose.pelvis, at), Part::Body, Part::Body.color_group()),
            Bone::Tail => (space.point(tail_end_pt + at), Part::Tail, Part::Tail.color_group()),
        };
        fig.add_parts(&rig.parts, Some(cat), false, attachments);

        // 7. Data-driven 12-group SDF configuration.
        fig.crouch_g = (1.0 - smooth(10.0, 16.0, pose.pelvis.y)).clamp(0.0, 1.0);
        fig.configure_quadruped_groups();
        let ball_fade = 1.0 - smooth(0.45, 0.85, fig.ball);
        for part in [Part::LegFL, Part::LegFR] {
            fig.group_blend[part as usize] = [1.6, 2.2, 0.45, GRP_ACTIVE as f32];
            fig.group_crease[part as usize] = [0.88 * ball_fade, 0.5, 3.0, part.bit() as f32];
        }
        for part in [Part::LegBL, Part::LegBR] {
            fig.group_blend[part as usize] = [1.0, 1.8, 0.35, GRP_ACTIVE as f32];
            fig.group_crease[part as usize] = [0.75 * ball_fade, 0.5, 2.8, part.bit() as f32];
        }
        fig.group_blend[Part::Tail as usize] = [1.4, 3.0, 0.5, if rig.tail_style() == TailStyle::None { 0.0 } else { GRP_ACTIVE as f32 }];
        if rig.beak_style() != BeakStyle::None {
            fig.configure_beak_group(ball_fade);
        }

        fig.dress(rig);

        // 8. Surface marks & face (if beak is present, skip mammal mouth when speaking so beak opens cleanly!).
        fig.belly_patch(rig, &trunk, 0.65, vec2(12.5 * shape.belly, 11.5 * shape.belly));
        fig.painted(&rig.marks, &head, Some(&trunk));
        if rig.beak_style() == BeakStyle::None {
            fig.face(cat, &head, rig);
        } else {
            let mut silent = cat.clone();
            silent.meow = None;
            silent.mouth = 0.0;
            fig.face(&silent, &head, rig);
        }
        fig.marks = fig.strokes.len();

        // 9. Foreground parts & screen-space effects.
        let crown = head.seen(Vec3::ZERO).truncate();
        fig.add_parts(&rig.parts, Some(cat), true, attachments);
        fig.effects(cat, crown);

        // 10. Ground shadow.
        fig.shadow_center = vec2(0.0, 3.0);
        fig.shadow_radii = vec2(22.0 * pose.shadow_scale, 9.5 * pose.shadow_scale);
        fig.shadow_alpha = shadow_alpha(cat);
        fig
    }

    // =========================================================================
    // Blob Figure Builder (slime, mochi, ghost, jellyfish)
    // =========================================================================

    pub(super) fn of_blob(cat: &Cat, rig: &Rig) -> Self {
        let pose = cat.pose;
        let shape = &rig.shape;
        let blob = &rig.blob;
        let (space, _tumbling) = Self::space_for(cat, rig, 16.0);

        let mut fig = Figure {
            prims: Vec::with_capacity(MAX_PRIMS),
            strokes: Vec::with_capacity(MAX_STROKES),
            outline_w: 3.1,
            shadow_radius: 1.0,
            ball: cat.ball,
            ..Default::default()
        };
        fig.paint(rig, &rig.parts);

        // 1. Squishy metaball/mochi body: wide seated base + wobbling soft crown!
        let wobble = pose.wobble * blob.jiggle;
        let base_c = pose.pelvis + vec3(0.0, 2.0, 0.0);
        let crown_c = pose.chest + vec3(wobble.x, 4.0 * blob.roundness, wobble.y);

        let rx_base = 23.0 * shape.hips * blob.flatness;
        let ry_base = 14.5 * shape.belly / blob.flatness.sqrt();
        let rz_base = 21.5 * shape.hips * blob.flatness;
        let body_axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|a| space.dir(a));
        fig.push_prim(make_ellipsoid(space.point(base_c), body_axes, vec3(rx_base, ry_base, rz_base), Part::Body));

        let head_size = vec3(
            shape.head_width * 0.96 * blob.roundness,
            shape.head_height * 1.06 * blob.roundness,
            shape.head_depth * 0.96 * blob.roundness,
        );
        let head = HeadFrame::new(space, crown_c, head_size, &pose);
        fig.skull(&head);
        // Smooth waist bridge so tall stretches never pinch!
        fig.push_prim(make_capsule(
            space.point(base_c + vec3(0.0, 2.0, 0.0)),
            15.0 * shape.belly,
            space.point(crown_c - vec3(0.0, 2.0, 0.0)),
            13.5 * shape.chest,
            Part::Body,
        ));

        // 2. Optional ears / horns / antennae on top of the dome + optional beak!
        fig.ears(&head, rig, &pose, cat.ball);
        fig.beak(cat, &head, rig);

        // 3. Optional cute side nubs / ghost arms (Part::LegFL, Part::LegFR).
        let arm_style = rig.arm_style();
        let mut arm_tips = [Vec3::ZERO; 2];
        if arm_style != ArmStyle::None {
            for (idx, sx, part) in [(0usize, 1.0f32, Part::LegFL), (1, -1.0, Part::LegFR)] {
                let root = crown_c + vec3(sx * 16.0 * shape.belly, -4.0, 2.0);
                let tip = pose.paws[idx];
                arm_tips[idx] = tip;
                let w = rig.arms.width;
                fig.push_prim(make_capsule(space.point(root), 4.6 * w, space.point(tip), 3.8 * w, part));
            }
        }

        // 4. Optional trailing tail / wisp.
        let tail_end_pt = match rig.tail_style() {
            TailStyle::Cylindrical => fig.tail(cat, rig, &space, &pose)[pose::TAIL],
            TailStyle::Fan => fig.fan_tail(rig, &space, &pose),
            TailStyle::None => base_c + vec3(0.0, 0.0, -16.0),
        };

        // 5. Custom parts.
        let attachments = |bone, at: Vec3| match bone {
            Bone::FrontLeft | Bone::ArmLeft | Bone::WingLeft => (space.point(arm_tips[0] + at), Part::LegFL, Part::LegFL.color_group()),
            Bone::FrontRight | Bone::ArmRight | Bone::WingRight => (space.point(arm_tips[1] + at), Part::LegFR, Part::LegFR.color_group()),
            Bone::EarLeft | Bone::EarRight => {
                let i = usize::from(bone == Bone::EarRight);
                let sx = if i == 0 { 1. } else { -1. };
                let part = if i == 0 { Part::EarL } else { Part::EarR };
                let offset = rot_x(rot_z(at, -sx * pose.ear_splay[i]), -pose.ear_pitch[i]);
                (head.place(vec3(sx * 12., 12., -2.) * HEAD_SCALE * head.size + offset), part, part.color_group())
            }
            Bone::Head => (head.place(at), Part::Skull, Part::Skull.color_group()),
            Bone::Chest | Bone::Hips | Bone::BackLeft | Bone::BackRight | Bone::FootLeft | Bone::FootRight => {
                (space.point(base_c + at), Part::Body, Part::Body.color_group())
            }
            Bone::Tail => (space.point(tail_end_pt + at), Part::Tail, Part::Tail.color_group()),
        };
        fig.add_parts(&rig.parts, Some(cat), false, attachments);

        // 6. Data-driven 12-group SDF configuration (seamless mochi fusion, 0 legs!).
        fig.group_blend = [[0.0; 4]; MAX_GROUPS];
        fig.group_crease = [[0.0; 4]; MAX_GROUPS];
        let ball_fade = 1.0 - smooth(0.45, 0.85, fig.ball);
        fig.group_blend[Part::Body as usize] = [4.5, 0.0, 0.0, GRP_ACTIVE as f32];
        // Skull melts seamlessly into the blob dome (high fuse_k = 7.5, NO neck crease!).
        fig.group_blend[Part::Skull as usize] = [2.0, 7.5, 1.0, GRP_ACTIVE as f32];
        if rig.ears.shape != EarShape::None {
            fig.configure_ear_groups(ball_fade);
        }
        if arm_style != ArmStyle::None {
            for part in [Part::LegFL, Part::LegFR] {
                fig.group_blend[part as usize] = [1.5, 3.8, 0.6, GRP_ACTIVE as f32];
                fig.group_crease[part as usize] = [0.72 * ball_fade, 0.5, 3.2, part.bit() as f32];
            }
        }
        if rig.tail_style() != TailStyle::None {
            fig.group_blend[Part::Tail as usize] = [1.5, 5.5, 1.0, GRP_ACTIVE as f32];
        }
        if rig.beak_style() != BeakStyle::None {
            fig.configure_beak_group(ball_fade);
        }

        fig.dress(rig);

        // 7. Glossy highlight / painted marks / cute face on the front of the blob dome!
        let trunk = Trunk {
            space,
            spine: [base_c, base_c.midpoint(crown_c), crown_c],
            radii: [rx_base * 0.8, 18.0, 15.0],
            dorsal: vec3(0.0, 0.0, -1.0),
            ahead: Vec3::Y,
        };
        fig.painted(&rig.marks, &head, Some(&trunk));
        fig.face(cat, &head, rig);
        fig.marks = fig.strokes.len();

        // 8. Foreground parts & screen-space effects.
        let crown = head.seen(Vec3::ZERO).truncate();
        fig.add_parts(&rig.parts, Some(cat), true, attachments);
        fig.effects(cat, crown);

        // 9. Ground shadow (scales softly with squash & jump height).
        let sq_w = (1.0 / pose.squash.clamp(0.72, 1.32).sqrt()).clamp(0.82, 1.24);
        fig.shadow_center = vec2(0.0, 2.5);
        fig.shadow_radii = vec2(24.0 * sq_w * pose.shadow_scale, 10.5 * sq_w * pose.shadow_scale);
        fig.shadow_alpha = shadow_alpha(cat);
        fig
    }
}
