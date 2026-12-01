# The editor's screen, part 3: the frame and the dialogs and menus that are
# made once. Parts share one namespace; see base.py.
#
# Laid out like Unity and Godot, and it fills the window at any size:
#
#   menu bar     Scene  Edit  View  Game  Agent  Help                project
#   toolbar      undo redo save          play pause step          mode reload
#   left dock    Hierarchy (the scene's entities) over FileSystem (the files)
#   center       document tabs: Scene (palette, view toolbar, viewport),
#                Code, Blocks, Timing, Prefabs; the Output dock under them
#   right dock   Inspector | Agent
#   status bar   what just happened, the tick, saved or not, agents

from sage.ui import Svg

fill_both = (fill(), fill())


def stretch(e):
    """Makes `e` take all the room its parent gives it, both ways."""
    e.set(Box(2, 1.0, 2, 1.0))
    return e


def icon_markup(paths, color="#dcdde0"):
    """A 16x16 SVG icon from path data."""
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">%s</svg>' % "".join(
        '<path d="%s" fill="%s"/>' % (d, color) for d in paths
    )


ICONS = {
    "play": ["M4 2 L14 8 L4 14 Z"],
    "stop": ["M3 3 H13 V13 H3 Z"],
    "pause": ["M3 2 H7 V14 H3 Z", "M9 2 H13 V14 H9 Z"],
    "step": ["M2 2 L10 8 L2 14 Z", "M11 2 H14 V14 H11 Z"],
    "add": ["M7 2 H9 V7 H14 V9 H9 V14 H7 V9 H2 V7 H7 Z"],
    "copy": ["M2 2 H10 V4 H4 V10 H2 Z", "M6 6 H14 V14 H6 Z"],
    "delete": ["M3 3 H13 V5 H3 Z", "M6 1 H10 V3 H6 Z", "M4 6 H12 L11 15 H5 Z"],
}


def icon(parent, name, color="#dcdde0", size=8):
    return ui.svg(parent, icon_markup(ICONS[name], color), alt="", width=size, height=size)


def set_icon(e, name, color="#dcdde0"):
    e.set(Svg(world.intern(icon_markup(ICONS[name], color))))


def dock(parent, title, **style):
    """A dock: a title strip over a body. Returns `(dock, head, body)`."""
    d = ui.add(T.Dock, parent, **style)
    head = ui.add(T.DockHead, d)
    if title:
        ui.add(T.Body, head, text=title)
    body = ui.add(T.DockBody, d)
    return d, head, body


def dock_tabs(parent, titles, **style):
    """A dock whose title strip is a row of tabs, like Godot's docks."""
    d = ui.add(T.Dock, parent, **style)
    root, buttons, panels = ui.tabs(d, titles, width=fill(), height=fill())
    _set_gap(root, 0)
    bar_ = root.children[0]
    bar_.set(Paint(0x232528FF, 0, 0.0, 0))
    stretch(root.children[1])
    for p in panels:
        stretch(p)
        _update_pad(p, 4)
    return d, root, buttons, panels


def _set_gap(e, gap):
    f = e.get(Flow).copy()
    f.gap = float(gap)
    e.set(f)


def _update_pad(e, pad):
    f = e.get(Flow).copy()
    f.pad_left = f.pad_top = f.pad_right = f.pad_bottom = float(pad)
    e.set(f)


# ---- the frame of the screen ----------------------------------------------------------------
app = ui.add(T.Surface, gap=2, padding=0)

# The menu bar: every item runs a command (commands.py), so a menu, a key and
# a button are three doors to one thing.
menubar = ui.menu_bar(app, width=fill())
menu_ids = {}  # menu item id -> command id


def menu_items(ids):
    items = []
    for id in ids:
        if id == "-":
            items.append("-")
            continue
        c = cmds.get(id)
        n = 100 + len(menu_ids)
        menu_ids[n] = id
        items.append((c.title, {"id": n, "shortcut": c.shortcut} if c.shortcut else {"id": n}))
    return items


MENUS = [
    ("Scene", ["add_entity", "copy_entity", "delete_entity", "-", "save"]),
    ("Edit", ["undo", "redo", "-", "find_command", "training"]),
    ("View", ["tool_move", "tool_rotate", "tool_scale", "-", "view_2d", "view_3d", "frame_all", "snap", "-", "tab_0", "tab_1", "tab_2", "tab_3", "tab_4", "tab_5", "-", "reset_layout"]),
    ("Game", ["play", "pause", "step", "-", "reload"]),
    ("Agent", ["agent_panel", "agent_clear"]),
    ("Help", ["help_keys", "help_commands"]),
]
menus = {title: ui.menu(menubar, title, menu_items(ids)) for title, ids in MENUS}
ui.add(T.Spacer, menubar)
project_label = ui.add(T.Muted, menubar, text="Project: " + editor.project_name())


@world.observer(MenuChosen)
def _menu_bar_chosen(m: MenuChosen):
    id = menu_ids.get(m.id)
    if id is not None:
        run_command(id, "menu")

# The toolbar: edit actions on the left, the game's controls in the middle
# (where Unity puts them), the mode on the right.
toolbar = ui.add(T.Toolbar, app)
bar = toolbar
bar_left = ui.add(T.Row, toolbar, width=None, gap=1)
b_undo = command_button(bar_left, "undo", "Undo", T.Tool, width=30)
b_redo = command_button(bar_left, "redo", "Redo", T.Tool, width=30)
b_save = command_button(bar_left, "save", "Save", T.Tool, width=30)
ui.add(T.Spacer, toolbar)
play_group = ui.add(T.Row, toolbar, width=None, gap=1)
b_play = command_button(play_group, "play", "", T.Primary, width=24, height=13, direction=ROW, align=CENTER, justify=CENTER)
play_icon = icon(b_play, "play", "#1a1109")
b_pause = command_button(play_group, "pause", "", T.Secondary, width=24, height=13, direction=ROW, align=CENTER, justify=CENTER)
pause_icon = icon(b_pause, "pause")
b_step = command_button(play_group, "step", "", T.Secondary, width=24, height=13, direction=ROW, align=CENTER, justify=CENTER)
icon(b_step, "step")
ui.add(T.Spacer, toolbar)
# Editing or playing is the boundary that loses work in other editors: it is
# said in words, in a badge whose outline changes too, never by color alone.
mode_badge = ui.add(T.Badge, toolbar, text="Editing", height=13, padding=(5, 2, 5, 0))
b_reload = command_button(toolbar, "reload", "Reload", T.Tool, width=40)

body = ui.add(T.Cols, app, gap=0)

# ---- left: the hierarchy over the files ------------------------------------------------------
# Docks are resized by dragging the dividers between them, like every
# engine editor; their sizes are project settings, so they come back.
dividers = {}  # divider sid -> (dock, axis, sign, setting, low, high, start)


def divider(parent, target, axis, sign, setting, low, high):
    """A draggable bar that resizes `target` along `axis` ("width" or
    "height"); `sign` is +1 when dragging right or down makes it bigger."""
    h = ui.add(ui.SplitHandle, parent)
    h.set(Box(1, 3.0, 2, 1.0) if axis == "width" else Box(2, 1.0, 1, 3.0))
    dividers[h.sid] = [target, axis, sign, setting, low, high, 0.0]
    handles[("divider", setting)] = h
    ui.tooltip(h, "Drag to resize", delay=40)
    return h


def dock_size(setting, default):
    try:
        return float(editor.setting(setting, str(default)))
    except ValueError:
        return float(default)


@world.observer(Dragged)
def _divider_dragged(d: Dragged):
    info = dividers.get(d.target)
    if info is None:
        return
    target, axis, sign, setting, low, high, start = info
    box = target.get(Box).copy()
    if d.phase == 0:
        info[6] = getattr(box, axis)
        return
    size = max(low, min(high, start + sign * (d.dx if axis == "width" else d.dy)))
    setattr(box, axis, size)
    target.set(box)
    editor.set_setting(setting, "%d" % size)


left = ui.add(T.Column, body, width=dock_size("dock_left", 134), gap=2)
_, hier_head, hier_body = dock(left, "Hierarchy", width=fill(), height=fill(2))
ui.add(T.Spacer, hier_head)
tools = ui.add(T.Row, hier_head, width=None, gap=1)
for _id, _icon in (("add_entity", "add"), ("copy_entity", "copy"), ("delete_entity", "delete")):
    icon(command_button(tools, _id, "", T.Tool, width=13, direction=ROW, align=CENTER, justify=CENTER), _icon, size=7)
outliner = ui.scroll(hier_body, direction=COLUMN, gap=0, width=fill(), height=fill())
_, _, files_body = dock(left, "FileSystem", width=fill(), height=fill(1))
files = ui.scroll(files_body, direction=COLUMN, gap=0, width=fill(), height=fill())

# ---- center: the document tabs over the output ----------------------------------------------
divider(body, left, "width", 1, "dock_left", 90, 260)
center = ui.add(T.Column, body, width=fill(), height=fill(), gap=2)
center_dock = ui.add(T.Dock, center, width=fill(), height=fill())
tabs_root, tab_buttons, tab_panels = ui.tabs(center_dock, ["Scene", "Code", "Blocks", "Timing", "Prefabs", "Game"], width=fill(), height=fill())
_set_gap(tabs_root, 0)
tabs_root.children[0].set(Paint(0x232528FF, 0, 0.0, 0))
stretch(tabs_root.children[1])
for _p in tab_panels:
    stretch(_p)
    _update_pad(_p, 4)
scene_panel, code_panel, blocks_panel, timing_panel, prefab_panel, game_panel = tab_panels
# The Game tab: what the game's own camera shows (Unity's Game view), no
# editing aids. Press Play to watch it run.
game_head = ui.add(T.Row, game_panel, gap=3, height=13)
command_button(game_head, "play", "Play or Stop", T.Tool, width=58)
ui.add(T.Muted, game_head, text="What the game's camera shows. The Scene tab edits.")
game_view = ui.viewport(game_panel, 2, width=fill(), height=fill())

# The scene tab: the palette (palette.py fills it), the view's own toolbar,
# then the view.
palette_bar = ui.add(T.Palette, scene_panel)
scene_head = ui.add(T.Row, scene_panel, gap=2, height=13)
seg_move = ui.add(T.Seg, scene_head, text="Move", width=28)
seg_rotate = ui.add(T.Seg, scene_head, text="Rotate", width=32)
seg_scale = ui.add(T.Seg, scene_head, text="Scale", width=28)
ui.tooltip(seg_rotate, "Rotate tool: drag around an entity with an angle to turn it (Alt+E)")
ui.tooltip(seg_move, "Move tool: drag an entity to move it (Alt+W)")
ui.tooltip(seg_scale, "Scale tool: drag an entity to resize it (Alt+R)")
ui.add(ui.Panel, scene_head, width=1, height=10, fill=0x45484EFF)
seg_2d = ui.add(T.Seg, scene_head, text="2D", width=20)
seg_3d = ui.add(T.Seg, scene_head, text="3D", width=20)
ui.tooltip(seg_2d, "2D view: the world face on, orthographic (Alt+2)")
ui.tooltip(seg_3d, "3D view: perspective; right-drag orbits, middle-drag pans, the wheel zooms (Alt+3)")
snap_toggle = ui.toggle(scene_head, text="Snap", on=editor.snap() > 0)
fixed_toggle[snap_toggle.sid] = lambda on: editor.set_snap(1.0 if on else 0.0)
command_button(scene_head, "frame_all", "Frame All", T.Tool, width=44)
ui.add(T.Spacer, scene_head)
scene_hint = ui.add(T.Muted, scene_head, text="Click to select. Drag to move.")
scene_view = ui.viewport(scene_panel, 1, width=fill(), height=fill())
ui.tooltip(scene_view, "Click to select, drag to move. Wheel zooms; middle-drag pans; right-drag orbits in 3D.", delay=60)


def show_dimension():
    """Lights the 2D or the 3D button to match the view."""
    three = editor.three_d()
    seg_2d.set(Toggle(0 if three else 1))
    seg_3d.set(Toggle(1 if three else 0))


def set_dimension(three):
    editor.set_three_d(three)
    show_dimension()
    say("3D view: right-drag orbits, middle-drag pans" if three else "2D view: the world face on")


def show_tool():
    tool = editor.tool()
    for name, seg in (("move", seg_move), ("rotate", seg_rotate), ("scale", seg_scale)):
        seg.set(Toggle(1 if tool == name else 0))


def set_tool(tool):
    editor.set_tool(tool)
    show_tool()


fixed_toggle[seg_move.sid] = lambda on: set_tool("move")
fixed_toggle[seg_scale.sid] = lambda on: set_tool("scale")
fixed_toggle[seg_rotate.sid] = lambda on: set_tool("rotate")
show_tool()
fixed_toggle[seg_2d.sid] = lambda on: set_dimension(False)
fixed_toggle[seg_3d.sid] = lambda on: set_dimension(True)
show_dimension()

# code tab
code_state = {"name": None, "synced": None}
code_head = ui.add(T.Row, code_panel, gap=3)
code_names = ui.add(T.Row, code_head, gap=2, width=None)
code_area = ui.text_area(code_panel, "", rows=22, width=fill(), prefab=T.Field)
code_error = ui.add(T.Para, code_panel, text="")


def apply_code():
    name = code_state["name"]
    if name is None:
        return
    text = text_of(code_area)
    err = editor.set_source(name, text, "Edit %s.py in Code" % name)
    code_state["synced"] = text
    if err:
        say(err)
    editor.request("reload")


apply_button = button(code_head, "Apply", apply_code, T.Primary, fixed=True, width=44)


def fixed_click_button(label):
    """A permanent button by its label (for tests)."""
    return {"Apply": apply_button}[label]


# The output dock: what the editor said, newest last. Like Godot's bottom
# panel it stays folded to its title strip (which shows the newest line)
# until it is opened, so the tabs above keep the room.
out_dock, out_head, out_body = dock(center, "", width=fill(), height=None)
out_toggle = ui.add(T.Tool, out_head, text="Output", width=36)
out_last = ui.add(T.Muted, out_head, text="", width=fill())
output = ui.scroll(out_body, direction=COLUMN, gap=0, width=fill(), height=fill())
output_lines = []
out_state = {"open": editor.setting("output_open", "off") == "on"}


def show_output(open_):
    out_state["open"] = open_
    editor.set_setting("output_open", "on" if open_ else "off")
    out_body.set(Display(0 if open_ else 1))
    out_dock.set(Box(2, 1.0, 1, 70.0) if open_ else Box(2, 1.0, 0, 0.0))
    set_text(out_toggle, "Output -" if open_ else "Output +")


fixed_click[out_toggle.sid] = lambda: show_output(not out_state["open"])
ui.tooltip(out_toggle, "Show or hide the output")


def output_line(text):
    """Adds a line to the output dock (the last 200 are kept)."""
    if not text or (output_lines and output_lines[-1] == text):
        return
    output_lines.append(text)
    fitted(out_last, text, 90)
    ui.add(T.Muted, output, text=short(text, 160))
    if len(output_lines) > 200:
        del output_lines[0]
        output.children[0].destruct()
    s = output.get(Scroll)
    if s is not None:
        s = s.copy()
        s.offset = 1e9  # follow the newest line
        output.set(s)


def clear_output():
    output_lines.clear()
    clear(output)
    set_text(out_last, "")


button(out_head, "Clear", clear_output, T.Tool, fixed=True, width=28)
show_output(out_state["open"])

# ---- right: the inspector and the agent ------------------------------------------------------
_right_divider = divider(body, None, "width", -1, "dock_right", 120, 320)
right, right_tabs, right_buttons, right_panels = dock_tabs(body, ["Inspector", "Agent"], width=dock_size("dock_right", 162), height=fill())
dividers[_right_divider.sid][0] = right
inspector = ui.scroll(right_panels[0], direction=COLUMN, gap=3, width=fill(), height=fill())
agent_panel = right_panels[1]

def reset_layout():
    """Puts the docks back where they started: the vendors' remedy for a
    layout that got out of hand."""
    for setting, dock, width in (("dock_left", left, 134), ("dock_right", right, 162)):
        box = dock.get(Box).copy()
        box.width = float(width)
        dock.set(box)
        editor.set_setting(setting, str(width))
    show_output(False)
    ui.select_tab(tabs_root, 0)
    ui.select_tab(right_tabs, 0)
    say("The layout is back to the default")


# ---- the status bar ---------------------------------------------------------------------------
status_bar = ui.add(T.Status, app)
status = ui.add(T.Muted, status_bar, text="")
ui.add(T.Spacer, status_bar)
status_tick = ui.add(T.Muted, status_bar, text="")
status_saved = ui.add(T.Muted, status_bar, text="")
status_agent = ui.add(T.Muted, status_bar, text="")

# block editor panes
blk_head = ui.add(T.Row, blocks_panel, gap=3)
suggest_toggle = ui.toggle(blocks_panel, text="Suggest by Type", on=(editor.setting("suggest_by_type", "on") == "on"))
fixed_toggle[suggest_toggle.sid] = lambda on: (editor.set_setting("suggest_by_type", "on" if on else "off"), view_dirty.__setitem__(0, True))
pal_filter = ui.text_input(blocks_panel, "", placeholder="Filter blocks: Ctrl+B for blocks, Ctrl+E for values", prefab=T.Field, width=fill())
fixed_text[pal_filter.sid] = lambda: view_dirty.__setitem__(0, True)
blk_palette = ui.add(ui.Panel, blocks_panel, direction=COLUMN, gap=2, width=fill())
blk_canvas = ui.add(ui.Panel, blocks_panel, direction=COLUMN, gap=2, width=fill())
blk = {"cat": "Control", "fn": None, "sel": None, "src": None, "why": False, "mode": None, "focus": None, "entries": []}
cur = {"view": None}
glow = {"heads": {}, "ttl": {}, "lit": set()}  # statement heads by source line, and how long each has glowed
drag_now = {"entry": None}
notes_ui = {"items": [], "lines": None, "canvas": None, "field": None, "off": {}, "shown": None}
ctx = {"target": 0}
tower = {"kind": None}  # what is being carried: a chain of blocks, or a whole stack

# One shared right-click menu for blocks and stacks (the actions that used to
# be a row of tiny buttons on every block).
M_NOTE, M_DELETE, M_UP, M_DOWN, M_ELSE, M_RUN = 1, 2, 3, 4, 5, 6
block_menu = ui.context_menu(
    blk_canvas,
    [
        ("Add Note", {"id": M_NOTE, "shortcut": "Alt+N"}),
        ("Remove Note", {"id": 7}),
        "-",
        ("Move Up", {"id": M_UP, "shortcut": "Alt+Up"}),
        ("Move Down", {"id": M_DOWN, "shortcut": "Alt+Down"}),
        ("Add Else Branch", {"id": M_ELSE, "shortcut": "Alt+L"}),
        ("Run to Here", {"id": M_RUN}),
        "-",
        ("Delete Block", {"id": M_DELETE, "shortcut": "Del"}),
    ],
)

# The menu of a stack's hat. Deleting a stack does not ask: it is one step
# on the undo stack like any other edit, and the status line says so.
M_DELETE_STACK = 8
_stack_anchor = world.entity()
_stack_anchor.set(Rect())
stack_menu = ui.context_menu(
    _stack_anchor,
    [
        ("Add Note", {"id": M_NOTE}),
        ("Remove Note", {"id": 7}),
        "-",
        ("Delete Stack", {"id": M_DELETE_STACK}),
    ],
)


def delete_stack(f):
    name = f["name"]
    cur["view"].edit(lambda bb: bb.delete_function(name), "Delete stack " + name)()
    say("Deleted the stack %s. Undo (Ctrl+Z) brings it back." % name)
