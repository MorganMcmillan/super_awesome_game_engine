# The platformer kit

The kit is `crates/sage_platformer` (native pieces) plus its Python scripts in `crates/sage_platformer/scripts/`. The example game is `examples/platformer`. Status and checks: `docs/milestone-5.md`.

## Using the kit

A game is a script that says what is different about it:

```python
from sage import world
kit = world.platformer
kit.tune(run_speed=170, gravity_down=900)   # Tuning and Rules numbers by name
world.set(Backdrop(...))                    # the sky and hills
kit.load_level(PICTURE)                     # the level, as text
```

A bad tuning name is an error. Everything the player does, the enemies, coins, camera, pause and death is already in the kit; read the scripts in this order: `vocabulary.py`, `player.py`, `actors.py`, `level.py`, `rules.py`.

Run the example: `cargo run -p platformer -- play`. Arrows or WASD move, Space or Z jumps, Shift or X runs, C or V spins, P or Enter pauses, Esc quits. Also `headless`, `replay FILE`, `smoke`, `render --out FILE`, `gen-assets`.

## Level pictures

A character is one 16 by 16 tile. The bottom-left corner is the origin. Lines starting with `;` are comments.

| char | meaning |
|---|---|
| `#` | solid block (grass on top where nothing is above) |
| `=` | one-way platform (down plus jump drops through) |
| `^` | spikes |
| `o` | coin |
| `@` | player start (exactly one) |
| `c` | checkpoint |
| `e` | walker enemy |
| `h` | platform sliding sideways (a run of `h` is one wide platform) |
| `v` | platform sliding up and down |
| `.` or space | nothing |

An empty picture, no start, two starts or an unknown character is an error naming the row and column.

## What an artist needs to draw

The kit draws plain colored boxes (`kit.art`, one color per role). To replace one, give the entity `Look(image=kit.asset("art/hero.png"))`. The image is stretched over the entity's box, so draw to the box size, not larger. `kit.asset(path)` returns the same id the asset store gives that path.

A sheet is cut with `Look.cols` and `Look.rows`. The player's cell is its mode number, so a player sheet has eight cells in this order:

| cell | mode |
|---|---|
| 0 | ground |
| 1 | air |
| 2 | wall |
| 3 | duck |
| 4 | roll |
| 5 | dive |
| 6 | spin |
| 7 | hurt |

The sprite is mirrored when the player turns, and the kit does not tint a sprite. Box sizes (half extents in world units): player 5 by 7 (10 by 14 drawn), tiles 16 by 16, walkers and coins are one image each. There is no animation yet: one cell per mode, and enemies, coins and tiles have a single image.

Sounds are the committed WAVs in `examples/platformer/assets/` (placeholders from `gen-assets`); every sound cue has a file of the same name.

## Tuning

`Tuning` holds the player's movement (speeds, gravity, jump, coyote and buffer ticks, wall jump, roll, dive, spin). `Rules` holds bounces, damage, respawn, walker speed and the camera. Defaults are classic Mario-like. See the field comments in `vocabulary.py`.
