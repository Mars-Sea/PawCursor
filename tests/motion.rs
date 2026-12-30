use cat_cursor::cat::{Cat, Input, wrap};
use glam::Vec2;

#[test]
fn reversals_keep_one_arc_and_vertical_chases_stay_in_lane() {
    for hz in [60i32, 120] {
        for speed in [60.0, 90.0, 180.0, 300.0, 480.0, 900.0] {
            for axis in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
                let mut cat = Cat::new(Vec2::ZERO);
                let dt = 1.0 / hz as f32;
                let mut turns = 0.0;
                let n = if speed < 120.0 { 2 * hz } else { hz * 3 / 5 };
                for i in -n..=n {
                    let point = axis * (n - i.abs()) as f32 * speed * dt;
                    let prev = cat.facing();
                    cat.update(dt, Input::at(point));
                    if i > 0 {
                        turns += wrap(cat.facing() - prev).abs();
                    }
                }
                let msg = format!("{axis} at {speed}, {hz} Hz, {} degrees", turns.to_degrees());
                assert!(turns.to_degrees() < 215., "{msg}");
                assert!(Vec2::from_angle(cat.facing()).dot(-axis) > 0.85, "{msg}");
                if axis.x == 0.0 {
                    assert!(cat.screen().x.abs() < 3., "{msg}");
                }
            }
        }
    }
}

#[test]
fn big_jumps_leave_room_for_a_run() {
    let mut cat = Cat::new(Vec2::ZERO);
    let ptr = Vec2::new(620.0, 0.0);
    for i in 1..=36 {
        cat.update(1.0 / 60.0, Input::at(ptr));
        if i == 6 {
            assert!((200.0..560.0).contains(&cat.screen().distance(ptr)));
        }
    }
    assert!(cat.screen().distance(ptr) < 48.0);
}

#[test]
fn three_close_clicks_make_three_contacts() {
    let mut cat = Cat::new(Vec2::ZERO);
    let mut count = 0;
    for i in 0..90 {
        let before = cat.impact;
        let mut input = Input::at(Vec2::ZERO);
        input.buttons[0] = matches!(i, 0 | 6 | 12);
        cat.update(1.0 / 60.0, input);
        if before < 0.5 && cat.impact > 0.5 {
            count += 1;
        }
    }
    assert_eq!(count, 3);
}

#[test]
fn repeating_volume_extends_the_call_while_tapping() {
    let mut cat = Cat::new(Vec2::ZERO);
    for i in 0..42 {
        let mut input = Input::at(Vec2::ZERO);
        input.volume = Some(cat_cursor::volume::Volume::key(cat_cursor::volume::Change::Up));
        input.buttons[0] = i == 18;
        cat.update(1.0 / 60.0, input);
        if i > 12 {
            assert!(cat.says().is_some_and(|(_, size)| size > 0.8));
        }
    }
    assert!(cat.facing().sin() > 0.7);
}

#[test]
fn independent_yarn_persists_bounces_and_interacts_without_gluing_to_paws() {
    let mut cat = Cat::new(Vec2::new(200.0, 200.0));
    cat.set_bounds(Vec2::new(0.0, 0.0), Vec2::new(500.0, 400.0));
    cat.yarn_enabled = true;

    // 1. Enabling spawns an independent ball that drops, bounces, and persists at rest.
    let mut landed = false;
    let mut bounced = false;
    for _ in 0..90 {
        cat.update(1.0 / 60.0, Input::at(Vec2::new(200.0, 200.0)));
        let yarn = cat.yarn.expect("independent ball should persist while enabled");
        landed |= yarn.height == 0.0;
        bounced |= landed && yarn.height > 0.5;
    }
    assert!(landed && bounced, "ball should drop and bounce onto the desk");
    let settled_pos = cat.yarn.unwrap().pos;

    // 2. Fast dragging far away from the ball must NOT yank or glue the ball to the cat's paws.
    let mut far_drag = Input { pointer: Vec2::new(360.0, 50.0), buttons: [true, false, false], ..Default::default() };
    cat.update(1.0 / 60.0, far_drag);
    for _ in 0..24 {
        far_drag.pointer.x += 6.0;
        cat.update(1.0 / 60.0, far_drag);
    }
    let after_far_drag = cat.yarn.unwrap();
    assert!(!after_far_drag.held);
    assert!(
        (after_far_drag.pos - settled_pos).length() < 40.0,
        "dragging far from ball should not teleport it to the paws (was {settled_pos:?}, now {:?})",
        after_far_drag.pos
    );

    // 3. Release far drag, move onto the ball, grab and throw it — the cat chases & bats it!
    far_drag.buttons[0] = false;
    cat.update(1.0 / 60.0, far_drag);
    let ball_pos = cat.yarn.unwrap().pos;
    cat.update(1.0 / 60.0, Input::at(ball_pos));
    let mut grab = Input { pointer: ball_pos, buttons: [true, false, false], ..Default::default() };
    cat.update(1.0 / 60.0, grab);
    assert!(cat.yarn.unwrap().held, "pressing on the ball should grab it");
    for _ in 0..10 {
        grab.pointer.x += 8.0;
        cat.update(1.0 / 60.0, grab);
    }
    grab.buttons[0] = false;
    cat.update(1.0 / 60.0, grab);
    let thrown = cat.yarn.unwrap();
    assert!(!thrown.held && thrown.velocity.length() > 100.0, "releasing should fling the ball");

    let mut chased = false;
    let mut batted = false;
    for _ in 0..180 {
        cat.update(1.0 / 60.0, grab);
        let y = cat.yarn.expect("ball should remain on screen after throw");
        chased |= y.chasing;
        batted |= cat.impact > 0.5;
        assert!(y.pos.x >= 0.0 && y.pos.x <= 500.0 && y.pos.y >= 0.0 && y.pos.y <= 400.0);
    }
    assert!(chased && batted, "pet should chase and bat the thrown ball");
}

#[test]
fn moving_again_interrupts_a_stretch() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.begin_stretch();
    for i in 0..40 {
        cat.update(1.0 / 60.0, Input::at(Vec2::X * (i as f32 * 4.0)));
    }
    assert!(cat.screen().x > 95.0);
}

#[test]
fn volume_decays_after_release_and_never_wakes_a_nested_cat() {
    use cat_cursor::volume::{Change, Volume};
    let mut cat = Cat::new(Vec2::ZERO);
    cat.go_to_nest(Vec2::new(160.0, 140.0));
    for _ in 0..180 {
        cat.update(1.0 / 60.0, Input::default());
    }
    assert!(cat.is_settled_in_nest());
    let key = Volume::key(Change::ToggleMute);
    cat.update(1.0 / 60.0, Input { volume: Some(key), ..Default::default() });
    assert_eq!(cat.volume, Some(key));
    assert!(cat.is_settled_in_nest());
    for _ in 0..80 {
        cat.update(1.0 / 60.0, Input::default());
    }
    assert!(cat.volume.is_none() && cat.is_settled_in_nest());
}

#[test]
fn horizontal_return_shows_the_face_before_the_back() {
    for side in [-1.0, 1.0] {
        let mut cat = Cat::new(Vec2::ZERO);
        for frame in -36_i32..=6 {
            let x = side * (36 - frame.abs()) as f32 * 8.0;
            cat.update(1.0 / 60.0, Input::at(Vec2::new(x, 0.0)));
        }
        assert!(cat.facing().sin() > 0.5);
    }
}

#[test]
fn a_short_scroll_unwinds_and_releases_the_paws() {
    for scroll in [-100.0, 100.0] {
        let mut cat = Cat::new(Vec2::ZERO);
        cat.update(1.0 / 60.0, Input { scroll, ..Input::default() });
        let mut peak = 0.0_f32;
        for _ in 0..36 {
            cat.update(1.0 / 60.0, Input::default());
            peak = peak.max(cat.ball);
        }
        assert!(peak > 0.5 && cat.ball < 0.05);
    }
}

#[test]
fn single_click_has_one_lift_and_one_contact_even_when_held() {
    for button in [0, 1] {
        for hz in [30, 60, 120] {
            for hold in [1, hz / 8, hz] {
                let mut cat = Cat::new(Vec2::ZERO);
                let dt = 1.0 / hz as f32;
                let mut lifts = 0;
                let mut contacts = 0;
                for frame in 0..(hold + hz) {
                    let mut input = Input::default();
                    input.buttons[button] = frame < hold;
                    let raised = cat.pose.paws[button].y > 3.0;
                    let hit = cat.impact > 0.45;
                    cat.update(dt, input);
                    lifts += usize::from(!raised && cat.pose.paws[button].y > 3.0);
                    contacts += usize::from(!hit && cat.impact > 0.45);
                    assert!(cat.tap[1 - button] == 0.0);
                }
                assert_eq!((lifts, contacts), (1, 1), "button {button}, {hz} Hz, held {hold}");
            }
        }
    }
}

#[test]
fn white_socks_performs_one_reach_or_one_meow_per_click() {
    use cat_cursor::pet::Pet;
    let pet = Pet::open(std::path::Path::new("examples/pets/lihua-socks")).unwrap();
    for button in [0, 1] {
        let mut cat = Cat::new(Vec2::ZERO);
        cat.set_manner(pet.manner.clone());
        let mut reaches = [0; 2];
        let mut calls = 0;
        for i in 0..120 {
            let mut input = Input::default();
            input.buttons[button] = i < 5;
            let before = cat.pose;
            let mouth = cat.mouth;
            cat.update(1.0 / 60.0, input);
            for (p, count) in reaches.iter_mut().enumerate() {
                *count += usize::from(before.paws[p].z < 27.0 && cat.pose.paws[p].z >= 27.0);
            }
            calls += usize::from(mouth < 0.5 && cat.mouth >= 0.5);
        }
        let expected = if button == 0 { ([1, 0], 0) } else { ([0, 0], 1) };
        assert_eq!((reaches, calls), expected);
    }
}

#[test]
fn genuine_double_clicks_keep_both_contacts() {
    for sequence in [[0, 0], [1, 1], [0, 1], [1, 0]] {
        let mut cat = Cat::new(Vec2::ZERO);
        let mut paws = Vec::new();
        for frame in 0..90 {
            let before = cat.impact;
            let mut input = Input::default();
            if frame == 0 || frame == 6 {
                input.buttons[sequence[frame / 6]] = true;
            }
            cat.update(1.0 / 60.0, input);
            if before < 0.45 && cat.impact > 0.45 {
                paws.push(usize::from(cat.tap[1] > cat.tap[0]));
            }
        }
        assert_eq!(paws, sequence);
    }
}

#[test]
fn fast_sweeps_and_reversals_run_continuously_then_settle() {
    for hz in [30, 60, 120, 144] {
        let dt = 1.0 / hz as f32;
        for speed in [1200., 3600., 6000., 9600., 18000.] {
            for axis in [Vec2::X, Vec2::Y, Vec2::new(0.8, -0.6)] {
                for drag in [false, true] {
                    let mut cat = Cat::new(Vec2::ZERO);
                    let mut input = Input::default();
                    input.buttons[0] = drag;
                    cat.update(dt, input);
                    let mut peak_gap = 0.0_f32;
                    for i in 0..hz {
                        input.pointer += axis * (speed * dt * if i < hz / 2 { 1. } else { -1. });
                        let before = cat.screen();
                        cat.update(dt, input);
                        let gap = input.pointer.distance(cat.screen());
                        peak_gap = peak_gap.max(gap);
                        // Even at extreme sweep speeds, never collapse the whole gap in one sample.
                        let initial = input.pointer.distance(before);
                        assert!(
                            before.distance(cat.screen()) <= initial * 0.36 + 6.0,
                            "{hz} Hz, {speed}/s, {axis}, drag={drag}, frame {i}: {gap}"
                        );
                    }
                    assert!(peak_gap > 70.0 && peak_gap < speed * 0.5 + 40.0, "{hz} Hz {speed}/s: {peak_gap}");
                    for _ in 0..2 * hz {
                        cat.update(dt, input);
                    }
                    assert!(cat.screen().distance(input.pointer) < 39.);
                }
            }
        }
    }
}

#[test]
fn chasing_resumes_when_a_jump_turns_into_a_sweep() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.update(1. / 60., Input::at(Vec2::X * 900.));
    for i in 1..=12 {
        let point = Vec2::X * (900. + i as f32 * 160.);
        let prev = cat.screen();
        cat.update(1. / 60., Input::at(point));
        let step = cat.screen().x - prev.x;
        assert!((20.0..160.0).contains(&step), "frame {i}: {step}");
        assert!(point.distance(cat.screen()) > 100.);
    }
    for _ in 0..90 {
        cat.update(1. / 60., Input::at(Vec2::X * 2820.));
    }
    assert!(cat.screen().distance(Vec2::X * 2820.) < 39.);
}

#[test]
fn shake_animations_play_in_place_then_run_to_pointer_without_teleporting() {
    use cat_cursor::signals::Shake;
    let dt = 1. / 60.;
    for (shake, duration_frames) in [(Shake::Gentle, 150), (Shake::Hard, 156)] {
        let mut cat = Cat::new(Vec2::ZERO);
        let start = cat.screen();
        cat.update(dt, Input { shake: Some(shake), ..Default::default() });
        let mut peaked = false;
        let far = Vec2::new(720.0, 120.0);
        // Move pointer far away (and even click) while Purr / Fall plays: pet must stay in place.
        for i in 1..=duration_frames {
            let t = (i as f32 / 30.0).min(1.0);
            let point = far * t;
            let click = i == 60;
            cat.update(dt, Input { pointer: point, buttons: [click, false, false], ..Default::default() });
            peaked |= cat.dizzy.max(cat.purr) > 0.5;
            assert!(
                cat.screen().distance(start) < 0.5,
                "{shake:?} slid away at frame {i}: start={start:?} now={:?}",
                cat.screen()
            );
        }
        assert!(peaked, "{shake:?} should have played its animation in place");

        // Once finished, the pet must run smoothly to the pointer (even if the pointer keeps moving),
        // never teleporting in a single frame.
        let mut prev = cat.screen();
        let mut max_step = 0.0_f32;
        let mut peak_speed = 0.0_f32;
        let mut mid_flight_frames = 0;
        let mut target = far;
        for i in 0..120 {
            if i < 30 {
                target.x += 4.0;
            }
            cat.update(dt, Input::at(target));
            let now = cat.screen();
            let step = now.distance(prev);
            max_step = max_step.max(step);
            peak_speed = peak_speed.max(cat.speed);
            if now.distance(start) > 80.0 && now.distance(target) > 120.0 {
                mid_flight_frames += 1;
            }
            prev = now;
        }
        assert!(max_step < 30.0, "{shake:?} teleported in one frame: max_step={max_step}");
        assert!(peak_speed > 300.0, "{shake:?} should gallop back to cursor: peak_speed={peak_speed}");
        assert!(mid_flight_frames >= 10, "{shake:?} arrived too abruptly: mid_flight_frames={mid_flight_frames}");
        assert!(cat.screen().distance(target) < 48.0, "{shake:?} did not reach cursor: {:?}", cat.screen());
    }
}

#[test]
fn custom_shake_action_plays_in_place_then_runs_to_pointer() {
    use cat_cursor::{pet::Pet, signals::Shake};
    let pet = Pet::open(std::path::Path::new("examples/pets/shiba")).unwrap();
    let mut cat = Cat::new(Vec2::ZERO);
    cat.set_manner(pet.manner.clone());
    let dt = 1. / 60.;
    let start = cat.screen();
    cat.update(dt, Input { shake: Some(Shake::Gentle), ..Default::default() });
    let far = Vec2::new(-640.0, 40.0);
    // Shiba's custom shake action lasts 1.8s (108 frames): must stay planted for the whole spin.
    for i in 1..=104 {
        let point = far * (i as f32 / 24.0).min(1.0);
        cat.update(dt, Input::at(point));
        assert!(cat.screen().distance(start) < 0.5, "custom shake moved at frame {i}: {:?}", cat.screen());
    }
    let mut prev = cat.screen();
    let mut max_step = 0.0_f32;
    let mut peak_speed = 0.0_f32;
    for _ in 0..110 {
        cat.update(dt, Input::at(far));
        let now = cat.screen();
        max_step = max_step.max(now.distance(prev));
        peak_speed = peak_speed.max(cat.speed);
        prev = now;
    }
    assert!(max_step < 30.0, "custom shake teleported after finishing: max_step={max_step}");
    assert!(peak_speed > 300.0, "custom shake should run to pointer: peak_speed={peak_speed}");
    assert!(cat.screen().distance(far) < 48.0, "custom shake did not reach pointer: {:?}", cat.screen());
}

#[test]
fn yarn_chase_returns_by_running_without_teleporting() {
    let dt = 1. / 60.;
    // 1. Finishing all yarn rallies far from the cursor must run back smoothly, never snap.
    let mut cat = Cat::new(Vec2::new(80.0, 200.0));
    cat.set_bounds(Vec2::new(0.0, 0.0), Vec2::new(900.0, 450.0));
    cat.yarn_enabled = true;
    cat.toss_yarn(Some(Vec2::new(620.0, 200.0)), Vec2::new(120.0, 0.0));

    let ptr = Vec2::new(80.0, 200.0);
    let mut prev = cat.screen();
    let mut max_step = 0.0_f32;
    let mut max_far = 0.0_f32;
    let mut returned = false;
    for _ in 0..420 {
        cat.update(dt, Input::at(ptr));
        let now = cat.screen();
        max_step = max_step.max(now.distance(prev));
        max_far = max_far.max(now.distance(ptr));
        if max_far > 350.0 && now.distance(ptr) < 48.0 && cat.yarn.is_some_and(|y| !y.chasing) {
            returned = true;
            break;
        }
        prev = now;
    }
    assert!(max_far > 350.0, "cat should have chased the yarn far away: max_far={max_far}");
    assert!(returned, "cat should return to the cursor after finishing yarn rallies");
    assert!(max_step < 30.0, "cat teleported after yarn chase: max_step={max_step}");

    // 2. Interrupting a yarn chase mid-sprint by moving the mouse must also run back smoothly.
    let mut interrupted = Cat::new(Vec2::new(80.0, 200.0));
    interrupted.set_bounds(Vec2::new(0.0, 0.0), Vec2::new(900.0, 450.0));
    interrupted.yarn_enabled = true;
    interrupted.toss_yarn(Some(Vec2::new(700.0, 200.0)), Vec2::new(60.0, 0.0));
    for _ in 0..60 {
        interrupted.update(dt, Input::at(ptr));
    }
    assert!(interrupted.screen().distance(ptr) > 300.0);
    let mut prev = interrupted.screen();
    let mut max_step = 0.0_f32;
    let mut target = ptr;
    for i in 0..120 {
        if i < 20 {
            target.x += 5.0;
        }
        interrupted.update(dt, Input::at(target));
        let now = interrupted.screen();
        max_step = max_step.max(now.distance(prev));
        prev = now;
    }
    assert!(max_step < 30.0, "cat teleported when yarn chase was interrupted: max_step={max_step}");
    assert!(interrupted.screen().distance(target) < 48.0, "cat did not reach pointer: {:?}", interrupted.screen());
}

#[test]
fn screen_edges_drive_species_specific_climbing_hanging_clinging_and_clamping() {
    use cat_cursor::{
        cat::{ScreenBounds, SurfaceEdge},
        pet::Pet,
    };
    let dt = 1. / 60.;
    let bounds = ScreenBounds::all_edges(Vec2::ZERO, Vec2::new(1000.0, 700.0));

    // 1. Default cat must NOT enter edge state while still in the middle of the screen;
    //    it runs upright to the edge first, then latches once it arrives.
    let black = Pet::built_in("black").unwrap();
    let mut cat = Cat::new(Vec2::new(600.0, 350.0));
    cat.set_manner(black.manner.clone());
    cat.set_screen_bounds(bounds);

    // Jump mouse straight to the left bezel while pet is still far away in the middle.
    cat.update(dt, Input::at(Vec2::new(8.0, 350.0)));
    assert_eq!(cat.surface_edge(), SurfaceEdge::Ground, "pet must not latch while still in the middle of the screen");
    assert!(cat.screen().x > 300.0);

    // After running to the left edge, it latches cleanly onto LeftWall.
    for _ in 0..90 {
        cat.update(dt, Input::at(Vec2::new(8.0, 320.0)));
    }
    assert_eq!(cat.surface_edge(), SurfaceEdge::LeftWall);
    assert!(cat.screen().x >= 0.0 && cat.screen().x <= 16.0, "left wall x={}", cat.screen().x);
    let fig = black.figure(&cat);
    assert!(!fig.prims.is_empty() && !fig.overflowed);

    // While latched on an edge, shakes (dizzy/purr), scrolling, loading, and long idle
    // must NOT detach the pet or make it sleep/fall.
    for i in 0..480 {
        let shake = match i {
            10 => Some(cat_cursor::signals::Shake::Gentle),
            30 => Some(cat_cursor::signals::Shake::Hard),
            _ => None,
        };
        let scroll = if i == 50 { 40.0 } else { 0.0 };
        cat.update(
            dt,
            Input { pointer: Vec2::new(8.0, 320.0), shake, scroll, loading: i > 60 && i < 120, ..Default::default() },
        );
        assert_eq!(cat.surface_edge(), SurfaceEdge::LeftWall, "edge detached at frame {i}");
        assert!(cat.dizzy < 0.01 && cat.fall < 0.01 && cat.purr < 0.01 && cat.ball < 0.01);
        assert!(cat.sit < 0.05 && cat.sleep < 0.01);
    }

    // Climb along left wall up to the top ceiling -> transitions to Ceiling crawl once pet reaches corner.
    for i in 1..=80 {
        let p = Vec2::new(8.0, 320.0).lerp(Vec2::new(120.0, 6.0), i as f32 / 80.0);
        cat.update(dt, Input::at(p));
    }
    for _ in 0..60 {
        cat.update(dt, Input::at(Vec2::new(260.0, 6.0)));
    }
    assert_eq!(cat.surface_edge(), SurfaceEdge::Ceiling);
    assert!(cat.screen().y >= 16.0 && cat.screen().y <= 36.0, "ceiling y={}", cat.screen().y);
    let fig = black.figure(&cat);
    assert!(!fig.prims.is_empty() && !fig.overflowed);

    // Explicit `edge_idle = "drop"` still drops gracefully after `edge_drop_after` seconds.
    let drop_pet = Pet::from_toml(
        "dropper",
        "format = 2\nname = \"Dropper\"\n[colors]\nfur = \"#222222\"\nline = \"#111111\"\neye = \"#eeeeee\"\nlid = \"#333333\"\n[habits]\nwall = \"climb\"\nceiling = \"crawl\"\nedge_idle = \"drop\"\nedge_drop_after = 2.0\n",
    )
    .unwrap();
    let mut dropper = Cat::new(Vec2::new(260.0, 20.0));
    dropper.set_manner(drop_pet.manner.clone());
    dropper.set_screen_bounds(bounds);
    for _ in 0..30 {
        dropper.update(dt, Input::at(Vec2::new(260.0, 6.0)));
    }
    assert_eq!(dropper.surface_edge(), SurfaceEdge::Ceiling);
    for _ in 0..150 {
        dropper.update(dt, Input::at(Vec2::new(260.0, 6.0)));
    }
    assert_eq!(dropper.surface_edge(), SurfaceEdge::Ground, "explicit drop pet should release after edge_drop_after");

    // 2. Monkey-style pet with `ceiling = "hang"` grips high overhead and stays upright.
    let monkey_pet = Pet::from_toml(
        "monkey",
        "format = 2\nmorphology = \"biped\"\nname = \"Monkey\"\n[colors]\nfur = \"#8B5A2B\"\nline = \"#3A2010\"\neye = \"#222222\"\nlid = \"#5A3A1B\"\n[habits]\nwall = \"climb\"\nceiling = \"hang\"\nedge_idle = \"stay\"\n",
    )
    .unwrap();
    let mut monkey = Cat::new(Vec2::new(400.0, 200.0));
    monkey.set_manner(monkey_pet.manner.clone());
    monkey.set_screen_bounds(bounds);
    for _ in 0..90 {
        monkey.update(dt, Input::at(Vec2::new(420.0, 5.0)));
    }
    assert_eq!(monkey.surface_edge(), SurfaceEdge::Ceiling);
    assert!(
        monkey.pose.paws[0].y > 42.0 && monkey.pose.paws[1].y > 42.0,
        "monkey paws should grip top bar: {:?}",
        monkey.pose.paws
    );
    assert!(!monkey_pet.figure(&monkey).overflowed);

    // 3. Slime clings to right wall and stays latched indefinitely (`EdgeIdle::Stay`).
    let slime_pet = Pet::open(std::path::Path::new("examples/pets/slime")).unwrap();
    let mut slime = Cat::new(Vec2::new(600.0, 350.0));
    slime.set_manner(slime_pet.manner.clone());
    slime.set_screen_bounds(bounds);
    for _ in 0..500 {
        slime.update(dt, Input::at(Vec2::new(995.0, 350.0)));
    }
    assert_eq!(slime.surface_edge(), SurfaceEdge::RightWall, "slime should stay clung to wall");
    assert!(!slime_pet.figure(&slime).overflowed);

    // 4. Shiba (`wall = "none", ceiling = "none"`) stays grounded and clamped inside screen margins.
    let shiba_pet = Pet::open(std::path::Path::new("examples/pets/shiba")).unwrap();
    let mut shiba = Cat::new(Vec2::new(300.0, 300.0));
    shiba.set_manner(shiba_pet.manner.clone());
    shiba.set_screen_bounds(bounds);
    for _ in 0..90 {
        shiba.update(dt, Input::at(Vec2::new(2.0, 2.0)));
    }
    assert_eq!(shiba.surface_edge(), SurfaceEdge::Ground);
    assert!(shiba.screen().x >= 40.0 && shiba.screen().y >= 50.0, "shiba clipped off edge: {:?}", shiba.screen());

    // 5. Open inner multi-monitor seam (`left = false`) never latches onto a wall.
    let mut open_left = bounds;
    open_left.left = false;
    let mut cross = Cat::new(Vec2::new(200.0, 350.0));
    cross.set_manner(black.manner.clone());
    cross.set_screen_bounds(open_left);
    for _ in 0..90 {
        cross.update(dt, Input::at(Vec2::new(4.0, 350.0)));
    }
    assert_eq!(cross.surface_edge(), SurfaceEdge::Ground, "shared inner monitor seam must not trigger wall climb");
}

#[test]
fn a_fast_drag_respects_the_pets_own_follow_distance() {
    use cat_cursor::pet::Manner;
    for reach in [24.0, 64.0] {
        let mut manner = Manner::default();
        manner.motion.follow_distance = reach;
        let mut cat = Cat::new(Vec2::ZERO);
        cat.set_manner(manner.into());
        let dt = 1. / 60.;
        let mut input = Input { buttons: [true, false, false], ..Default::default() };
        cat.update(dt, input);
        input.pointer.x = 850.;
        cat.update(dt, input);
        let gap = input.pointer.x - cat.screen().x;
        assert!(gap > 780.0, "drag snapped across the screen: {gap} at {reach}");
        for _ in 0..60 {
            cat.update(dt, input);
        }
        assert!((input.pointer.x - cat.screen().x - reach).abs() < 0.5);
    }
}

#[test]
fn follow_speed_scales_center_and_edge_tracking_and_busy_away_tracks_stationary_acts() {
    use cat_cursor::{
        cat::{ScreenBounds, SurfaceEdge},
        signals::Shake,
    };
    let dt = 1.0 / 60.0;

    // 1. Center tracking: slower presets visibly trail without rubber-band teleporting,
    //    while faster presets tighten noticeably over 100%.
    let mut presets: Vec<(u32, Cat)> = [60, 80, 100, 130, 160]
        .into_iter()
        .map(|p| {
            let mut c = Cat::new(Vec2::new(100.0, 300.0));
            c.set_follow_speed(p);
            (p, c)
        })
        .collect();
    // Sweep 540 cat units right in 0.3s (1800 units/s).
    let end_p = Vec2::new(640.0, 300.0);
    for step in 1..=18 {
        let p = Vec2::new(100.0 + step as f32 * 30.0, 300.0);
        for (_, cat) in &mut presets {
            cat.update(dt, Input::at(p));
        }
    }
    let x_of = |pct: u32| presets.iter().find(|(p, _)| *p == pct).unwrap().1.screen().x;
    let gap_of = |pct: u32| end_p.x - x_of(pct);
    // 60% must trail far behind (> 300 units), not stay rubber-banded within ~100 units.
    assert!(gap_of(60) > 350.0, "60% should visibly trail far behind on a sweep, gap={}", gap_of(60));
    assert!(
        gap_of(80) > 180.0 && gap_of(80) < gap_of(60) - 60.0,
        "80% ({}) should trail noticeably between 60% ({}) and 100% ({})",
        gap_of(80),
        gap_of(60),
        gap_of(100)
    );
    assert!((150.0..190.0).contains(&gap_of(100)), "standard pursuit gap={}", gap_of(100));
    for pair in [60, 80, 100, 130, 160].windows(2) {
        assert!(gap_of(pair[0]) > gap_of(pair[1]) + 10.0, "presets {pair:?} should feel distinct");
    }
    // After pointer stops, 60% keeps walking smoothly (never freezes/sits mid-way) and arrives cleanly.
    let slow = &mut presets[0].1;
    let mut prev = slow.screen();
    let mut max_step = 0.0_f32;
    for frame in 0..180 {
        slow.update(dt, Input::at(end_p));
        let now = slow.screen();
        max_step = max_step.max(now.distance(prev));
        if end_p.distance(now) > 80.0 {
            assert!(!slow.is_repositioning(), "60% froze into repositioning while still trailing at frame {frame}");
            assert!(slow.sit < 0.01, "60% started sitting mid-walk at frame {frame}");
        }
        prev = now;
    }
    assert!(max_step < 10.0, "60% should never teleport/snap: max_step={max_step}");
    assert!(end_p.distance(slow.screen()) < 48.0, "60% should finish catching up cleanly: {:?}", slow.screen());

    // 2. Sudden large pointer jump at 60% walks smoothly instead of dashing/snapping in 1 frame.
    let mut jump_slow = Cat::new(Vec2::new(100.0, 300.0));
    jump_slow.set_follow_speed(60);
    let jump_target = Vec2::new(800.0, 300.0);
    jump_slow.update(dt, Input::at(jump_target));
    assert!(
        jump_target.x - jump_slow.screen().x > 650.0,
        "60% must not snap on a sudden jump, x={}",
        jump_slow.screen().x
    );

    // 3. Edge tracking: climbing speed along a wall scales noticeably with follow_speed.
    let bounds = ScreenBounds::all_edges(Vec2::ZERO, Vec2::new(1000.0, 700.0));
    let mut edge_slow = Cat::new(Vec2::new(980.0, 500.0));
    edge_slow.set_screen_bounds(bounds);
    edge_slow.set_follow_speed(60);
    let mut edge_fast = Cat::new(Vec2::new(980.0, 500.0));
    edge_fast.set_screen_bounds(bounds);
    edge_fast.set_follow_speed(160);
    for _ in 0..40 {
        edge_slow.update(dt, Input::at(Vec2::new(995.0, 500.0)));
        edge_fast.update(dt, Input::at(Vec2::new(995.0, 500.0)));
    }
    assert_eq!(edge_slow.surface_edge(), SurfaceEdge::RightWall);
    assert_eq!(edge_fast.surface_edge(), SurfaceEdge::RightWall);
    for step in 1..=15 {
        let p = Vec2::new(995.0, 500.0 - step as f32 * 28.0);
        edge_slow.update(dt, Input::at(p));
        edge_fast.update(dt, Input::at(p));
    }
    assert!(
        edge_fast.screen().y < edge_slow.screen().y - 120.0,
        "160% edge climb (y={}) should track dramatically closer than 60% (y={})",
        edge_fast.screen().y,
        edge_slow.screen().y
    );

    // 4. Stationary long actions report `is_busy_away()` while active so right-click menu shrink ignores them.
    let mut cat = Cat::new(Vec2::new(300.0, 300.0));
    assert!(!cat.is_busy_away());
    cat.update(dt, Input { pointer: Vec2::new(300.0, 300.0), shake: Some(Shake::Hard), ..Default::default() });
    assert!(cat.is_busy_away(), "hard shake fall animation must report is_busy_away()");
}

#[test]
fn standard_pursuit_has_the_same_lag_on_the_ground_at_edges_and_after_a_shake() {
    use cat_cursor::cat::{ScreenBounds, SurfaceEdge};
    use cat_cursor::signals::Shake;
    let bounds = ScreenBounds::all_edges(Vec2::ZERO, Vec2::splat(6000.0));
    for (start, axis, edge, offset, shake) in [
        (Vec2::splat(500.), Vec2::X, SurfaceEdge::Ground, 36., false),
        (Vec2::splat(500.), Vec2::X, SurfaceEdge::Ground, 36., true),
        (Vec2::new(500., 4.), Vec2::X, SurfaceEdge::Ceiling, 32., false),
        (Vec2::new(4., 500.), Vec2::Y, SurfaceEdge::LeftWall, 26., false),
        (Vec2::new(5996., 500.), Vec2::Y, SurfaceEdge::RightWall, 26., false),
        (Vec2::new(500., 5996.), Vec2::X, SurfaceEdge::Ground, 36., false),
    ] {
        let mut cat = Cat::new(start);
        cat.set_screen_bounds(bounds);
        let dt = 1.0 / 60.0;
        for _ in 0..30 {
            cat.update(dt, Input::at(start));
        }
        if shake {
            cat.update(dt, Input { shake: Some(Shake::Gentle), ..Input::at(start) });
            for _ in 0..150 {
                cat.update(dt, Input::at(start));
            }
            assert!(cat.is_busy_away());
        }
        for i in 1..=180 {
            let p = start + axis * (15.0 * i as f32);
            cat.update(dt, Input::at(p));
            if i >= 120 {
                assert_eq!(cat.surface_edge(), edge);
                let lag = (p - cat.screen()).dot(axis) - offset;
                assert!((lag - 70.7).abs() < 2.0, "{edge:?} shake={shake} lag={lag}");
            }
        }
    }
}

#[test]
fn follow_percent_is_continuous_through_standard_at_different_refresh_rates() {
    for hz in [60, 120, 144] {
        let mut last = f32::INFINITY;
        for percent in [99, 100, 101] {
            let mut cat = Cat::new(Vec2::ZERO);
            cat.set_follow_speed(percent);
            for i in 1..=hz {
                cat.update(1.0 / hz as f32, Input::at(Vec2::X * (900.0 * i as f32 / hz as f32)));
            }
            let gap = 900.0 - cat.screen().x;
            assert!((102.0..116.0).contains(&gap) && gap < last, "{percent}% at {hz} Hz: {gap}");
            last = gap;
        }
    }
}

#[test]
fn running_past_yarn_can_nudge_it_only_after_contact() {
    let start = Vec2::new(200., 200.);
    let mut cat = Cat::new(start);
    cat.set_bounds(Vec2::ZERO, Vec2::new(500., 400.));
    cat.yarn_enabled = true;
    let dt = 1.0 / 60.0;
    for _ in 0..90 {
        cat.update(dt, Input::at(start));
    }
    let ball = cat.yarn.unwrap().pos;
    let mut touched = false;
    for i in 0..24 {
        let p = Vec2::new(360. + i as f32 * 6., 200.);
        cat.update(dt, Input { buttons: [true, false, false], ..Input::at(p) });
        let yarn = cat.yarn.unwrap();
        assert!(!yarn.held);
        touched |= cat.screen().distance(ball) < 22.;
        if !touched {
            assert!(ball.distance(yarn.pos) < 2.);
        }
    }
    assert!(touched && ball.distance(cat.yarn.unwrap().pos) > 40.);
}
