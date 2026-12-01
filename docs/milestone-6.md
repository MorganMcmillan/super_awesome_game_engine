# Milestone 6: desktop export

Date: 2026-11-30. Scope: design doc 13.3 **M6**, two items: "desktop export" and "rigid-body module" (Morgan chose the second when asked what M6 should include). Mobile export, web export and VR (the rest of the M6 line) are **not started**, and 3D has only the first view described at the end; each is its own large piece, and mobile is the riskiest (10.5, S6).

Asked for by the `/goal` "implement milestone 6". The design doc gives M6 no acceptance list, so the checks are mine. Please confirm or replace them.

## What was built
- `sage_script::bundled_home()` and `init()`: when a `python/` folder (with `lib` or `Lib`) sits next to the executable, the interpreter uses it as its home. Otherwise nothing changes (development builds use the machine's Python). The hash seed and isolated config are untouched.
- `sage_app::export`: `export(&Export)` makes a folder holding the executable, the interpreter's shared library, the standard library (minus tests, tkinter, idlelib, `__pycache__`, ...) and the game's `assets/`; `asset_dir(dev)` finds the bundled assets at run time. On Linux a `NAME.sh` launcher puts `./lib` on the library path. No new dependency and no new file format: it is a plain folder copy.
- `platformer export --out DIR` (refuses an existing folder) and `platformer paths` (prints the embedded Python's `sys.path`).

## Checks
| | Claim | Status | Checked by |
|---|---|---|---|
| E1 | An exported folder starts with an empty environment (no PATH, no PYTHON variables), every `sys.path` entry is inside the folder, assets are bundled, an existing folder is refused, and the bot's run prints the same summary and state hash as the development build | **Pass on Linux** | `examples/platformer/tests/export.rs` |

## Gaps
- **Windows is written but not run.** The branch copies `python3XY.dll` and `DLLs/` and uses `python/Lib`, following CPython's documented layout. No Windows machine was available.
- **macOS** returns an error ("export supports Linux and Windows so far").
- **Only the platformer has an `export` command**; Pong and the editor do not. The editor would also need `libcst` copied (`python/vendor`).
- **Not minimal:** the standard library is copied as source (about 620 files). Zipping it, or dropping unused packages, is a later size job. A debug executable makes the folder about 160 MB; use a release build for a real export.
- No installer, icon, code signing or single-file packing. The cooked binary scene form (10.4) is not built, so scripts and levels ship as text.
- Linux needs the system's `libc` and SDL's runtime dependencies (X11 or Wayland, Vulkan); only libpython is bundled.

# Rigid-body module

Morgan's decisions (2026-11-30): the engine is primarily 3D with 2D built on top of it, parry is meant for both, and if parry has no solver we write our own over raw component arrays. Parry has shapes and queries but no dynamics, so the solver is ours and parry3d provides the contacts. This **resolves the [Leaning] item in design doc 8.1** ("wrap Rapier or Box2D") in favor of an own solver; the doc is updated. `parry3d =0.31.1` was added (record in `docs/dependencies.md`).

## What was built (`crates/sage_rigid`)
- `lib.rs`: a pure solver. `Body` rows (position, quaternion, linear and angular velocity, mass, sphere or box shape, restitution, friction, `planar`, `rest`, `asleep`), `Params`, and `step(&mut [Body], &Params) -> Vec<Touch>`. Sequential impulses with Coulomb friction, restitution, speculative contacts (a margin catches approach before touching), sleeping and waking, and manifolds from parry3d (a box on a floor has four contact points, not one). It keeps **nothing between steps**, so a copy of the rows is a full snapshot.
- `ecs.rs`: the `sage.rigid` vocabulary (`RigidBody`, the `Gravity` singleton, the `RigidHit` event) and the native `rigid` flecs module (`StepRigid`, StableId order, immediate). Scripts use it with `play.import_native("rigid", phase=...)`. 2D is `planar = 1` (z stays and spin is about z only); there is no separate 2D solver.

## Checks
| | Claim | Status | Checked by |
|---|---|---|---|
| R1 | A ball dropped on a floor rests on it and sleeps; the floor never moves; a bouncy ball bounces and a dead one does not; a fast ball does not pass a thick floor | **Pass** | `crates/sage_rigid/tests/solver.rs` |
| R2 | A box on a slope holds with friction and slides without it; a tower of six boxes stands and goes to sleep; a heavy box hitting a sleeper wakes it and pushes it | **Pass** | same |
| R3 | Planar bodies keep z and spin only about z | **Pass** | same |
| R4 | The same scene gives identical bit patterns every run, a 0.001 change differs, and copying the rows mid-run reproduces the rest of the run | **Pass** | same |
| R5 | In a world: a script's bodies fall and rest, hits are announced as `RigidHit` events seen by a Python observer, two worlds hash equal, a different start hashes differently, and a snapshot restore replays the same future | **Pass** | `crates/sage_rigid/tests/ecs.rs` |

## Gaps
- **Spheres and boxes only.** No capsules, convex hulls, meshes, joints, motors or compound bodies; hence no ragdolls yet (design doc 8.1 names ragdolls, debris and puzzles as the use). parry3d offers more shapes; the solver table has one `Shape` enum to extend.
- **No warm starting** (it would be hidden state). Stability costs iterations: 24 by default, tuned by tests (12 let a six-box tower wobble). A tall stack is not promised.
- **No continuous collision.** The speculative margin (0.02) and thick floors are what the fast-ball test shows; a thin wall at high speed can tunnel.
- **Sweep on x only**, not a grid or tree; fine for hundreds of bodies, untested at thousands.
- **Cross-platform bit equality is not verified** (plain `f32` and glam's `sin`/`cos`/`sqrt`; only this Linux machine ran).
- **Not wired into a game or the editor**, no Python stubs file (`rigid.pyi`), no renderer for 3D (the engine has only a 2D sprite renderer), no scene-format test with `RigidBody`. The tuning (`Params`) is not exposed to scripts; only gravity is.
- `Position`/`Collider` (2D collision module) and `RigidBody` do not interact; a game picks one.

# A first 3D view

`sage_rigid::view` and `examples/rigid_demo` (`cargo run -p rigid_demo -- render --out FILE`). The engine's only renderer is the 2D sprite batch, so the view projects sphere and box meshes on the CPU into flat-shaded `UiDraw::Triangle` commands: the GPU window path and the CPU reference both draw them with no new shader. Checked (`tests/solver.rs`, `view`): the looked-at point is the frame's middle and world +x and +y go right and up; points behind the camera project to nothing; a box shows at most three faces and a sphere is a mesh; nearer bodies draw last; triangles crossing the near plane are cut, not dropped. The demo's PNG was looked at (a pyramid of boxes and balls on a floor).

**Not a 3D renderer yet.** Painter's algorithm (sorted by each triangle's farthest vertex: wrong for intersecting or concave bodies), one directional light, no depth buffer, textures, materials, shadows or meshes from files, and no interactive window for the demo (it renders and prints stats only). Design doc 13.3's "3D" item (a real renderer, 3D assets, a camera component) is still open.
