# The editor's theme: neutral dark grays like the big engine editors (Unity,
# Godot, Blender), with the engine's orange as the accent. Every widget is an
# instance of one of these prefabs, so editing a prefab restyles the editor.
# playground is an instance of one of these prefabs, and none of them
# overrides a style, so `theme.apply(color)` restyles the whole UI by editing
# the prefabs: style groups (Box, Flow, Paint, TextStyle) are inherited from
# the prefab until an instance sets its own copy.
#
#   kit prefab (sage_ui widgets.py)      theme prefab
#   Panel   ->  Surface, Bar, Cols, Column, Card, Row, Backdrop, Dialog
#   Text    ->  Title, Heading, Body, Muted, Para, Chip, Badge
#   Button  ->  Primary, Secondary, Ghost, Danger, Item, Swatch
#   Choice  ->  Tab (selected = the accent color, through a `checked` style variant)
#   Toggle  ->  Switch        Slider -> Track        Meter -> Gauge
#   TextInput -> Field

from sage.ui import Box, Decor, Flow, Paint, Screen, States, TextStyle, Widget
from sage import world

ui = world.ui
COLUMN, ROW = ui.COLUMN, ui.ROW
START, CENTER, END, STRETCH, BETWEEN = ui.START, ui.CENTER, ui.END, ui.STRETCH, ui.SPACE_BETWEEN
BLOCK = 5

# ---- palette (0xRRGGBBAA) ---------------------------------------------------
BG0 = 0x1B1C1FFF  # the app behind the docks: the darkest
BG1 = 0x2A2C30FF  # docks and bars
BG2 = 0x3A3D42FF  # controls
HEAD = 0x232528FF  # dock title strips and tab bars
EDGE = 0x141518FF  # borders: darker than what they surround
LINE = 0x45484EFF  # the outline of a control
TEXT = 0xDDDEE0FF
MUTED = 0x8C9097FF
INK = 0x1A1109FF  # text on a bright fill
# The palette over the scene (Super Mario Maker's look: a sunny bar of
# chunky white tiles with dark outlines).
SUN, SUN_LOW, SUN_DEEP = 0xFFD54AFF, 0xF5A81CFF, 0xD98A0CFF
BROWN, TILE = 0x4A2F08FF, 0xFFFBF0FF
DANGER = 0xD8453CFF
SHADE = 0x000000B8  # behind a dialog
ORANGE, TEAL, VIOLET = 0xF28C28FF, 0x2EC4B6FF, 0xA574FFFF
ACCENTS = {"ORANGE": ORANGE, "TEAL": TEAL, "VIOLET": VIOLET}


def _axis(size):
    if size is None:
        return 0, 0.0
    if isinstance(size, ui.fill):
        return 2, size.weight
    return 1, float(size)


def size(width=None, height=None):
    (wk, w), (hk, h) = _axis(width), _axis(height)
    return Box(wk, w, hk, h)


def make(name, base, *values):
    prefab = world.prefab(name, base=base)
    for value in values:
        prefab.set(value)
    return prefab


def flow(direction=COLUMN, align=START, justify=START, gap=0.0, pad=(0.0, 0.0, 0.0, 0.0)):
    return Flow(direction, align, justify, float(gap), *map(float, pad))


class Theme:
    def __init__(self):
        fill = ui.fill()
        # Layout.
        self.Surface = make("Surface", ui.Panel, size(fill, fill), flow(gap=6, pad=(6, 6, 6, 6)))
        self.Bar = make("Bar", ui.Panel, size(fill, None), flow(ROW, CENTER, BETWEEN, 12, (8, 2, 8, 2)))
        self.Cols = make("Cols", ui.Panel, size(fill, fill), flow(ROW, STRETCH, START, gap=6))
        self.Column = make("Column", ui.Panel, size(fill, fill), flow(COLUMN, STRETCH, START, gap=6))
        self.Card = make("Card", ui.Panel, size(fill, None), flow(COLUMN, STRETCH, START, 4, (6, 5, 6, 6)))
        self.Row = make("Row", ui.Panel, size(fill, None), flow(ROW, CENTER, START, 4))
        # Docks: a panel with a title strip, like every engine editor.
        self.Dock = make("Dock", ui.Panel, size(None, fill), flow(COLUMN, STRETCH, START, 0))
        self.DockHead = make("DockHead", ui.Panel, size(fill, 13), flow(ROW, CENTER, START, 3, (5, 0, 3, 0)))
        self.DockBody = make("DockBody", ui.Panel, size(fill, fill), flow(COLUMN, STRETCH, START, 3, (4, 3, 4, 4)))
        self.Toolbar = make("Toolbar", ui.Panel, size(fill, 17), flow(ROW, CENTER, START, 2, (4, 0, 4, 0)))
        self.Status = make("StatusBar", ui.Panel, size(fill, 11), flow(ROW, CENTER, START, 8, (6, 0, 6, 0)))
        self.Spacer = make("Spacer", ui.Panel, size(fill, 1))
        # The palette: a sunny rounded bar, chunky tiles, pill-shaped shelves.
        self.Palette = make("Palette", ui.Panel, size(fill, 40), flow(ROW, CENTER, START, 4, (5, 3, 5, 3)))
        self.Shelf = make("Shelf", ui.Choice, size(48, 15))
        self.Tile = make("Tile", ui.Button, size(36, 33), flow(COLUMN, CENTER, CENTER, 1, (1, 2, 1, 1)))
        self.TileText = make("TileText", ui.Text, size(None, None))
        self.Tool = make("Tool", ui.Button, size(None, 13))
        self.Pill = make("Pill", ui.Button, size(None, 11), flow(ROW, CENTER, CENTER, 0, (4, 0, 4, 0)))
        self.Seg = make("Seg", ui.Choice, size(None, 13))
        self.Bubble = make("Bubble", ui.Text, size(fill, None))
        self.Chip = make("Chip", ui.Text, size(fill, 11), flow(COLUMN, START, START, 0, (3, 2, 3, 2)))
        self.Badge = make("Badge", ui.Text, size(None, None), flow(COLUMN, START, START, 0, (3, 1, 3, 1)))
        # The kit's popup prefabs are edited in place by `apply`: the kit
        # creates their instances itself (dialogs, tooltips, menus).
        # Text.
        self.Title = make("Title", ui.Text, size(None, None))
        self.Heading = make("Heading", ui.Text, size(None, None))
        self.Body = make("Body", ui.Text, size(None, None))
        self.Muted = make("Muted", ui.Text, size(None, None))
        self.Para = make("Para", ui.Text, size(fill, None))
        self.Rich = make("Rich", ui.RichText, size(fill, None))
        # Controls.
        for name in ("Primary", "Secondary", "Ghost", "Danger", "Swatch"):
            setattr(self, name, make(name, ui.Button, size(fill, None)))
        self.Item = make("Item", ui.Button, size(fill, None))
        self.Tab = make("Tab", ui.Choice, size(None, None))
        ui.role(self.Tab, "tab")
        ui.role(self.Title, "heading", level=1)
        ui.role(self.Heading, "heading", level=2)
        self.Switch = make("Switch", ui.Toggle)
        ui.role(self.Switch, "switch")
        self.Track = make("Track", ui.Slider)
        self.Gauge = make("Gauge", ui.Meter)
        self.Field = make("Field", ui.TextInput, size(None, 14))
        self.accents = ACCENTS
        self.apply(ORANGE)

    def apply(self, accent):
        """Restyles every instance of every theme prefab by editing the
        prefabs. Only colors change, so only Paint and TextStyle are set."""
        self.accent = accent

        def paint(prefab, fill, border=0, width=0.0, ring=accent):
            prefab.set(Paint(fill, border, float(width), ring))

        def text(prefab, color, scale=1.0, wrap=0):
            prefab.set(TextStyle(color, float(scale), wrap))

        clear = 0x00000000
        paint(self.Surface, BG0)
        paint(self.Bar, BG1, EDGE, 1)
        paint(self.Dock, BG1, EDGE, 1)
        paint(self.DockHead, HEAD)
        paint(self.DockBody, clear)
        paint(self.Toolbar, BG1)
        paint(self.Status, HEAD)
        paint(self.Spacer, clear)
        paint(self.Palette, SUN, BROWN, 1.5)
        self.Palette.set(Decor(radius=7.0, shadow_blur=4.0, shadow_dy=2.0, shadow_color=0x00000070, grad_to=SUN_LOW, grad_dir=1))
        paint(self.Shelf, SUN_DEEP, BROWN, 1.5)
        self.Shelf.set(Decor(radius=7.0))
        text(self.Shelf, BROWN)
        self.Shelf.set(States(checked_fill=TILE, checked_text=BROWN, hover_fill=SUN_LOW, checked_border=BROWN))
        paint(self.Tile, TILE, BROWN, 1.5, ring=BROWN)
        self.Tile.set(Decor(radius=6.0, shadow_blur=1.0, shadow_dy=2.0, shadow_color=0x7A4A0838))
        self.Tile.set(States(hover_fill=0xFFF1C4FF, pressed_fill=0xFFE08AFF, hover_border=0x2A1A02FF))
        text(self.TileText, BROWN)
        paint(self.Tool, clear, ring=accent)
        text(self.Tool, TEXT)
        self.Tool.set(Decor(radius=3.0))
        self.Tool.set(States(hover_fill=BG2, pressed_fill=EDGE, disabled_text=MUTED))
        paint(self.Pill, BG2, LINE, 1)
        text(self.Pill, TEXT)
        self.Pill.set(Decor(radius=5.5))
        self.Pill.set(States(hover_border=accent, pressed_fill=EDGE))
        paint(self.Seg, BG2, LINE, 1)
        text(self.Seg, MUTED)
        self.Seg.set(States(checked_fill=accent, checked_text=INK, hover_text=TEXT))
        paint(self.Bubble, BG2, 0, 0)
        text(self.Bubble, TEXT, wrap=1)
        self.Bubble.set(Decor(radius=4.0))
        for plain in (self.Cols, self.Column, self.Row):
            paint(plain, clear)
        paint(self.Card, 0x303237FF, EDGE, 1)
        self.Card.set(Decor(radius=3.0))
        paint(self.Chip, BG2, LINE, 1)
        paint(self.Badge, accent, ring=TEXT)
        # Kit prefabs: popups, menus, drop-downs, dialogs.
        ui.Popup.set(Paint(BG1, accent, 1.0, accent))
        ui.Tip.set(Paint(BG2, EDGE, 1.0, accent))
        ui.Tip.set(TextStyle(TEXT, 1.0, 0))
        ui.Backdrop.set(Paint(SHADE, 0, 0.0, accent))
        ui.Dialog.set(Paint(BG1, accent, 1.0, accent))
        ui.Dropdown.set(Paint(BG2, EDGE, 1.0, accent))
        ui.Dropdown.set(TextStyle(TEXT, 1.0, 0))
        ui.Option.set(Paint(0, 0, 0.0, accent))
        ui.Option.set(TextStyle(TEXT, 1.0, 0))
        ui.Option.set(States(hover_fill=BG2, hover_text=accent, pressed_fill=EDGE))
        ui.MenuItem.set(Paint(0, 0, 0.0, accent))
        ui.MenuItem.set(TextStyle(TEXT, 1.0, 0))
        ui.MenuItem.set(States(hover_fill=BG2, hover_text=accent, pressed_fill=EDGE, disabled_text=MUTED))
        ui.MenuTitle.set(Paint(0, 0, 0.0, accent))
        ui.MenuTitle.set(TextStyle(TEXT, 1.0, 0))
        ui.MenuTitle.set(States(hover_fill=BG2, hover_text=accent, pressed_fill=EDGE))
        ui.MenuBar.set(Paint(BG1, EDGE, 1.0, accent))
        ui.Sep.set(Paint(EDGE, 0, 0.0, accent))
        for bar in (ui.Scrubber, ui.Volume, ui.HueSlider, ui.AlphaSlider):
            bar.set(Paint(BG2, EDGE, 1.0, accent))
        for button in (ui.PlayButton, ui.MonthButton):
            button.set(Paint(BG2, EDGE, 1.0, accent))
            button.set(TextStyle(TEXT, 1.0, 0))
            button.set(States(hover_fill=EDGE, hover_text=accent, pressed_fill=BG0))
        ui.DayCell.set(Paint(BG2, 0, 0.0, accent))
        ui.DayCell.set(TextStyle(TEXT, 1.0, 0))
        ui.DayCell.set(States(hover_fill=EDGE, checked_fill=accent, checked_text=INK))
        ui.Swatch.set(Paint(accent, EDGE, 1.0, accent))
        ui.SortRow.set(Paint(BG2, EDGE, 1.0, accent))
        ui.SortRow.set(TextStyle(TEXT, 1.0, 0))
        ui.ResizeGrip.set(Paint(accent, 0, 0.0, accent))
        ui.DropBar.set(Paint(accent, 0, 0.0, accent))
        # Document and dock tabs: the open one is the dock's color with an
        # accent line on top (drawn by its border), the rest sit in the strip.
        ui.TabButton.set(Paint(HEAD, 0, 0.0, accent))
        ui.TabButton.set(TextStyle(MUTED, 1.0, 0))
        ui.TabButton.set(States(checked_fill=BG1, checked_text=TEXT, checked_border=accent, hover_text=TEXT))
        ui.TabButton.set(Decor(radius=2.0))
        ui.TabClose.set(Paint(BG2, EDGE, 1.0, accent))
        ui.TabClose.set(TextStyle(MUTED, 1.0, 0))
        ui.TabClose.set(States(hover_fill=DANGER, hover_text=TEXT))
        ui.SplitHandle.set(Paint(EDGE, 0, 0.0, accent))
        ui.SplitHandle.set(States(hover_fill=accent, pressed_fill=accent))
        ui.DetailsHead.set(Paint(0, 0, 0.0, accent))
        ui.DetailsHead.set(TextStyle(accent, 1.0, 0))
        ui.DetailsHead.set(States(hover_fill=BG2, hover_text=TEXT))
        ui.TreeLabel.set(Paint(0, 0, 0.0, accent))
        ui.TreeLabel.set(TextStyle(TEXT, 1.0, 0))
        ui.TreeLabel.set(States(hover_fill=BG2, checked_fill=accent, checked_text=INK))
        ui.TreeArrow.set(Paint(0, 0, 0.0, accent))
        ui.TreeArrow.set(TextStyle(accent, 1.0, 0))
        ui.RadioButton.set(Paint(BG0, EDGE, 1.0, accent))
        ui.RadioButton.set(Decor(radius=5.0))
        ui.RadioButton.set(States(checked_fill=accent, hover_border=accent))
        ui.LabelText.set(TextStyle(TEXT, 1.0, 0))
        ui.FormError.set(TextStyle(DANGER, 1.0, 0))
        ui.TableHeader.set(Paint(BG2, EDGE, 1.0, accent))
        ui.TableHeader.set(TextStyle(accent, 1.0, 0))
        ui.TableHeader.set(States(hover_fill=EDGE, pressed_fill=BG0))
        ui.TableCell.set(Paint(0, 0, 0.0, accent))
        ui.TableCell.set(TextStyle(TEXT, 1.0, 0))
        ui.TableCell.set(States(hover_fill=BG2, checked_fill=accent, checked_text=INK))
        paint(self.Primary, accent, ring=TEXT)
        paint(self.Secondary, BG2, LINE, 1)
        for b in (self.Primary, self.Secondary, self.Ghost, self.Danger):
            b.set(Decor(radius=3.0))
        paint(self.Ghost, clear, accent, 1)
        paint(self.Danger, DANGER, ring=TEXT)
        paint(self.Swatch, BG2, ring=TEXT)
        paint(self.Item, BG2)
        paint(self.Switch, BG2, EDGE, 1)
        paint(self.Track, BG2)
        paint(self.Gauge, BG2)
        paint(self.Field, 0x1F2023FF, EDGE, 1)
        self.Field.set(Decor(radius=2.0))
        paint(self.Rich, 0, 0, 0)

        text(self.Title, TEXT, 2)
        text(self.Heading, accent)
        text(self.Body, TEXT)
        text(self.Muted, MUTED)
        text(self.Para, TEXT, wrap=1)
        text(self.Rich, TEXT, wrap=1)
        text(ui.H1, TEXT, 3)
        text(ui.H2, accent, 2)
        text(ui.H3, TEXT, 1)
        text(self.Chip, TEXT)
        text(self.Badge, INK)
        text(self.Primary, INK)
        text(self.Secondary, TEXT)
        text(self.Ghost, accent)
        text(self.Danger, TEXT)
        text(self.Swatch, INK)
        text(self.Item, TEXT)
        # Tabs and list rows: flat until hovered; the chosen one is lit.
        paint(self.Tab, clear)
        text(self.Tab, TEXT)
        self.Tab.set(States(checked_fill=accent, checked_text=INK, hover_fill=BG2))
        text(self.Field, TEXT)


world.theme = Theme()
