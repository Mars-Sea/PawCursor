//! What pets do of their own at the edges of the screen, through the same
//! input as they get from a mouse.
use cat_cursor::{
    cat::{Cat, Input, ScreenBounds, SurfaceEdge},
    pet::{EdgeSide, Pet, Trigger},
};
use glam::Vec2;
use std::path::Path;

const DT: f32 = 1.0 / 60.0;
const SCREEN: Vec2 = Vec2::new(1000.0, 700.0);
const COLORS: &str = "[colors]\nfur='#222222'\nline='#111111'\neye='#eeeeee'\nlid='#333333'\n";

fn open(name: &str) -> Pet {
    Pet::built_in(name).unwrap_or_else(|| {
        let from = if name == "bond-rig" { "pets" } else { "examples/pets" };
        Pet::open(&Path::new(from).join(name)).unwrap()
    })
}

/// Every pet that comes with the program.
fn all() -> Vec<(String, Pet)> {
    let mut names: Vec<String> = ["pets", "examples/pets"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("pet.toml").exists())
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    names.sort();
    assert!(names.len() >= 11, "{names:?}");
    names.into_iter().map(|name| (name.clone(), open(&name))).collect()
}

fn made(more: &str) -> Pet {
    Pet::from_toml("test", &format!("format = 1\nname = 'Test'\n{COLORS}{more}")).unwrap()
}

struct Desk {
    cat: Cat,
    does: Vec<Trigger>,
    pointer: Vec2,
}

impl Desk {
    fn new(pet: &Pet, bounds: ScreenBounds) -> Self {
        let mut cat = Cat::new(SCREEN / 2.0);
        cat.set_manner(pet.manner.clone());
        cat.set_screen_bounds(bounds);
        Desk { cat, does: pet.manner.actions.iter().map(|a| a.on).collect(), pointer: SCREEN / 2.0 }
    }

    fn at(pet: &Pet, spot: Vec2) -> Self {
        let mut desk = Self::new(pet, ScreenBounds::all_edges(Vec2::ZERO, SCREEN));
        desk.go(spot, 400.0);
        desk
    }

    fn step(&mut self) {
        self.cat.update(DT, Input::at(self.pointer));
    }

    fn go(&mut self, spot: Vec2, speed: f32) {
        while self.pointer != spot {
            let gap = spot - self.pointer;
            self.pointer =
                if gap.length() <= speed * DT { spot } else { self.pointer + gap.normalize() * speed * DT };
            self.step();
        }
    }

    fn does(&self) -> Option<Trigger> {
        self.cat.action_index().map(|i| self.does[i])
    }

    /// Everything it does of its own while the pointer rests.
    fn watch(&mut self, seconds: f32) -> Vec<Trigger> {
        let mut seen = vec![];
        for _ in 0..(seconds / DT) as usize {
            self.step();
            if let Some(on) = self.does()
                && !seen.contains(&on)
            {
                seen.push(on);
            }
        }
        seen
    }
}

const LEFT: Vec2 = Vec2::new(4.0, 350.0);
const RIGHT: Vec2 = Vec2::new(996.0, 350.0);
const TOP: Vec2 = Vec2::new(450.0, 4.0);
const BOTTOM: Vec2 = Vec2::new(450.0, 696.0);

#[test]
fn pets_have_their_own_idles_at_every_edge() {
    for (name, pet) in all() {
        assert_eq!(pet.manner.warnings(), Vec::<String>::new(), "{name}");
        for (spot, side, idle) in [
            (LEFT, EdgeSide::Wall, Trigger::WallIdle),
            (RIGHT, EdgeSide::Wall, Trigger::WallIdle),
            (TOP, EdgeSide::Ceiling, Trigger::CeilingIdle),
            (BOTTOM, EdgeSide::Floor, Trigger::FloorIdle),
        ] {
            let mut desk = Desk::at(&pet, spot);
            desk.watch(0.5);
            assert_eq!(desk.cat.edge_side(), Some(side), "{name} at {spot}");
            assert!(desk.watch(6.0).contains(&idle), "{name} never does {idle:?} at {spot}");
        }
    }
}

#[test]
fn no_two_pets_do_the_same_at_an_edge() {
    let mut seen: Vec<(String, String)> = vec![];
    for (name, pet) in all() {
        for action in pet.manner.actions.iter().filter(|a| a.on.at_edge()) {
            let mut unnamed = action.clone();
            unnamed.id = None;
            let does = format!("{unnamed:?}");
            if let Some((other, _)) = seen.iter().find(|(_, d)| *d == does) {
                panic!("{name} and {other} have the same {}", action.on.name());
            }
            seen.push((name.clone(), does));
        }
    }
}

#[test]
fn one_that_hovers_below_the_top_shows_its_face() {
    let mut desk = Desk::at(&open("bluebird"), TOP);
    for way in [650.0, 300.0] {
        desk.go(Vec2::new(way, 4.0), 150.0);
        desk.watch(1.5);
        assert_eq!(desk.cat.surface_edge(), SurfaceEdge::Ceiling);
        assert!(desk.cat.facing().sin() > 0.5, "turns its back at {way}");
        assert!(desk.cat.screen().y > 75.0, "out of the screen at {way}");
    }
}

#[test]
fn an_action_shows_on_top_of_the_way_it_is_held() {
    let action = |on| format!("[[actions]]\non='{on}'\nseconds=2\nevery=[0.5,0.5]\n[actions.tracks]\nchest_y=[[0,0],[0.2,15],[0.8,15],[1,0]]\n");
    let (plain, own) = (made(""), made(&(action("wall_idle") + &action("ceiling_idle"))));
    for spot in [LEFT, TOP] {
        let mut desks = [&plain, &own].map(|pet| Desk::at(pet, spot));
        let mut most = 0.0_f32;
        for _ in 0..180 {
            desks.iter_mut().for_each(Desk::step);
            most = most.max(desks[1].cat.pose.chest.y - desks[0].cat.pose.chest.y);
        }
        assert!((13.0..18.0).contains(&most), "{most} at {spot}");
    }
}

#[test]
fn what_it_does_as_it_goes_along_an_edge_stays_there() {
    let pet = made("[[actions]]\non='wall_move'\n[actions.tracks]\ntail_lift=[[0,70],[1,70]]\n");
    let plain = made("");
    let lift = |pet: &Pet, from: Vec2, to: Vec2| {
        let mut desk = Desk::at(pet, from);
        desk.go(to, 150.0);
        desk.cat.pose.tail_lift.to_degrees()
    };
    let up = (Vec2::new(4.0, 500.0), Vec2::new(4.0, 250.0));
    let away = (Vec2::new(400.0, 500.0), Vec2::new(400.0, 250.0));
    assert!(lift(&pet, up.0, up.1) - lift(&plain, up.0, up.1) > 50.0);
    assert!((lift(&pet, away.0, away.1) - lift(&plain, away.0, away.1)).abs() < 1.0);
}

#[test]
fn faces_the_way_it_goes_even_if_that_is_slow() {
    for speed in [25.0, 110.0, 400.0] {
        let mut desk = Desk::at(&made(""), LEFT);
        desk.go(Vec2::new(4.0, 550.0), speed);
        assert!(desk.cat.facing().cos() > 0.9, "head down on its way down at {speed}");
        desk.go(Vec2::new(4.0, 200.0), speed);
        assert!(desk.cat.facing().cos() < -0.9, "head up on its way up at {speed}");
    }
    let mut desk = Desk::at(&open("black"), LEFT);
    desk.go(Vec2::new(4.0, 550.0), 200.0);
    desk.watch(1.5);
    assert!(desk.cat.facing().cos() < -0.9, "head up to do its idles");
}

#[test]
fn left_is_the_side_one_sees_it_from() {
    let pet = made("[poses.wall]\nhead_yaw=60\n[poses.ceiling]\nhead_yaw=60\n");
    let mut seen = [false; 2];
    for (from, to) in [
        (Vec2::new(4.0, 250.0), Vec2::new(4.0, 450.0)),
        (Vec2::new(4.0, 450.0), Vec2::new(4.0, 250.0)),
        (Vec2::new(996.0, 250.0), Vec2::new(996.0, 450.0)),
        (Vec2::new(996.0, 450.0), Vec2::new(996.0, 250.0)),
        (Vec2::new(300.0, 4.0), Vec2::new(600.0, 4.0)),
        (Vec2::new(600.0, 4.0), Vec2::new(300.0, 4.0)),
    ] {
        let mut desk = Desk::at(&pet, from);
        desk.go(to, 120.0);
        // Angles grow clockwise from above, and the viewer is at a quarter.
        let looks = (desk.cat.facing() - desk.cat.pose.head_yaw).sin();
        assert!(looks > 0.7, "looks away at {to}: {looks}");
        seen[usize::from(desk.cat.facing().cos() > 0.0)] = true;
    }
    assert_eq!(seen, [true; 2], "both ways around");
}

#[test]
fn stands_still_against_a_wall_and_turns_around_at_the_top() {
    // Without anything of its own to do there, as pets were before.
    let pet = made("[habits]\nwall='none'\nceiling='none'\nsit_after=30\nlie_after=40\nsleep_after=50\n");
    for spot in [LEFT, RIGHT, TOP] {
        let mut desk = Desk::at(&pet, spot);
        desk.watch(2.5);
        assert!(desk.cat.speed < 1.0, "walks on the spot at {spot}, at {}", desk.cat.speed);
        assert!(desk.cat.facing().sin() > 0.5, "turns its back at {spot}");
        assert_eq!(desk.cat.surface_edge(), SurfaceEdge::Ground);
    }
}

#[test]
fn a_pet_that_does_not_climb_goes_up_to_the_wall_and_faces_it() {
    for (spot, sign) in [(LEFT, -1.0), (RIGHT, 1.0)] {
        let mut desk = Desk::at(&open("shiba"), spot);
        desk.watch(1.5);
        assert_eq!(desk.cat.surface_edge(), SurfaceEdge::Ground);
        assert!(desk.cat.facing().cos() * sign > 0.9);
        let gap = (desk.cat.screen().x - if sign < 0.0 { 0.0 } else { SCREEN.x }).abs();
        assert!((42.0..56.0).contains(&gap), "{gap} from the wall");
    }
}

#[test]
fn an_edge_between_two_screens_is_none() {
    for (name, pet) in all() {
        let bounds = ScreenBounds { left: false, bottom: false, ..ScreenBounds::all_edges(Vec2::ZERO, SCREEN) };
        for spot in [LEFT, BOTTOM] {
            let mut desk = Desk::new(&pet, bounds);
            desk.go(spot, 400.0);
            let seen = desk.watch(5.0);
            assert_eq!(desk.cat.edge_side(), None, "{name} at {spot}");
            assert!(!seen.iter().any(|on| on.at_edge()), "{name} at {spot}: {seen:?}");
        }
    }
}

#[test]
fn tells_when_it_comes_to_an_edge_and_when_it_lets_go() {
    let pet = made(
        "[habits]\nedge_idle='drop'\nedge_drop_after=2\n[[actions]]\non='edge_drop'\nseconds=0.6\n[actions.tracks]\nsquash=[[0,0],[0.5,0.1],[1,0]]\n",
    );
    let mut desk = Desk::new(&pet, ScreenBounds::all_edges(Vec2::ZERO, SCREEN));
    let (mut enters, mut drops) = (0, 0);
    let mut count = |desk: &Desk| {
        enters += usize::from(desk.cat.fired(Trigger::EdgeEnter));
        drops += usize::from(desk.cat.fired(Trigger::EdgeDrop));
    };
    while desk.pointer.x > 4.0 {
        desk.pointer.x = (desk.pointer.x - 7.0).max(4.0);
        desk.step();
        count(&desk);
    }
    for _ in 0..240 {
        desk.step();
        count(&desk);
    }
    assert_eq!((enters, drops), (1, 1));
}

#[test]
fn leaving_the_edge_ends_what_it_does_there() {
    for (name, spot) in [("black", TOP), ("shiba", LEFT), ("slime", LEFT)] {
        let mut desk = Desk::at(&open(name), spot);
        while desk.does().is_none() {
            desk.step();
        }
        desk.go(SCREEN / 2.0, 500.0);
        assert!(!desk.does().is_some_and(Trigger::at_edge), "{name}");
        assert_eq!(desk.cat.edge_side(), None, "{name}");
    }
}

#[test]
fn conditions_and_checks_know_the_edges() {
    let pet = made(
        "[[actions]]\non='edge_enter'\nwhen={edge='floor'}\nseconds=0.6\nsay='LOW'\n[[actions]]\non='edge_enter'\nwhen={edge='wall'}\nseconds=0.6\nsay='WALL'\n",
    );
    for (spot, says) in [(LEFT, "WALL"), (BOTTOM, "LOW")] {
        let mut desk = Desk::at(&pet, spot);
        let mut said = desk.cat.says().map(|s| s.0.to_string());
        for _ in 0..60 {
            desk.step();
            said = said.or(desk.cat.says().map(|s| s.0.to_string()));
        }
        assert_eq!(said.as_deref(), Some(says));
    }
    let reach = "[[actions]]\non='wall_idle'\nseconds=1\n[actions.tracks]\nreach_left=[[0,0],[0.5,1],[1,0]]\n";
    let wrong = Pet::from_toml("test", &format!("format = 1\nname = 'Test'\n{COLORS}{reach}"));
    assert!(wrong.is_err_and(|e| e.contains("front_left")));
    let never = made("[[actions]]\non='edge_drop'\nseconds=1\nsay='HI'\n");
    assert!(never.manner.warnings().iter().any(|w| w.contains("edge_drop")));
}
