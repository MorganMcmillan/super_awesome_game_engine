//! A session without a screen: requests, the host's part of a tick, the
//! scene viewport's pointer, and a project's files.

use sage_editor::viewport::{SceneCamera, Tool, boxes, pick, picture};
use sage_editor::{Mode, Project, Request, ScenePointer, Session};

const GAME: &str = r#"
import sage
from sage import component

@component
class Position:
    x: sage.f32 = 0.0
    y: sage.f32 = 0.0

@component
class Size:
    hx: sage.f32 = 4.0
    hy: sage.f32 = 4.0

@component
class Velocity:
    x: sage.f32 = 0.0
    y: sage.f32 = 0.0

@world.system("move", query="Position, Velocity")
def move(pos: Position, vel: Velocity):
    pos.x += vel.x

world.entity("hero", 1).set(Position(20, 30)).set(Size(5, 5)).set(Velocity(1, 0))
world.entity("rock", 2).set(Position(90, 40)).set(Size(8, 6))
world.entity("ghost", 3).set(Size(1, 1))
"#;

fn session() -> Session {
    let project = Project::open(
        "test",
        vec![("game".into(), GAME.into())],
        None,
        Box::new(|_, _| Ok(())),
    )
    .unwrap();
    Session::new(project, None)
}

fn x_of(s: &Session, sid: u64) -> String {
    let e = s.project.doc.inspect(sid).unwrap();
    let c = e.components.iter().find(|c| c.name == "Position").unwrap();
    c.fields
        .iter()
        .find(|f| f.name == "x")
        .unwrap()
        .text
        .clone()
}

/// The view the tests point at: a 2D camera showing (0, 0) to (160, 90)
/// in a 320x180 view, two view units per world unit.
const VIEW: [f32; 2] = [320.0, 180.0];

fn camera() -> SceneCamera {
    SceneCamera {
        target: [80.0, 45.0, 0.0],
        zoom: 45.0,
        ..SceneCamera::default()
    }
}

/// The pointer over the world point `at`, held or not.
fn pointer(at: [f32; 2], down: bool) -> Option<ScenePointer> {
    let (p, _) = camera().project(VIEW, [at[0], at[1], 0.0]).unwrap();
    Some(ScenePointer {
        at: p,
        size: VIEW,
        over: true,
        down,
        ..ScenePointer::default()
    })
}

/// A session whose view is already framed like [`camera`].
fn session_at() -> Session {
    let mut s = session();
    s.scene_view.camera = camera();
    s.scene_view.framed = true;
    s
}

#[test]
fn requests_have_names_scripts_use_and_unknown_ones_are_refused() {
    for r in Request::ALL {
        assert_eq!(Request::parse(r.name()), Some(r));
    }
    assert_eq!(Request::parse("explode"), None);
}

#[test]
fn play_ticks_the_game_pause_holds_it_step_advances_it_and_stop_puts_it_back() {
    let mut s = session();
    let authored = s.project.doc.scene.write();
    let seen = s.revision();
    s.request(Request::Play);
    s.tick(None);
    assert_eq!(s.project.mode, Mode::Play);
    assert_eq!(s.log, "playing");
    assert!(s.revision() > seen, "the views are told play started");
    let after_play = s.project.tick;
    s.tick(None);
    assert_eq!(s.project.tick, after_play + 1, "a playing game ticks");

    s.request(Request::Pause);
    s.tick(None);
    assert!(s.paused);
    let held = s.project.tick;
    s.tick(None);
    assert_eq!(s.project.tick, held, "paused: no ticks");
    s.request(Request::Step);
    s.tick(None);
    assert_eq!(s.project.tick, held + 1, "step advances a held game by one");

    s.request(Request::Stop);
    s.tick(None);
    assert_eq!(s.project.mode, Mode::Edit);
    assert!(!s.paused, "stopping also resumes");
    assert_eq!(s.project.doc.scene.write(), authored);
    assert_eq!(
        s.project.live_scene().write(),
        authored,
        "the world is back"
    );
}

#[test]
fn step_from_edit_mode_starts_the_game_held_one_tick_in() {
    let mut s = session();
    s.request(Request::Step);
    s.tick(None);
    assert_eq!(s.project.mode, Mode::Play);
    assert_eq!(s.log, "stepped");
    assert!(s.paused, "a stepped game is held, it does not run on");
    assert_eq!(s.project.tick, 1);
    s.tick(None);
    s.tick(None);
    assert_eq!(s.project.tick, 1);
    assert!(s.project.live_scene().write().contains("x=21.0 y=30.0"));
    // Pause resumes it.
    s.request(Request::Pause);
    s.tick(None);
    assert!(!s.paused);
    assert_eq!(s.project.tick, 2);
}

#[test]
fn a_changed_script_reloads_on_the_next_tick_and_an_error_is_kept_for_the_views() {
    let mut s = session();
    s.project
        .set_source(
            "game",
            &GAME.replace("pos.x += vel.x", "pos.x += 2 * vel.x"),
        )
        .unwrap();
    assert!(s.project.stale);
    s.tick(None);
    assert!(!s.project.stale, "live reload");
    assert_eq!(s.project.error, None);

    s.project.set_source("game", "this is not python").unwrap();
    s.tick(None);
    assert!(s.project.error.is_some());
    assert!(
        s.project.stale,
        "the old world stays until the script works"
    );
    // A broken script is not retried every tick.
    let seen = s.revision();
    s.tick(None);
    assert_eq!(s.revision(), seen);
}

#[test]
fn the_viewport_draws_positioned_entities_and_marks_the_selected_one() {
    use sage_core::host::UiDraw;
    let mut s = session_at();
    // The two entities that have a position are boxes (not the ghost); a 2D
    // entity is a box as deep as it is narrow.
    let scene = s.project.doc.scene.clone();
    let b = boxes(&scene);
    assert_eq!(b.iter().map(|b| b.sid).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(b[1].half, [8.0, 6.0, 6.0]);
    // In 2D the box is a rectangle on screen where the camera puts it.
    let cam = camera();
    let (c, _) = cam.project(VIEW, [90.0, 40.0, 0.0]).unwrap();
    assert_eq!(c, [180.0, 100.0]);
    assert_eq!(pick(&scene, &cam, VIEW, c).map(|h| h.sid), Some(2));
    let (empty, _) = cam.project(VIEW, [150.0, 80.0, 0.0]).unwrap();
    assert_eq!(pick(&scene, &cam, VIEW, empty), None);
    // The selected one is outlined in orange, which nothing else is.
    let orange = |f: &sage_core::host::UiFrame| {
        f.draws
            .iter()
            .filter(
                |d| matches!(d, UiDraw::Quad { color, .. } if *color == [0xf2, 0x8c, 0x28, 0xff]),
            )
            .count()
    };
    assert_eq!(
        orange(&picture(&scene, None, &cam, VIEW, false, Tool::Move)),
        0
    );
    s.project.doc.select(Some(2));
    // Face on, the edges along z are points: the front and back outlines.
    assert_eq!(orange(&s.frame()), 8);
    assert_eq!(s.frame().size, VIEW);
}

#[test]
fn the_3d_view_sees_the_same_world_and_picks_through_perspective() {
    let s = session_at();
    let scene = s.project.doc.scene.clone();
    let mut cam = camera();
    cam.three_d = true;
    cam.target = [90.0, 40.0, 0.0];
    // The rock's center is in the middle of the view, and picking there
    // finds it through the perspective camera.
    let (c, depth) = cam.project(VIEW, [90.0, 40.0, 0.0]).unwrap();
    assert!((c[0] - 160.0).abs() < 0.01 && (c[1] - 90.0).abs() < 0.01);
    assert!((depth - cam.distance).abs() < 0.01);
    assert_eq!(pick(&scene, &cam, VIEW, c).map(|h| h.sid), Some(2));
    // Orbiting keeps the target in the middle.
    cam.orbit(40.0, 10.0);
    let (c2, _) = cam.project(VIEW, [90.0, 40.0, 0.0]).unwrap();
    assert!((c2[0] - 160.0).abs() < 0.01 && (c2[1] - 90.0).abs() < 0.01);
    // A point behind the eye is not drawn.
    let eye_side = [90.0, 40.0, cam.distance * 3.0];
    cam.yaw = 0.0;
    cam.pitch = 0.0;
    assert!(cam.project(VIEW, eye_side).is_none());
}

#[test]
fn a_click_selects_and_a_drag_moves_in_whole_units_as_one_undo_step() {
    let mut s = session_at();
    // Press on the hero, a little off its center, and drag.
    s.tick(pointer([21.0, 31.0], true));
    assert_eq!(s.project.doc.selection, Some(1));
    s.tick(pointer([40.3, 31.0], true));
    s.tick(pointer([70.6, 31.0], true));
    s.tick(pointer([70.6, 31.0], false));
    // It kept the offset it was picked up with, and landed on a whole unit.
    assert_eq!(x_of(&s, 1), "70.0");
    assert_eq!(s.project.doc.history.labels().len(), 1, "one step");
    s.project.undo();
    assert_eq!(x_of(&s, 1), "20.0");

    // Without snapping it lands where the pointer put it, to a tenth.
    s.scene_view.snap = 0.0;
    s.tick(pointer([21.0, 31.0], true));
    s.tick(pointer([40.34, 31.0], true));
    s.tick(pointer([40.34, 31.0], false));
    assert_eq!(x_of(&s, 1), "39.3");

    // A press on nothing clears the selection.
    s.tick(pointer([150.0, 80.0], true));
    s.tick(pointer([150.0, 80.0], false));
    assert_eq!(s.project.doc.selection, None);
}

#[test]
fn while_playing_the_viewport_looks_but_does_not_edit() {
    let mut s = session_at();
    s.request(Request::Play);
    s.tick(None);
    let before = s.project.doc.scene.write();
    s.tick(pointer([21.0, 31.0], true));
    s.tick(pointer([60.0, 31.0], true));
    s.tick(pointer([60.0, 31.0], false));
    assert_eq!(s.project.doc.scene.write(), before);
    assert_eq!(s.project.doc.selection, None);
}

#[test]
fn while_playing_the_session_shows_the_running_world_and_a_value_can_be_kept() {
    let mut s = session();
    assert!(s.live().is_none());
    assert!(s.keep(1, "game.Position", "x").is_err(), "nothing runs yet");
    s.request(Request::Play);
    s.tick(None);
    s.tick(None);
    // The hero moves one unit a tick; the authored scene does not.
    let live_x = |s: &Session| {
        let e = sage_editor::document::inspect(s.live().unwrap(), 1).unwrap();
        e.components
            .iter()
            .find(|c| c.name == "Position")
            .unwrap()
            .fields[0]
            .text
            .clone()
    };
    assert_eq!(live_x(&s), "22.0");
    assert_eq!(x_of(&s, 1), "20.0");
    let live = s.live().unwrap().clone();
    assert_eq!(
        boxes(&live)[0].center[0],
        22.0,
        "the viewport shows the game"
    );

    // Keep it: the authored value becomes the runtime one, as one undo step.
    s.keep(1, "game.Position", "x").unwrap();
    assert_eq!(x_of(&s, 1), "22.0");
    assert!(s.keep(1, "game.Position", "nope").is_err());
    assert!(s.keep(9, "game.Position", "x").is_err());

    s.request(Request::Stop);
    s.tick(None);
    s.tick(None);
    assert!(s.live().is_none());
    assert_eq!(x_of(&s, 1), "22.0", "what was kept survives stopping");
    assert!(s.project.live_scene().write().contains("x=22.0 y=30.0"));
    assert_eq!(s.project.doc.history.labels(), ["Set Position.x"]);
    s.project.undo();
    assert_eq!(x_of(&s, 1), "20.0");
}

#[test]
fn entities_the_game_makes_are_listed_as_runtime_only() {
    let spawning = format!(
        "{GAME}\n@world.system(\"spawn\", query=\"Velocity\")\ndef spawn(vel: Velocity):\n    if world.lookup(50) is None:\n        world.entity(\"spark\", 50).set(Position(1, 1))\n"
    );
    let project = Project::open(
        "test",
        vec![("game".into(), spawning)],
        None,
        Box::new(|_, _| Ok(())),
    )
    .unwrap();
    let mut s = Session::new(project, None);
    assert!(s.runtime_only().is_empty());
    s.request(Request::Play);
    s.tick(None);
    s.tick(None);
    let rows = s.runtime_only();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0].sid, rows[0].label.as_str()), (50, "spark #50"));
    s.request(Request::Stop);
    s.tick(None);
    assert!(s.runtime_only().is_empty());
    assert!(!s.project.live_scene().write().contains("spark"));
}

#[test]
fn a_project_saves_to_a_directory_and_opens_from_it_again() {
    let dir = std::env::temp_dir().join(format!("sage-session-{}", std::process::id()));
    let project = Project::open(
        "test",
        vec![("game".into(), GAME.into())],
        None,
        Box::new(|_, _| Ok(())),
    )
    .unwrap();
    let mut s = Session::new(project, Some(dir.clone()));
    s.project
        .doc
        .set_field(1, "game.Position", "x", "55")
        .unwrap();
    s.project
        .settings
        .insert("suggest_by_type".into(), "off".into());
    assert!(s.project.doc.dirty());
    s.request(Request::Save);
    s.tick(None);
    assert_eq!(s.log, format!("saved to {}", dir.display()));
    assert!(!s.project.doc.dirty());

    let again = Project::open_dir(&dir, Box::new(|_, _| Ok(()))).unwrap();
    assert_eq!(again.source("game"), Some(GAME));
    assert_eq!(again.doc.scene.write(), s.project.doc.scene.write());
    assert_eq!(
        again.settings.get("suggest_by_type").map(String::as_str),
        Some("off")
    );
    assert_eq!(again.name, dir.file_name().unwrap().to_string_lossy());

    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let why = Project::open_dir(&empty, Box::new(|_, _| Ok(())))
        .err()
        .unwrap();
    assert!(why.contains("has no .py files"), "{why}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_scale_tool_drags_the_half_extents_as_one_undo_step() {
    let mut s = session_at();
    s.scene_view.tool = Tool::Scale;
    // Grab the rock (center 90,40, half 8x6) at its right edge and pull out.
    s.tick(pointer([97.0, 40.0], true));
    s.tick(pointer([102.0, 43.0], true));
    s.tick(pointer([102.0, 43.0], false));
    let e = s.project.doc.inspect(2).unwrap();
    let size = e.components.iter().find(|c| c.name == "Size").unwrap();
    let f = |n: &str| {
        size.fields
            .iter()
            .find(|f| f.name == n)
            .unwrap()
            .text
            .clone()
    };
    assert_eq!((f("hx"), f("hy")), ("13.0".to_string(), "9.0".to_string()));
    assert_eq!(x_of(&s, 2), "90.0", "it did not move");
    s.project.undo();
    let e = s.project.doc.inspect(2).unwrap();
    assert!(
        e.components
            .iter()
            .any(|c| c.name == "Size" && c.fields[0].text == "8.0")
    );
}

#[test]
fn the_rotate_tool_turns_an_entity_with_an_angle_and_picking_follows_it() {
    let source = GAME.replace(
        "@component\nclass Velocity:",
        "@component\nclass Turn:\n    angle: sage.f32 = 0.0\n\n@component\nclass Velocity:",
    ) + "world.entity(\"bar\", 4).set(Position(60, 60)).set(Size(10, 1)).set(Turn(0))\n";
    let project = Project::open(
        "t",
        vec![("game".into(), source)],
        None,
        Box::new(|_, _| Ok(())),
    )
    .unwrap();
    let mut s = Session::new(project, None);
    s.scene_view.camera = camera();
    s.scene_view.framed = true;
    s.scene_view.tool = Tool::Rotate;
    // Grab the bar's right end and swing it a quarter turn round its center.
    s.tick(pointer([69.0, 60.0], true));
    s.tick(pointer([65.0, 65.0], true));
    s.tick(pointer([60.0, 69.0], true));
    s.tick(pointer([60.0, 69.0], false));
    let scene = s.project.doc.scene.write();
    assert!(scene.contains("angle=1.5708"), "{scene}");
    // Turned upright, it is picked above its center, not beside it.
    let cam = camera();
    let sc = s.project.doc.scene.clone();
    let above = cam.project(VIEW, [60.0, 68.0, 0.0]).unwrap().0;
    let beside = cam.project(VIEW, [68.0, 60.0, 0.0]).unwrap().0;
    assert_eq!(pick(&sc, &cam, VIEW, above).map(|b| b.sid), Some(4));
    assert_eq!(pick(&sc, &cam, VIEW, beside).map(|b| b.sid), None);
    s.project.undo();
    assert!(s.project.doc.scene.write().contains("angle=0.0"));
}
