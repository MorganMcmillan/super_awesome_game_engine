# The editor's screen, part 5: the palette over the scene, in the look of
# Super Mario Maker's parts bar (design doc 5.2 [Decided]): a sunny rounded
# bar of chunky white tiles, with shelves to switch between.
#
#   Prefabs      things to put in the scene: click one to place it in the
#                middle of the view, or drag it to where it goes
#   Components   things to give an entity: click one to give it to the
#                selected entity, or drag it onto any entity in the view
#
# Game words come first ("Player", "Block"); a tile's tooltip says what it
# is made of. Parts share one namespace.

PALETTE_KIND = 3  # the drag kind of palette tiles
shelf = {"on": editor.setting("palette_shelf", "prefabs"), "key": None}
pal_tiles = {}  # tile sid -> ("starter", (name, parts)) / ("prefab", name) / ("component", path)

INK_HEX = "#4a2f08"


def svg_icon(body):
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">%s</svg>' % body


# Chunky two-tone glyphs, drawn for the palette (original art).
GLYPHS = {
    "empty": '<rect x="2.5" y="2.5" width="11" height="11" rx="2" fill="none" stroke="#9a8a70" stroke-width="1.6"/>'
    '<path d="M8 5 V11 M5 8 H11" stroke="#9a8a70" stroke-width="1.6"/>',
    "block": '<rect x="1.5" y="3" width="13" height="10" rx="1.5" fill="#d9772b" stroke="%s" stroke-width="1.2"/>'
    '<path d="M1.5 8 H14.5 M6 3 V8 M10 8 V13" stroke="%s" stroke-width="1.1"/>' % (INK_HEX, INK_HEX),
    "mover": '<rect x="1.5" y="4" width="8" height="8" rx="1.5" fill="#3fa7d6" stroke="%s" stroke-width="1.2"/>'
    '<path d="M10 8 H15 M12.5 5.5 L15 8 L12.5 10.5" fill="none" stroke="%s" stroke-width="1.5"/>' % (INK_HEX, INK_HEX),
    "player": '<circle cx="8" cy="4.5" r="3" fill="#f2c14e" stroke="%s" stroke-width="1.2"/>'
    '<path d="M3.5 15 C3.5 9 12.5 9 12.5 15 Z" fill="#e5484d" stroke="%s" stroke-width="1.2"/>' % (INK_HEX, INK_HEX),
    "prefab": '<path d="M8 1.5 L14 4.5 V11.5 L8 14.5 L2 11.5 V4.5 Z" fill="#8e6ad8" stroke="%s" stroke-width="1.2"/>'
    '<path d="M2 4.5 L8 7.5 L14 4.5 M8 7.5 V14.5" fill="none" stroke="%s" stroke-width="1.1"/>' % (INK_HEX, INK_HEX),
    "position": '<circle cx="8" cy="8" r="5" fill="#ffffff" stroke="%s" stroke-width="1.4"/>'
    '<path d="M8 1 V15 M1 8 H15" stroke="#e5484d" stroke-width="1.4"/><circle cx="8" cy="8" r="1.6" fill="%s"/>' % (INK_HEX, INK_HEX),
    "velocity": '<path d="M1.5 5 H8 M1.5 8 H11 M1.5 11 H8" stroke="#3fa7d6" stroke-width="1.6"/>'
    '<path d="M10 4 L15 8 L10 12 Z" fill="#3fa7d6" stroke="%s" stroke-width="1"/>' % INK_HEX,
    "size": '<rect x="4" y="4" width="8" height="8" fill="#7fc97f" stroke="%s" stroke-width="1.2"/>'
    '<path d="M1.5 5 V1.5 H5 M11 1.5 H14.5 V5 M14.5 11 V14.5 H11 M5 14.5 H1.5 V11" fill="none" stroke="%s" stroke-width="1.4"/>' % (INK_HEX, INK_HEX),
    "tag": '<path d="M1.5 2.5 H8.5 L14.5 8.5 L8.5 14.5 L1.5 7.5 Z" fill="#f2c14e" stroke="%s" stroke-width="1.2"/>'
    '<circle cx="5" cy="6" r="1.4" fill="%s"/>' % (INK_HEX, INK_HEX),
    "data": '<rect x="2" y="2" width="12" height="12" rx="3" fill="#5bc0be" stroke="%s" stroke-width="1.2"/>'
    '<path d="M5 6 H11 M5 8.5 H11 M5 11 H9" stroke="%s" stroke-width="1.2"/>' % (INK_HEX, INK_HEX),
}


def component_glyph(name, fields):
    low = name.lower()
    if not fields:
        return "tag"
    for key, glyph in (("pos", "position"), ("vel", "velocity"), ("speed", "velocity"), ("size", "size"), ("scale", "size")):
        if key in low:
            return glyph
    return "data"


# Starters: ready-made things in game words, built from the project's own
# components (a starter whose components the project lacks is left out).
STARTERS = [
    ("Empty", "empty", [("Position", {})], "An entity with only a position"),
    ("Block", "block", [("Position", {}), ("Size", {"hx": "8", "hy": "4"})], "Something that sits in the level"),
    ("Mover", "mover", [("Position", {}), ("Size", {}), ("Velocity", {"x": "4"})], "Something that moves on its own"),
    ("Player", "player", [("Position", {}), ("Size", {"hx": "4", "hy": "6"}), ("Velocity", {}), ("Player", {})], "The one the player controls"),
]


def components_by_short():
    """The project's components by short name (not the engine's StableId,
    which every entity has)."""
    out = {path.split(".")[-1].split("::")[-1]: (path, fields) for path, fields in editor.schemas().items()}
    out.pop("StableId", None)
    return out


def starters():
    """The starters this project can make: `(label, glyph, parts, tip)` with
    parts as `[(path, [(field, text)])]`."""
    known = components_by_short()
    out = []
    for label, glyph, parts, tip in STARTERS:
        if label != "Empty" and not all(p in known for p, _ in parts):
            continue
        resolved = [(known[p][0], sorted(v.items())) for p, v in parts if p in known]
        out.append((label, glyph, resolved, tip))
    return out


def script_prefabs():
    """Prefabs the scripts declare (`X = world.prefab("X")`)."""
    names = []
    for n in editor.sources():
        try:
            names += [d["var"] for d in B.declarations(editor.source(n)) if d.get("kind") == "prefab"]
        except ValueError:
            pass
    return names


# ---- the bar ------------------------------------------------------------------------------------
shelves = ui.add(ui.Panel, palette_bar, direction=COLUMN, gap=2, width=58, justify=CENTER)
shelf_prefabs = ui.add(T.Shelf, shelves, text="Prefabs", width=58)
shelf_parts = ui.add(T.Shelf, shelves, text="Components", width=58)
ui.add(ui.Panel, palette_bar, width=2, height=30, fill=0x4A2F0850, radius=1.0)
# Scrolls sideways (the wheel) when a project has more parts than fit.
tiles_row = ui.scroll(palette_bar, direction=ROW, gap=4, width=fill(), height=36, align=CENTER, padding=(1, 1, 1, 2))
handles[("shelf", "prefabs")] = shelf_prefabs
handles[("shelf", "components")] = shelf_parts


def show_shelf(name):
    shelf["on"] = name
    editor.set_setting("palette_shelf", name)
    shelf["key"] = None
    view_dirty[0] = True


fixed_toggle[shelf_prefabs.sid] = lambda on: show_shelf("prefabs")
fixed_toggle[shelf_parts.sid] = lambda on: show_shelf("components")


def tile(label, glyph, tip, what):
    t = ui.add(T.Tile, tiles_row, text="")
    ui.svg(t, svg_icon(GLYPHS[glyph]), alt="", width=14, height=14)
    name = ui.add(T.TileText, t, text="")
    fitted(name, label, 8)
    ui.tooltip(t, tip)
    ui.draggable(t, payload=len(pal_tiles), kind=PALETTE_KIND)
    ui.role(t, "button", name=label)
    pal_tiles[t.sid] = what
    on_click[t.sid] = lambda: use_tile(what, None)
    handles[("tile", label)] = t
    return t


def build_palette():
    """Fills the bar with the shelf that is open. Rebuilt only when what it
    shows changed, so a tile is never destroyed under the pointer."""
    prefabs = shelf["on"] == "prefabs"
    key = (shelf["on"], tuple(sorted(editor.schemas())), tuple(script_prefabs()) if prefabs else ())
    shelf_prefabs.set(Toggle(1 if prefabs else 0))
    shelf_parts.set(Toggle(0 if prefabs else 1))
    if key == shelf["key"]:
        return
    shelf["key"] = key
    clear(tiles_row)
    for k in [k for k in handles if k[0] == "tile"]:
        del handles[k]
    pal_tiles.clear()
    if prefabs:
        for label, glyph, parts, tip in starters():
            made_of = ", ".join(p.split(".")[-1] for p, _ in parts) or "nothing yet"
            tile(label, glyph, "%s. Made of %s. Click to place it in the middle of the view, or drag it into the scene." % (tip, made_of), ("starter", (label, parts)))
        for name in script_prefabs():
            tile(name, "prefab", "%s is a prefab from the scripts. Its instances are made in code for now (%s.instantiate())." % (name, name), ("prefab", name))
    else:
        for short_name, (path, fields) in sorted(components_by_short().items()):
            what = "a tag" if not fields else ", ".join(f for f, _ in fields)
            tile(short_name, component_glyph(short_name, fields), "%s (%s). Click to give it to the selected entity, or drag it onto one." % (short_name, what), ("component", path))


def snapped_at(at):
    step = editor.snap() or 0.1
    return [str(round(round(v / step) * step, 1)) for v in at]


def use_tile(what, at, onto=None):
    """What a tile does: clicked (`at` None) or dropped at `at` (a point on
    the xy plane) over the entity `onto`."""
    kind, value = what
    if kind == "starter":
        label, parts = value
        x, y = snapped_at(at if at is not None else editor.view_target())
        parts = [(p, [(f, x if f == "x" else y if f == "y" else t) for f, t in vals] + ([("x", x), ("y", y)] if p.endswith("Position") else [])) for p, vals in parts]
        def place():
            editor.place(label, parts)
            say("Placed a %s. Undo (Ctrl+Z) takes it back." % label)

        guarded(place)()
    elif kind == "prefab":
        show_tab(4)
        say("%s is made in code: %s.instantiate() in a script (placing prefabs from here is not built yet)." % (value, value))
    else:
        target = onto if at is not None else editor.selection()
        if target is None:
            say("Drop a component on an entity, or select one first")
            return
        guarded(lambda: editor.add_component(target, value))()
        editor.select(target)


@world.observer(Dropped)
def _palette_dropped(d: Dropped):
    what = pal_tiles.get(d.source)
    if what is None:
        return
    if d.target == scene_view.sid:
        onto, at = editor.under_pointer()
        if at is None:
            say("Drop it over the scene view")
            return
        use_tile(what, at, onto)
    elif d.target == inspector.sid and what[0] == "component":
        use_tile(what, None)


ui.drop_zone(scene_view, PALETTE_KIND)
ui.drop_zone(inspector, PALETTE_KIND)
