//! Layout: a small flow layout over a tree of [`Node`]s (design doc 9).
//!
//! Pure data in, pure data out: no Flecs, no Python, no clock. The ECS
//! module (`ecs.rs`) builds a [`Tree`] from entities, calls [`layout`], and
//! writes the computed rectangles back, which is the authored/computed split
//! of 9.2.
//!
//! The model: a node is a box. It has a size per axis ([`Size`]: `Auto`
//! fits its content, `Fixed`, or `Fill(weight)` takes a share of what the
//! parent has left), padding, and flows its children in a row or a column
//! with a gap, a cross-axis alignment and a main-axis justification.
//! Absolute children sit at an offset from the parent's content box and do
//! not take part in the flow. All edges are snapped to whole units, computed
//! from the same boundary, so neighbors share edges (no gaps, no overlap).

use sage_core::host::{UI_ADVANCE, UI_GLYPH, UI_LINE_HEIGHT};

use crate::style::{Resolved, States};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// As large as the content needs.
    Auto,
    Fixed(f32),
    /// A share of the space left in the parent's flow, by weight.
    Fill(f32),
    /// A percentage (0 to 100) of the parent's content size on that axis. It
    /// takes no space while the parent measures itself.
    Percent(f32),
}

impl Size {
    /// From the component form: kind 0 auto, 1 fixed, 2 fill, 3 percent.
    pub fn from_parts(kind: u32, value: f32) -> Size {
        match kind {
            1 => Size::Fixed(value.max(0.0)),
            2 => Size::Fill(value.max(0.0)),
            3 => Size::Percent(value.max(0.0)),
            _ => Size::Auto,
        }
    }

    pub fn parts(self) -> (u32, f32) {
        match self {
            Size::Auto => (0, 0.0),
            Size::Fixed(v) => (1, v),
            Size::Fill(w) => (2, w),
            Size::Percent(p) => (3, p),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Column,
    Row,
}

impl Direction {
    pub fn from_u32(v: u32) -> Direction {
        if v == 1 {
            Direction::Row
        } else {
            Direction::Column
        }
    }
}

/// Cross-axis alignment of children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

impl Align {
    pub fn from_u32(v: u32) -> Align {
        match v {
            1 => Align::Center,
            2 => Align::End,
            3 => Align::Stretch,
            _ => Align::Start,
        }
    }
}

/// Main-axis distribution of leftover space (when nothing fills).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

impl Justify {
    pub fn from_u32(v: u32) -> Justify {
        match v {
            1 => Justify::Center,
            2 => Justify::End,
            3 => Justify::SpaceBetween,
            _ => Justify::Start,
        }
    }
}

/// One row or column of a grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// As large as the largest cell in it.
    Auto,
    Fixed(f32),
    /// A share of what the fixed and auto tracks leave, by weight.
    Fr(f32),
}

/// Parses `"100 1fr auto 2fr"`: a number is a fixed size, `Nfr` a share,
/// `auto` fits the content. Unreadable words are `auto`.
pub fn parse_tracks(s: &str) -> Vec<Track> {
    s.split_whitespace()
        .map(|w| {
            if let Some(f) = w.strip_suffix("fr") {
                Track::Fr(f.parse::<f32>().unwrap_or(1.0).max(0.0))
            } else if let Ok(v) = w.parse::<f32>() {
                Track::Fixed(v.max(0.0))
            } else {
                Track::Auto
            }
        })
        .collect()
}

/// A grid container: explicit column and row tracks (rows beyond the list
/// are `auto`) and the gaps between them. Children are placed in order,
/// row by row, or at their own `CellNode`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridNode {
    pub cols: Vec<Track>,
    pub rows: Vec<Track>,
    pub col_gap: f32,
    pub row_gap: f32,
}

/// Where a grid child sits: 1-based column and row (0 for the next free
/// slot) and how many tracks it covers (0 counts as 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellNode {
    pub col: u32,
    pub row: u32,
    pub col_span: u32,
    pub row_span: u32,
}

/// What a node does with the pointer and the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Widget {
    /// Decoration: the pointer passes through it.
    #[default]
    None,
    Button,
    Toggle,
    Slider,
    TextInput,
    /// Absorbs the pointer without doing anything: a modal backdrop or a
    /// panel that must not click through.
    Block,
    /// A read-only bar showing a value from its `Slider` component (a
    /// progress bar). The pointer passes through it and it takes no focus.
    Meter,
    /// A button that stays selected: it flips its `Toggle` like a check box
    /// but draws no mark, so its `checked` style variant is the whole look.
    /// The base of radio buttons and tabs.
    Choice,
    /// Something to drag (a split divider, a grabber): it reports the pointer
    /// movement since the press as `Drag` events. Takes no keyboard focus.
    Handle,
    /// Text that acts when clicked (a `<label for>`): it reports `Clicked`
    /// and takes no keyboard focus.
    Label,
    /// An embedded view of another simulation (`ui.viewport`). It takes the
    /// pointer, reports where it is in the view, and can have keyboard focus.
    Viewport,
}

impl Widget {
    pub fn from_u32(v: u32) -> Widget {
        match v {
            1 => Widget::Button,
            2 => Widget::Toggle,
            3 => Widget::Slider,
            4 => Widget::TextInput,
            5 => Widget::Block,
            6 => Widget::Meter,
            7 => Widget::Choice,
            8 => Widget::Handle,
            9 => Widget::Label,
            10 => Widget::Viewport,
            _ => Widget::None,
        }
    }

    pub fn focusable(self) -> bool {
        matches!(
            self,
            Widget::Button
                | Widget::Toggle
                | Widget::Choice
                | Widget::Slider
                | Widget::TextInput
                | Widget::Viewport
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// The overlap of two rectangles (zero-sized when they do not overlap).
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        Rect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.x + self.w && p[1] >= self.y && p[1] < self.y + self.h
    }
}

/// Packed `0xRRGGBBAA`.
pub type Color = u32;

pub fn rgba(c: Color) -> [u8; 4] {
    c.to_be_bytes()
}

/// Where a layer sits relative to its anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// Under the anchor.
    #[default]
    Below,
    Above,
    /// To the right of the anchor (a submenu).
    Right,
    Left,
    /// At a point (a context menu at the pointer).
    Point,
}

impl Placement {
    pub fn from_u32(v: u32) -> Placement {
        match v {
            1 => Placement::Above,
            2 => Placement::Right,
            3 => Placement::Left,
            4 => Placement::Point,
            _ => Placement::Below,
        }
    }
}

/// Alignment along the anchor's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Start,
    Center,
    End,
}

impl Edge {
    pub fn from_u32(v: u32) -> Edge {
        match v {
            1 => Edge::Center,
            2 => Edge::End,
            _ => Edge::Start,
        }
    }
}

/// A node that floats above the rest of the UI, placed next to an anchor
/// (popups, dropdown lists, menus, tooltips) or at a point. It is a root of
/// the tree; its position is computed after the rest has been laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerNode {
    /// The StableId of the anchor node (0 for none: use `point`).
    pub anchor: u64,
    pub placement: Placement,
    pub align: Edge,
    pub gap: f32,
    pub point: [f32; 2],
    /// Move to the other side when it would not fit in the viewport.
    pub flip: bool,
    /// Be as wide as the anchor (a dropdown list under its button).
    pub match_width: bool,
    /// Closes (is dismissed) on a press outside it or on Escape.
    pub dismiss: bool,
}

/// How an image fits the box it is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Stretched to the box.
    #[default]
    Stretch,
    /// As large as fits inside the box, keeping its proportions.
    Contain,
    /// As small as covers the box, keeping its proportions (cut off).
    Cover,
    /// Its natural size, centered.
    None,
    /// `Contain`, but never larger than its natural size.
    ScaleDown,
}

impl Fit {
    pub fn from_u32(v: u32) -> Fit {
        match v {
            1 => Fit::Contain,
            2 => Fit::Cover,
            3 => Fit::None,
            4 => Fit::ScaleDown,
            _ => Fit::Stretch,
        }
    }
}

/// An image shown inside a node (`<img>`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageNode {
    pub asset: u64,
    pub fit: Fit,
    pub tint: Color,
    /// The whole image's natural size in pixels (0 when unknown).
    pub size: [f32; 2],
    /// A sprite sheet: `cols` by `rows` equal frames, `frame` is shown.
    pub frame: u32,
    pub cols: u32,
    pub rows: u32,
}

impl ImageNode {
    /// The natural size of one frame.
    pub fn frame_size(&self) -> [f32; 2] {
        [
            self.size[0] / self.cols.max(1) as f32,
            self.size[1] / self.rows.max(1) as f32,
        ]
    }
}

/// A 9-slice image drawn as the node's background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceNode {
    pub asset: u64,
    /// Left, top, right, bottom, in image pixels.
    pub insets: [f32; 4],
    pub tint: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowNode {
    pub blur: f32,
    pub dy: f32,
    pub color: Color,
}

/// A two-color gradient over the node's fill: from `fill` to `to`, down
/// (`vertical`) or across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientNode {
    pub to: Color,
    pub vertical: bool,
}

/// A vector shape on a canvas, in points relative to the node's own top-left
/// corner, cut off at the node's rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShapeNode {
    /// 1 line from `pts[0]` to `pts[1]` of `width`; 2 filled triangle through
    /// the three points; 3 filled ellipse centered on `pts[0]` with radii
    /// `pts[1]`.
    pub kind: u32,
    pub pts: [[f32; 2]; 3],
    pub width: f32,
    pub color: Color,
}

/// An embedded view of a simulation: what it last drew, and (output) where
/// the pointer is in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewportNode {
    pub frame: Option<sage_core::host::Frame>,
    /// A picture drawn by the host instead of a frame of boxes (a 3D view
    /// projected to triangles): fitted into the node, y down, and the pointer
    /// is reported in its units.
    pub scene: Option<sage_core::host::UiFrame>,
    /// Output: the pointer relative to the node's top-left, when it is over
    /// the view or dragging from it.
    pub pointer: Option<[f32; 2]>,
    /// Output: mouse buttons held there (1 primary, 2 secondary, 4 middle).
    pub buttons: u32,
}

#[derive(Clone, Debug)]
pub struct Node {
    /// The StableId of the entity this node stands for.
    pub id: u64,
    /// Index of the parent in [`Tree::nodes`]; `None` for a root.
    pub parent: Option<usize>,
    pub width: Size,
    pub height: Size,
    pub direction: Direction,
    pub align: Align,
    pub justify: Justify,
    pub gap: f32,
    /// Left, top, right, bottom.
    pub padding: [f32; 4],
    /// Offset from the parent's content box (a root: from the screen's
    /// top-left). Takes the node out of the flow.
    pub absolute: Option<[f32; 2]>,
    /// Added to the parent's z; higher draws later (on top).
    pub z: i32,
    pub fill: Color,
    pub border: Color,
    pub border_width: f32,
    /// Corner radius of the fill and border, in UI units.
    pub radius: f32,
    pub shadow: Option<ShadowNode>,
    pub gradient: Option<GradientNode>,
    pub image: Option<ImageNode>,
    pub slice: Option<SliceNode>,
    /// 0 opaque to 1 invisible; multiplies down the tree.
    pub fade: f32,
    /// `display: none`: the node and its subtree take no space, draw nothing
    /// and take no pointer or focus.
    pub hidden: bool,
    /// Style variants by state.
    pub states: States,
    /// The colors a transition has reached, when the node has one.
    pub shown: Option<Resolved>,
    /// Slider fill, toggle mark and focus ring.
    pub accent: Color,
    pub text: String,
    pub text_color: Color,
    pub text_scale: f32,
    pub widget: Widget,
    pub enabled: bool,
    /// Tab order among focusable nodes; ties go in draw order.
    pub tab: i32,
    pub on: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    /// Floating next to an anchor, above everything else.
    pub layer: Option<LayerNode>,
    /// The pointer can rest on this node (it becomes `hot`) even though it
    /// is not a widget: a node with a tooltip.
    pub hoverable: bool,
    /// The node provides a context menu: a secondary press over it is
    /// reported (`EventKind::ContextRequested`).
    pub context: bool,
    /// A modal: while one exists, only its subtree can take keyboard focus.
    /// (Its `Block` widget or backdrop stops the pointer.) The topmost modal
    /// in draw order wins.
    pub modal: bool,
    /// Break the text into lines that fit the node's width.
    pub wrap: bool,
    /// A scroll container: its children are laid out as if it were as large
    /// as they need, shifted by `scroll_offset` along the flow direction, and
    /// cut off at its rectangle.
    pub scroll: bool,
    pub scroll_offset: f32,
    /// Text input: the caret as a character index.
    pub caret: usize,
    /// Text input: selection anchor, scroll, rules and undo history.
    pub field: FieldNode,
    /// Where the pointer was when a drag on this handle began.
    pub drag: Option<[f32; 2]>,
    /// What the node says about itself to a screen reader (see `access`).
    pub access: Option<crate::access::AccessInfo>,
    /// An SVG document drawn to fit the node (`None` when there is none).
    pub svg: Option<crate::svg::Svg>,
    /// The node's SVG could not be parsed: it draws a magenta box, like a
    /// missing image.
    pub svg_error: bool,
    /// How much of its own height an auto-height node shows, 0 to 1: the
    /// rest is cut off, so animating this from 0 to 1 is a height
    /// transition (`<details>` opening). 1 is normal.
    pub reveal: f32,
    /// Where this node goes among its siblings: lower first, ties in tree
    /// order (CSS `order`). Moving rows is changing their keys.
    pub order: i32,
    /// Inside a scroll container, a flow child with this set stays at this
    /// distance from the top (or left) of the view once scrolled past, until
    /// the end of the container's content (CSS `position: sticky`).
    pub sticky: Option<f32>,
    /// A scroll container that also scrolls across its flow direction.
    pub scroll_cross: bool,
    pub scroll_offset_cross: f32,
    /// The size of the content across the flow, when `scroll_cross`.
    pub content_cross: f32,
    /// A canvas shape drawn in this node's rectangle.
    pub shape: Option<ShapeNode>,
    /// An embedded simulation view.
    pub viewport: Option<ViewportNode>,
    /// Something that can be picked up and dropped: its payload and kind.
    pub draggable: Option<(u64, u32)>,
    /// Kinds of draggable this node accepts a drop of (a bit set; 0 for none).
    pub drop_kinds: u32,
    /// Output: a drag of an accepted kind is over this node.
    pub drop_over: bool,
    /// A key chord that acts as a click on this node: key and modifiers.
    pub shortcut: Option<[u32; 2]>,
    /// The pointer selects this node's text (the anchor is `field.anchor`,
    /// the moving end `caret`).
    pub selectable: bool,
    /// Space outside the box: left, top, right, bottom.
    pub margin: [f32; 4],
    /// Smallest and largest size per axis (0 for no limit).
    pub size_min: [f32; 2],
    pub size_max: [f32; 2],
    /// Width divided by height; sizes an `auto` axis from the other one.
    pub aspect: f32,
    /// Overrides the parent's cross alignment for this node.
    pub align_self: Option<Align>,
    /// Shifts the node after layout without moving anything else.
    pub offset: [f32; 2],
    /// Children that do not fit along the flow continue on a new line.
    pub flow_wrap: bool,
    /// Space between those lines.
    pub cross_gap: f32,
    pub grid: Option<GridNode>,
    pub cell: Option<CellNode>,
    /// Rich text: per-character styles and link targets (`text` is the plain
    /// text). Links make the node hoverable and clickable.
    pub rich: Option<crate::text::Rich>,
    /// Set by interaction, read by drawing.
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    /// Computed by [`layout`].
    pub rect: Rect,
    /// The text as drawn: `text` broken into lines when `wrap` is set.
    pub lines: String,
    /// The size of a scroll container's content along its flow direction.
    pub content: f32,
    /// Where this node is visible: the rectangles of its scrolling
    /// ancestors, intersected. `None` means unclipped.
    pub clip: Option<Rect>,
}

impl Default for Node {
    fn default() -> Node {
        Node {
            id: 0,
            parent: None,
            width: Size::Auto,
            height: Size::Auto,
            direction: Direction::Column,
            align: Align::Start,
            justify: Justify::Start,
            gap: 0.0,
            padding: [0.0; 4],
            absolute: None,
            z: 0,
            fill: 0,
            border: 0,
            border_width: 0.0,
            radius: 0.0,
            shadow: None,
            gradient: None,
            image: None,
            slice: None,
            fade: 0.0,
            hidden: false,
            states: States::default(),
            shown: None,
            accent: 0xffff_ffff,
            text: String::new(),
            text_color: 0xffff_ffff,
            text_scale: 1.0,
            widget: Widget::None,
            enabled: true,
            tab: 0,
            on: false,
            value: 0.0,
            min: 0.0,
            max: 1.0,
            step: 0.0,
            layer: None,
            context: false,
            hoverable: false,
            modal: false,
            wrap: false,
            scroll: false,
            scroll_offset: 0.0,
            caret: 0,
            field: FieldNode::default(),
            drag: None,
            access: None,
            svg: None,
            svg_error: false,
            reveal: 1.0,
            order: 0,
            sticky: None,
            scroll_cross: false,
            scroll_offset_cross: 0.0,
            content_cross: 0.0,
            shape: None,
            viewport: None,
            draggable: None,
            drop_kinds: 0,
            drop_over: false,
            shortcut: None,
            selectable: false,
            margin: [0.0; 4],
            size_min: [0.0; 2],
            size_max: [0.0; 2],
            aspect: 0.0,
            align_self: None,
            offset: [0.0; 2],
            flow_wrap: false,
            cross_gap: 0.0,
            grid: None,
            cell: None,
            rich: None,
            hovered: false,
            pressed: false,
            focused: false,
            rect: Rect::default(),
            lines: String::new(),
            content: 0.0,
            clip: None,
        }
    }
}

/// Nodes in StableId order. Siblings flow in that order (creation order);
/// a `ZIndex` changes drawing and hit testing, never the flow.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

/// Deepest nesting followed, so a malformed tree cannot recurse forever.
const MAX_DEPTH: usize = 64;

impl Tree {
    /// Which nodes take part: not `hidden` themselves or through an ancestor.
    pub fn live(&self) -> Vec<bool> {
        fn walk(t: &Tree, memo: &mut [Option<bool>], i: usize, depth: usize) -> bool {
            if let Some(v) = memo[i] {
                return v;
            }
            if depth > MAX_DEPTH {
                return true;
            }
            let parent = t.nodes[i].parent.filter(|&p| p < t.nodes.len() && p != i);
            let v = !t.nodes[i].hidden && parent.is_none_or(|p| walk(t, memo, p, depth + 1));
            memo[i] = Some(v);
            v
        }
        let mut memo = vec![None; self.nodes.len()];
        (0..self.nodes.len())
            .map(|i| walk(self, &mut memo, i, 0))
            .collect()
    }

    /// Each node's fade including its ancestors': a node 50% faded inside a
    /// parent 50% faded is 75% faded.
    pub fn effective_fade(&self) -> Vec<f32> {
        (0..self.nodes.len())
            .map(|i| {
                let mut keep = 1.0f32;
                let mut at = Some(i);
                for _ in 0..=MAX_DEPTH {
                    let Some(a) = at else { break };
                    keep *= 1.0 - self.nodes[a].fade.clamp(0.0, 1.0);
                    at = self.nodes[a]
                        .parent
                        .filter(|&p| p < self.nodes.len() && p != a);
                }
                1.0 - keep
            })
            .collect()
    }

    pub fn children(&self) -> Vec<Vec<usize>> {
        let live = self.live();
        let mut out = vec![vec![]; self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if !live[i] {
                continue;
            }
            if let Some(p) = n.parent
                && p < self.nodes.len()
                && p != i
            {
                out[p].push(i);
            }
        }
        // Siblings go by their `order` key; the sort is stable, so equal keys
        // keep tree order.
        for list in &mut out {
            if list.iter().any(|&k| self.nodes[k].order != 0) {
                list.sort_by_key(|&k| self.nodes[k].order);
            }
        }
        out
    }

    pub fn roots(&self) -> Vec<usize> {
        let live = self.live();
        (0..self.nodes.len())
            .filter(|&i| live[i])
            .filter(|&i| {
                self.nodes[i]
                    .parent
                    .is_none_or(|p| p >= self.nodes.len() || p == i)
            })
            .collect()
    }

    /// Back to front: depth first, children in order, then a stable sort on
    /// the z accumulated down the tree.
    pub fn draw_order(&self) -> Vec<usize> {
        let kids = self.children();
        let mut seen = vec![false; self.nodes.len()];
        let mut order: Vec<(i32, usize)> = vec![];
        fn walk(
            tree: &Tree,
            kids: &[Vec<usize>],
            seen: &mut [bool],
            order: &mut Vec<(i32, usize)>,
            i: usize,
            z: i32,
            depth: usize,
        ) {
            if seen[i] || depth > MAX_DEPTH {
                return;
            }
            seen[i] = true;
            let z = z.saturating_add(tree.nodes[i].z);
            order.push((z, i));
            for &c in &kids[i] {
                walk(tree, kids, seen, order, c, z, depth + 1);
            }
        }
        for r in self.roots() {
            walk(self, &kids, &mut seen, &mut order, r, 0, 0);
        }
        order.sort_by_key(|&(z, _)| z);
        order.into_iter().map(|(_, i)| i).collect()
    }
}

/// Everything a text input keeps besides its text and caret. Mirrors the
/// `TextField` and `History` components.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldNode {
    /// The other end of the selection (a character index).
    pub anchor: usize,
    /// First visible column (one line) or row (several lines).
    pub view: usize,
    /// The column vertical motion aims for; `usize::MAX` for none.
    pub want: usize,
    pub multiline: bool,
    pub masked: bool,
    pub numeric: bool,
    pub max_len: usize,
    pub placeholder: String,
    /// Text an input method is composing (not yet part of the text); drawn at
    /// the caret, underlined, while this field has focus.
    pub preedit: String,
    pub hist: crate::text::History,
}

impl Default for FieldNode {
    fn default() -> FieldNode {
        FieldNode {
            anchor: 0,
            view: 0,
            want: usize::MAX,
            multiline: false,
            masked: false,
            numeric: false,
            max_len: 256,
            placeholder: String::new(),
            preedit: String::new(),
            hist: crate::text::History::default(),
        }
    }
}

/// Size of `text` at `scale`, matching `BitmapFont::measure`.
pub fn text_size(text: &str, scale: f32) -> [f32; 2] {
    if text.is_empty() {
        return [0.0, 0.0];
    }
    let lines = text.split('\n');
    let count = lines.clone().count();
    let widest = lines.map(|l| l.chars().count()).max().unwrap_or(0);
    let w = if widest == 0 {
        0.0
    } else {
        ((widest - 1) as f32 * UI_ADVANCE + UI_GLYPH[0]) * scale
    };
    let h = ((count - 1) as f32 * UI_LINE_HEIGHT + UI_GLYPH[1]) * scale;
    [w, h]
}

/// How many characters fit in `width` at `scale`.
pub fn chars_per_line(width: f32, scale: f32) -> usize {
    let cols = ((width / scale - UI_GLYPH[0]) / UI_ADVANCE).floor() + 1.0;
    if cols.is_finite() && cols >= 1.0 {
        cols as usize
    } else {
        1
    }
}

/// Breaks `text` into lines of at most `width` units at `scale`: at spaces
/// when it can, in the middle of a word when a word is longer than a line.
/// Existing `\n` stay. Runs of spaces collapse only where a line breaks.
/// Does this node's static text use the proportional face? Inputs and rich
/// text count columns, so they stay on the grid.
fn proportional(n: &Node) -> Option<std::rc::Rc<dyn sage_core::host::TextMetrics>> {
    if n.widget == Widget::TextInput || n.rich.is_some() {
        return None;
    }
    sage_core::host::text_metrics()
}

/// The size of a node's text: the grid's, or the proportional face's.
pub fn node_text_size(n: &Node, text: &str) -> [f32; 2] {
    let Some(m) = proportional(n) else {
        return text_size(text, n.text_scale);
    };
    if text.is_empty() {
        return [0.0, 0.0];
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let w = lines.iter().map(|l| m.line_width(l)).fold(0.0, f32::max);
    let h = (lines.len() - 1) as f32 * m.line_height() + UI_GLYPH[1];
    [w * n.text_scale, h * n.text_scale]
}

/// A node's text broken into lines for `width`: by columns on the grid, by
/// measured width with a proportional face.
pub fn node_wrap_text(n: &Node, width: f32) -> String {
    let Some(m) = proportional(n) else {
        return wrap_text(&n.text, n.text_scale, width);
    };
    let room = (width / n.text_scale).max(1.0);
    let mut out: Vec<String> = vec![];
    for para in n.text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let try_line = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if line.is_empty() || m.line_width(&try_line) <= room {
                line = try_line;
                continue;
            }
            out.push(std::mem::take(&mut line));
            // A word wider than a line is broken by characters.
            let mut rest = word.to_string();
            while m.line_width(&rest) > room && rest.chars().count() > 1 {
                let mut take = 1;
                while take < rest.chars().count()
                    && m.line_width(&rest.chars().take(take + 1).collect::<String>()) <= room
                {
                    take += 1;
                }
                out.push(rest.chars().take(take).collect());
                rest = rest.chars().skip(take).collect();
            }
            line = rest;
        }
        out.push(line);
    }
    out.join("\n")
}

pub fn wrap_text(text: &str, scale: f32, width: f32) -> String {
    let max = chars_per_line(width, scale);
    let mut out: Vec<String> = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        let mut len = 0usize;
        for word in para.split(' ') {
            let mut word: Vec<char> = word.chars().collect();
            // Break a word longer than a line.
            while word.len() > max {
                if len > 0 {
                    out.push(std::mem::take(&mut line));
                    len = 0;
                }
                out.push(word.drain(..max).collect());
            }
            let need = word.len() + usize::from(len > 0);
            if len > 0 && len + need > max {
                out.push(std::mem::take(&mut line));
                len = 0;
            }
            if len > 0 {
                line.push(' ');
                len += 1;
            }
            line.extend(word.iter());
            len += word.len();
        }
        out.push(line);
    }
    out.join("\n")
}

fn spec(n: &Node, axis: usize) -> Size {
    if axis == 0 { n.width } else { n.height }
}

struct Pass<'a> {
    tree: &'a mut Tree,
    kids: Vec<Vec<usize>>,
    intrinsic: Vec<[f32; 2]>,
    /// Content width each wrapping node got on the previous pass.
    hints: Vec<Option<f32>>,
    /// Content width each wrapping node gets on this pass.
    next: Vec<Option<f32>>,
}

/// Splits items with main sizes `mains` into lines that fit `avail` (greedy,
/// `gap` between items). Without `avail` there is one line. Returns index
/// ranges; an item wider than a line gets a line of its own.
fn break_lines(mains: &[f32], avail: Option<f32>, gap: f32) -> Vec<std::ops::Range<usize>> {
    let Some(avail) = avail else {
        return std::iter::once(0..mains.len()).collect();
    };
    let mut out = vec![];
    let (mut start, mut used) = (0, 0.0f32);
    for (k, &m) in mains.iter().enumerate() {
        let need = if k > start { used + gap + m } else { m };
        if k > start && need > avail + 0.001 {
            out.push(start..k);
            start = k;
            used = m;
        } else {
            used = need;
        }
    }
    out.push(start..mains.len());
    out
}

/// Where a grid child goes: its first column and row and how many it spans.
struct Placed {
    k: usize,
    col: usize,
    row: usize,
    cs: usize,
    rs: usize,
}

impl Pass<'_> {
    fn clamp(&self, k: usize, axis: usize, v: f32) -> f32 {
        let n = &self.tree.nodes[k];
        let mut v = v;
        if n.size_max[axis] > 0.0 {
            v = v.min(n.size_max[axis]);
        }
        if n.size_min[axis] > 0.0 {
            v = v.max(n.size_min[axis]);
        }
        v
    }

    /// The size a child asks of its parent on `axis`, margins included:
    /// fixed sizes win over the measured one; fill takes its measured size;
    /// a percentage asks for nothing.
    fn ask(&self, k: usize, measured: [f32; 2], axis: usize) -> f32 {
        let kn = &self.tree.nodes[k];
        let v = match spec(kn, axis) {
            Size::Fixed(f) => f,
            Size::Percent(_) => 0.0,
            Size::Auto | Size::Fill(_) => measured[axis],
        };
        self.clamp(k, axis, v) + kn.margin[axis] + kn.margin[2 + axis]
    }

    fn place_grid(&self, i: usize, flow: &[usize]) -> (Vec<Placed>, usize, usize) {
        let g = self.tree.nodes[i].grid.clone().unwrap_or_default();
        let ncols = g.cols.len().max(1);
        let mut taken: std::collections::BTreeSet<(usize, usize)> = Default::default();
        let mut out = vec![];
        let (mut cr, mut cc) = (0usize, 0usize);
        let mut nrows = g.rows.len();
        for &k in flow {
            let cell = self.tree.nodes[k].cell.unwrap_or_default();
            let cs = (cell.col_span.max(1) as usize).min(ncols);
            let rs = cell.row_span.max(1) as usize;
            let (col, row) = if cell.col > 0 && cell.row > 0 {
                (
                    (cell.col as usize - 1).min(ncols - cs),
                    cell.row as usize - 1,
                )
            } else {
                // The next free slot, scanning row by row from the cursor.
                let (mut r, mut c) = (cr, cc);
                loop {
                    if c + cs > ncols {
                        r += 1;
                        c = 0;
                        continue;
                    }
                    let free =
                        (0..rs).all(|dr| (0..cs).all(|dc| !taken.contains(&(r + dr, c + dc))));
                    if free {
                        break;
                    }
                    c += 1;
                }
                (cr, cc) = (r, c + cs);
                (c, r)
            };
            for dr in 0..rs {
                for dc in 0..cs {
                    taken.insert((row + dr, col + dc));
                }
            }
            nrows = nrows.max(row + rs);
            out.push(Placed {
                k,
                col,
                row,
                cs,
                rs,
            });
        }
        (out, ncols, nrows)
    }

    /// Track sizes along one axis of a grid: fixed ones as given, `auto` and
    /// `fr` ones as large as their cells ask (`bases`), and then the `fr`
    /// ones grow to share `extent` when there is room.
    fn tracks(
        specs: &[Track],
        count: usize,
        asks: &[(usize, usize, f32)],
        gap: f32,
        extent: Option<f32>,
    ) -> Vec<f32> {
        let spec_of = |j: usize| specs.get(j).copied().unwrap_or(Track::Auto);
        let mut size: Vec<f32> = (0..count)
            .map(|j| match spec_of(j) {
                Track::Fixed(v) => v,
                _ => 0.0,
            })
            .collect();
        // Single-track cells first, then the ones that span.
        for pass in [false, true] {
            for &(start, span, ask) in asks {
                if (span > 1) != pass {
                    continue;
                }
                let end = (start + span).min(count);
                let have: f32 =
                    size[start..end].iter().sum::<f32>() + gap * (span.saturating_sub(1)) as f32;
                if ask > have {
                    // The extra goes to the last track in the span that can grow.
                    if let Some(j) = (start..end)
                        .rev()
                        .find(|&j| !matches!(spec_of(j), Track::Fixed(_)))
                    {
                        size[j] += ask - have;
                    }
                }
            }
        }
        if let Some(extent) = extent {
            let used: f32 = (0..count)
                .filter(|&j| !matches!(spec_of(j), Track::Fr(_)))
                .map(|j| size[j])
                .sum::<f32>()
                + gap * count.saturating_sub(1) as f32;
            let weights: f32 = (0..count)
                .map(|j| {
                    if let Track::Fr(w) = spec_of(j) {
                        w
                    } else {
                        0.0
                    }
                })
                .sum();
            let left = extent - used;
            if weights > 0.0 && left > 0.0 {
                for (j, sz) in size.iter_mut().enumerate() {
                    if let Track::Fr(w) = spec_of(j) {
                        *sz = sz.max(left * w / weights);
                    }
                }
            }
        }
        size
    }

    /// The grid's track sizes for a content box `extent` (or its own measure).
    fn grid_sizes(
        &self,
        i: usize,
        plan: &(Vec<Placed>, usize, usize),
        extent: [Option<f32>; 2],
    ) -> [Vec<f32>; 2] {
        let g = self.tree.nodes[i].grid.clone().unwrap_or_default();
        let (placed, ncols, nrows) = plan;
        let asks = |axis: usize| -> Vec<(usize, usize, f32)> {
            placed
                .iter()
                .map(|p| {
                    let (start, span) = if axis == 0 {
                        (p.col, p.cs)
                    } else {
                        (p.row, p.rs)
                    };
                    (start, span, self.ask(p.k, self.intrinsic[p.k], axis))
                })
                .collect()
        };
        [
            Pass::tracks(&g.cols, *ncols, &asks(0), g.col_gap, extent[0]),
            Pass::tracks(&g.rows, *nrows, &asks(1), g.row_gap, extent[1]),
        ]
    }

    fn measure(&mut self, i: usize, depth: usize) -> [f32; 2] {
        if depth > MAX_DEPTH {
            return [0.0; 2];
        }
        let kids = self.kids[i].clone();
        let sizes: Vec<[f32; 2]> = kids.iter().map(|&k| self.measure(k, depth + 1)).collect();
        for (&k, s) in kids.iter().zip(&sizes) {
            self.intrinsic[k] = *s;
        }
        let n = &self.tree.nodes[i];
        let flow_kids: Vec<usize> = kids
            .iter()
            .copied()
            .filter(|&k| self.tree.nodes[k].absolute.is_none())
            .collect();
        let m = if n.direction == Direction::Row { 0 } else { 1 };
        let c = 1 - m;
        let mut content = [0.0; 2];
        if n.grid.is_some() {
            let plan = self.place_grid(i, &flow_kids);
            let g = n.grid.clone().unwrap_or_default();
            let t = self.grid_sizes(i, &plan, [None, None]);
            content[0] = t[0].iter().sum::<f32>() + g.col_gap * t[0].len().saturating_sub(1) as f32;
            content[1] = t[1].iter().sum::<f32>() + g.row_gap * t[1].len().saturating_sub(1) as f32;
        } else {
            let items: Vec<[f32; 2]> = flow_kids
                .iter()
                .map(|&k| {
                    [
                        self.ask(k, self.intrinsic[k], 0),
                        self.ask(k, self.intrinsic[k], 1),
                    ]
                })
                .collect();
            let pad_main = n.padding[m] + n.padding[2 + m];
            let avail = if !n.flow_wrap {
                None
            } else if m == 0 {
                self.hints[i]
            } else if let Size::Fixed(h) = n.height {
                Some((h - pad_main).max(0.0))
            } else {
                None
            };
            let mains: Vec<f32> = items.iter().map(|s| s[m]).collect();
            let lines = break_lines(&mains, avail, n.gap);
            let (mut main, mut cross) = (0.0f32, 0.0f32);
            for l in &lines {
                let part = &items[l.clone()];
                let line_main: f32 = part.iter().map(|s| s[m]).sum::<f32>()
                    + n.gap * part.len().saturating_sub(1) as f32;
                main = main.max(line_main);
                cross += part.iter().map(|s| s[c]).fold(0.0, f32::max);
            }
            cross += n.cross_gap * lines.len().saturating_sub(1) as f32;
            content[m] = main;
            content[c] = cross;
        }
        let shown = match (n.wrap, self.hints[i]) {
            (true, Some(width)) => node_wrap_text(n, width),
            _ => n.text.clone(),
        };
        let text = node_text_size(n, &shown);
        let img = n.image.map_or([0.0; 2], |i| i.frame_size());
        let w = content[0].max(text[0]).max(img[0]) + n.padding[0] + n.padding[2];
        let h = (content[1].max(text[1]).max(img[1]) + n.padding[1] + n.padding[3])
            * n.reveal.clamp(0.0, 1.0);
        self.intrinsic[i] = [w, h];
        [w, h]
    }

    /// The size a child takes in a box of `avail` on one axis: its own size
    /// when it has one, the box (less margins) when it fills or stretches.
    fn resolve(&self, k: usize, axis: usize, avail: f32, stretch: bool) -> f32 {
        let kn = &self.tree.nodes[k];
        let room = (avail - kn.margin[axis] - kn.margin[2 + axis]).max(0.0);
        let v = match spec(kn, axis) {
            Size::Fixed(v) => v,
            Size::Percent(p) => p / 100.0 * avail,
            Size::Fill(_) => room,
            Size::Auto if stretch => room,
            Size::Auto => self.intrinsic[k][axis],
        };
        self.clamp(k, axis, v)
    }

    fn arrange(&mut self, i: usize, r: Rect, clip: Option<Rect>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let off = self.tree.nodes[i].offset;
        let (x0, y0) = ((r.x + off[0]).round(), (r.y + off[1]).round());
        let (x1, y1) = ((r.x + off[0] + r.w).round(), (r.y + off[1] + r.h).round());
        let rect = Rect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        };
        self.tree.nodes[i].rect = rect;
        self.tree.nodes[i].clip = clip;
        let n = self.tree.nodes[i].clone();
        let child_clip = if n.scroll || n.reveal < 1.0 {
            Some(clip.map_or(rect, |c| c.intersect(&rect)))
        } else {
            clip
        };
        let content = Rect {
            x: rect.x + n.padding[0],
            y: rect.y + n.padding[1],
            w: (rect.w - n.padding[0] - n.padding[2]).max(0.0),
            h: (rect.h - n.padding[1] - n.padding[3]).max(0.0),
        };
        let origin = [content.x, content.y];
        let mut extent = [content.w, content.h];
        let m = if n.direction == Direction::Row { 0 } else { 1 };
        if n.wrap || n.flow_wrap {
            self.next[i] = Some(content.w);
        }
        // A scroll container lays its children out in as much room as they
        // need along the flow, then shifts them by the clamped offset.
        let mut scroll = 0.0;
        if n.scroll {
            let pad_main = n.padding[m] + n.padding[2 + m];
            let need = (self.intrinsic[i][m] - pad_main).max(0.0);
            scroll = n.scroll_offset.clamp(0.0, (need - extent[m]).max(0.0));
            let node = &mut self.tree.nodes[i];
            node.scroll_offset = scroll;
            node.content = need;
            extent[m] = extent[m].max(need);
        }
        let (flow, absolute): (Vec<usize>, Vec<usize>) = self.kids[i]
            .iter()
            .partition(|&&k| self.tree.nodes[k].absolute.is_none());

        if n.grid.is_some() {
            self.arrange_grid(i, &flow, origin, extent, scroll, m, child_clip, depth);
        } else {
            self.arrange_flow(i, &flow, origin, extent, scroll, child_clip, depth);
        }
        for k in absolute {
            let [ax, ay] = self.tree.nodes[k].absolute.unwrap_or([0.0; 2]);
            let w = self.resolve(k, 0, extent[0], false);
            let h = self.resolve(k, 1, extent[1], false);
            let mut at = [origin[0] + ax, origin[1] + ay];
            at[m] -= scroll;
            self.arrange(
                k,
                Rect {
                    x: at[0],
                    y: at[1],
                    w,
                    h,
                },
                child_clip,
                depth + 1,
            );
        }
        if n.scroll {
            self.stick(i, origin[m], scroll, extent[m], m);
            if n.scroll_cross {
                self.scroll_across(
                    i,
                    origin[1 - m],
                    if m == 0 { content.h } else { content.w },
                    m,
                    child_clip,
                );
            }
        }
    }

    /// Moves `delta` along an axis for a node and everything below it. Clips
    /// that are not `outer` (the clip of the shifted container) move too:
    /// they belong to a scroll container inside the shifted part.
    fn shift(&mut self, i: usize, axis: usize, delta: f32, outer: Option<Rect>) {
        if delta == 0.0 {
            return;
        }
        let mut stack = vec![(i, 0usize)];
        while let Some((k, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                continue;
            }
            let node = &mut self.tree.nodes[k];
            if axis == 0 {
                node.rect.x += delta;
            } else {
                node.rect.y += delta;
            }
            if k != i
                && let Some(c) = &mut node.clip
                && Some(*c) != outer
            {
                if axis == 0 {
                    c.x += delta;
                } else {
                    c.y += delta;
                }
            }
            for &c in &self.kids[k] {
                stack.push((c, depth + 1));
            }
        }
    }

    /// Sticky children of scroll container `i`: each that has scrolled past
    /// the start of the view is held at its inset, pushed up by the next
    /// sticky one and never past the end of the content.
    fn stick(&mut self, i: usize, start: f32, scroll: f32, view: f32, m: usize) {
        let sticky: Vec<usize> = self.kids[i]
            .iter()
            .copied()
            .filter(|&k| {
                self.tree.nodes[k].sticky.is_some() && self.tree.nodes[k].absolute.is_none()
            })
            .collect();
        let pos = |t: &Tree, k: usize| {
            if m == 0 {
                t.nodes[k].rect.x
            } else {
                t.nodes[k].rect.y
            }
        };
        let size = |t: &Tree, k: usize| {
            if m == 0 {
                t.nodes[k].rect.w
            } else {
                t.nodes[k].rect.h
            }
        };
        let content_end = start - scroll + self.tree.nodes[i].content.max(view);
        for (idx, &k) in sticky.iter().enumerate() {
            let inset = self.tree.nodes[k].sticky.unwrap_or(0.0);
            let want = start + inset;
            let at = pos(self.tree, k);
            if at >= want {
                continue;
            }
            let mut limit = content_end - size(self.tree, k);
            if let Some(&next) = sticky.get(idx + 1) {
                limit = limit.min(pos(self.tree, next) - size(self.tree, k));
            }
            let delta = (want - at).min(limit - at).max(0.0);
            let outer = self.tree.nodes[i].clip;
            self.shift(k, m, delta, outer);
        }
    }

    /// Scrolling across the flow: measures how far the descendants reach,
    /// clamps the offset, and shifts them.
    fn scroll_across(
        &mut self,
        i: usize,
        start: f32,
        view: f32,
        m: usize,
        child_clip: Option<Rect>,
    ) {
        let c = 1 - m;
        let mut hi = start;
        let mut stack: Vec<(usize, usize)> = self.kids[i].iter().map(|&k| (k, 0)).collect();
        while let Some((k, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                continue;
            }
            let r = self.tree.nodes[k].rect;
            hi = hi.max(if c == 0 { r.x + r.w } else { r.y + r.h });
            stack.extend(self.kids[k].iter().map(|&g| (g, depth + 1)));
        }
        let need = (hi - start).max(0.0);
        let off = self.tree.nodes[i]
            .scroll_offset_cross
            .clamp(0.0, (need - view).max(0.0));
        let node = &mut self.tree.nodes[i];
        node.content_cross = need;
        node.scroll_offset_cross = off;
        for k in self.kids[i].clone() {
            self.shift(k, c, -off, child_clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn arrange_flow(
        &mut self,
        i: usize,
        flow: &[usize],
        origin: [f32; 2],
        extent: [f32; 2],
        scroll: f32,
        child_clip: Option<Rect>,
        depth: usize,
    ) {
        let n = self.tree.nodes[i].clone();
        let m = if n.direction == Direction::Row { 0 } else { 1 };
        let c = 1 - m;
        // Each child's main size before sharing out the free space.
        let base: Vec<f32> = flow
            .iter()
            .map(|&k| {
                let kn = &self.tree.nodes[k];
                let v = match spec(kn, m) {
                    Size::Fixed(v) => v,
                    Size::Auto => self.intrinsic[k][m],
                    Size::Fill(_) => 0.0,
                    Size::Percent(p) => p / 100.0 * extent[m],
                };
                self.clamp(k, m, v)
            })
            .collect();
        let weights: Vec<f32> = flow
            .iter()
            .map(|&k| match spec(&self.tree.nodes[k], m) {
                Size::Fill(w) => w,
                _ => 0.0,
            })
            .collect();
        let all_margins: Vec<[f32; 4]> = self.tree.nodes.iter().map(|n| n.margin).collect();
        let margins = |k: usize, axis: usize| (all_margins[k][axis], all_margins[k][2 + axis]);
        let outer: Vec<f32> = flow
            .iter()
            .zip(&base)
            .map(|(&k, b)| b + margins(k, m).0 + margins(k, m).1)
            .collect();
        let avail = n.flow_wrap.then_some(extent[m]);
        let lines = break_lines(&outer, avail, n.gap);
        let single = lines.len() == 1 && !n.flow_wrap;
        let mut line_origin = origin[c];
        for l in lines {
            let idxs: Vec<usize> = l.collect();
            let gaps = n.gap * idxs.len().saturating_sub(1) as f32;
            let weight_sum: f32 = idxs.iter().map(|&x| weights[x]).sum();
            let free = extent[m] - idxs.iter().map(|&x| outer[x]).sum::<f32>() - gaps;
            let (mut offset, mut extra_gap) = (0.0, 0.0);
            if weight_sum <= 0.0 {
                let left = free.max(0.0);
                match n.justify {
                    Justify::Start => {}
                    Justify::Center => offset = left / 2.0,
                    Justify::End => offset = left,
                    Justify::SpaceBetween => {
                        if idxs.len() > 1 {
                            extra_gap = left / (idxs.len() - 1) as f32;
                        }
                    }
                }
            }
            // The line's cross size: the whole box for a single line, else
            // the tallest item on it.
            let line_c = if single {
                extent[c]
            } else {
                idxs.iter()
                    .map(|&x| {
                        let k = flow[x];
                        let kn = &self.tree.nodes[k];
                        let own = match spec(kn, c) {
                            Size::Fixed(v) => v,
                            Size::Percent(p) => p / 100.0 * extent[c],
                            Size::Fill(_) => 0.0,
                            Size::Auto => self.intrinsic[k][c],
                        };
                        self.clamp(k, c, own) + margins(k, c).0 + margins(k, c).1
                    })
                    .fold(0.0, f32::max)
            };
            let mut pen = origin[m] + offset - scroll;
            for &x in &idxs {
                let k = flow[x];
                let (ms, me) = margins(k, m);
                let (cs, ce) = margins(k, c);
                let kn = &self.tree.nodes[k];
                let align = kn.align_self.unwrap_or(n.align);
                let aspect = kn.aspect;
                let main_auto = matches!(spec(kn, m), Size::Auto);
                let cross_auto = matches!(spec(kn, c), Size::Auto) && align != Align::Stretch;
                let mut main = if weight_sum > 0.0 && weights[x] > 0.0 {
                    self.clamp(k, m, free.max(0.0) * weights[x] / weight_sum)
                } else {
                    base[x]
                };
                let mut cross = self.resolve(k, c, line_c, align == Align::Stretch);
                if aspect > 0.0 {
                    if main_auto && !cross_auto {
                        main = if m == 0 {
                            cross * aspect
                        } else {
                            cross / aspect
                        };
                    } else if cross_auto && !main_auto {
                        cross = if c == 0 { main * aspect } else { main / aspect };
                    }
                }
                let space = line_c - cs - ce - cross;
                let cross_pos = line_origin
                    + cs
                    + match align {
                        Align::Start | Align::Stretch => 0.0,
                        Align::Center => space / 2.0,
                        Align::End => space,
                    };
                let mut kr = [0.0; 4];
                kr[m] = pen + ms;
                kr[c] = cross_pos;
                kr[2 + m] = main;
                kr[2 + c] = cross;
                self.arrange(
                    k,
                    Rect {
                        x: kr[0],
                        y: kr[1],
                        w: kr[2],
                        h: kr[3],
                    },
                    child_clip,
                    depth + 1,
                );
                pen += ms + main + me + n.gap + extra_gap;
            }
            line_origin += line_c + n.cross_gap;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn arrange_grid(
        &mut self,
        i: usize,
        flow: &[usize],
        origin: [f32; 2],
        extent: [f32; 2],
        scroll: f32,
        m: usize,
        child_clip: Option<Rect>,
        depth: usize,
    ) {
        let n = self.tree.nodes[i].clone();
        let g = n.grid.clone().unwrap_or_default();
        let plan = self.place_grid(i, flow);
        let t = self.grid_sizes(i, &plan, [Some(extent[0]), Some(extent[1])]);
        let starts = |sizes: &[f32], gap: f32| {
            let mut at = vec![];
            let mut pen = 0.0;
            for s in sizes {
                at.push(pen);
                pen += s + gap;
            }
            at
        };
        let (cx, ry) = (starts(&t[0], g.col_gap), starts(&t[1], g.row_gap));
        for p in &plan.0 {
            let cw: f32 =
                t[0][p.col..p.col + p.cs].iter().sum::<f32>() + g.col_gap * (p.cs - 1) as f32;
            let rh: f32 = t[1][p.row..p.row + p.rs.min(t[1].len() - p.row)]
                .iter()
                .sum::<f32>()
                + g.row_gap * (p.rs.min(t[1].len() - p.row) - 1) as f32;
            let kn = &self.tree.nodes[p.k];
            let align = kn.align_self.unwrap_or(n.align);
            let (ml, mt, mb) = (kn.margin[0], kn.margin[1], kn.margin[3]);
            let w = self.resolve(p.k, 0, cw, false);
            let mut h = self.resolve(p.k, 1, rh, align == Align::Stretch);
            let mut w2 = w;
            let kn = &self.tree.nodes[p.k];
            if kn.aspect > 0.0 {
                if matches!(spec(kn, 1), Size::Auto) && align != Align::Stretch {
                    h = w2 / kn.aspect;
                } else if matches!(spec(kn, 0), Size::Auto) {
                    w2 = h * kn.aspect;
                }
            }
            let free = rh - mt - mb - h;
            let y = match align {
                Align::Start | Align::Stretch => 0.0,
                Align::Center => free / 2.0,
                Align::End => free,
            };
            // A child narrower than its cell sits at the cell's start, middle
            // or end, by the same `align_self` (CSS `place-self`).
            let free_w = (cw - ml - kn.margin[2] - w2).max(0.0);
            let x = match (kn.align_self, matches!(spec(kn, 0), Size::Fixed(_))) {
                (Some(Align::Center), true) => free_w / 2.0,
                (Some(Align::End), true) => free_w,
                _ => 0.0,
            };
            let mut at = [
                origin[0] + cx[p.col] + ml + x,
                origin[1] + ry[p.row] + mt + y,
            ];
            at[m] -= scroll;
            self.arrange(
                p.k,
                Rect {
                    x: at[0],
                    y: at[1],
                    w: w2,
                    h,
                },
                child_clip,
                depth + 1,
            );
        }
    }
}

/// Positions every layer next to its anchor from the rectangles of the last
/// pass. Returns true if any moved (or was resized), so the tree needs
/// another pass.
fn place_layers(tree: &mut Tree, viewport: [f32; 2]) -> bool {
    let live = tree.live();
    let mut changed = false;
    for (i, &is_live) in live.iter().enumerate() {
        let Some(l) = tree.nodes[i].layer else {
            continue;
        };
        if !is_live || tree.nodes[i].parent.is_some() {
            continue;
        }
        let anchor = if l.anchor != 0 {
            tree.nodes
                .iter()
                .position(|n| n.id == l.anchor && n.id != tree.nodes[i].id)
        } else {
            None
        };
        let a = anchor.map(|k| tree.nodes[k].rect);
        if l.match_width
            && let Some(a) = a
            && tree.nodes[i].width != Size::Fixed(a.w)
        {
            tree.nodes[i].width = Size::Fixed(a.w);
            changed = true;
        }
        let (w, h) = (tree.nodes[i].rect.w, tree.nodes[i].rect.h);
        let (vw, vh) = (viewport[0], viewport[1]);
        // The box the layer is placed around: the anchor, or a point.
        let r = a.unwrap_or(Rect {
            x: l.point[0],
            y: l.point[1],
            w: 0.0,
            h: 0.0,
        });
        let along = |start: f32, extent: f32, own: f32| match l.align {
            Edge::Start => start,
            Edge::Center => start + (extent - own) / 2.0,
            Edge::End => start + extent - own,
        };
        let placement = if a.is_none() {
            Placement::Point
        } else {
            l.placement
        };
        let (mut x, mut y) = match placement {
            Placement::Below => (along(r.x, r.w, w), r.y + r.h + l.gap),
            Placement::Above => (along(r.x, r.w, w), r.y - h - l.gap),
            Placement::Right => (r.x + r.w + l.gap, along(r.y, r.h, h)),
            Placement::Left => (r.x - w - l.gap, along(r.y, r.h, h)),
            Placement::Point => (r.x + l.gap, r.y + l.gap),
        };
        if l.flip {
            match placement {
                Placement::Below if y + h > vh && r.y - h - l.gap >= 0.0 => y = r.y - h - l.gap,
                Placement::Above if y < 0.0 && r.y + r.h + l.gap + h <= vh => y = r.y + r.h + l.gap,
                Placement::Right if x + w > vw && r.x - w - l.gap >= 0.0 => x = r.x - w - l.gap,
                Placement::Left if x < 0.0 && r.x + r.w + l.gap + w <= vw => x = r.x + r.w + l.gap,
                Placement::Point => {
                    if x + w > vw {
                        x = (r.x - w).max(0.0);
                    }
                    if y + h > vh {
                        y = (r.y - h).max(0.0);
                    }
                }
                _ => {}
            }
        }
        x = x.min(vw - w).max(0.0);
        y = y.min(vh - h).max(0.0);
        let at = Some([x, y]);
        let moved = tree.nodes[i]
            .absolute
            .is_none_or(|p| (p[0] - x).abs() > 0.01 || (p[1] - y).abs() > 0.01);
        if moved {
            tree.nodes[i].absolute = at;
            changed = true;
        }
    }
    changed
}

/// Computes every node's `rect`, `clip`, `lines` and scroll state for a
/// screen of `viewport` units, then places layers next to their anchors.
/// Wrapping text makes a node's height depend on its width, which the flow
/// decides, so a pass repeats (at most four times) until the widths wrapping
/// nodes got stop changing; layers repeat the whole thing (at most four
/// times) until their positions stop changing, so a layer anchored to
/// another layer settles too.
pub fn layout(tree: &mut Tree, viewport: [f32; 2]) {
    for _ in 0..4 {
        layout_pass(tree, viewport);
        if !place_layers(tree, viewport) {
            break;
        }
    }
}

fn layout_pass(tree: &mut Tree, viewport: [f32; 2]) {
    let kids = tree.children();
    let roots = tree.roots();
    let count = tree.nodes.len();
    let mut hints: Vec<Option<f32>> = vec![None; count];
    for _ in 0..4 {
        let mut pass = Pass {
            tree,
            kids: kids.clone(),
            intrinsic: vec![[0.0; 2]; count],
            hints: hints.clone(),
            next: vec![None; count],
        };
        for &r in &roots {
            pass.measure(r, 0);
        }
        for &r in &roots {
            let n = &pass.tree.nodes[r];
            let [ox, oy] = n.absolute.unwrap_or([0.0; 2]);
            let size = |s: Size, own: f32, screen: f32| match s {
                Size::Fixed(v) => v,
                Size::Fill(_) => screen,
                Size::Percent(p) => p / 100.0 * screen,
                Size::Auto => own,
            };
            let w = size(n.width, pass.intrinsic[r][0], viewport[0]);
            let h = size(n.height, pass.intrinsic[r][1], viewport[1]);
            pass.arrange(r, Rect { x: ox, y: oy, w, h }, None, 0);
        }
        let next = pass.next;
        if next == hints {
            break;
        }
        hints = next;
    }
    // A hidden node is not drawn: wrapping it at its stale (often zero)
    // width would break it character by character for nothing.
    let live = tree.live();
    for (n, live) in tree.nodes.iter_mut().zip(live) {
        n.lines = if n.wrap && live {
            let width = n.rect.w - n.padding[0] - n.padding[2];
            node_wrap_text(n, width)
        } else {
            n.text.clone()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(parent: Option<usize>) -> Node {
        Node {
            parent,
            ..Node::default()
        }
    }

    fn fixed(parent: Option<usize>, w: f32, h: f32) -> Node {
        Node {
            width: Size::Fixed(w),
            height: Size::Fixed(h),
            ..node(parent)
        }
    }

    fn rects(t: &Tree) -> Vec<[f32; 4]> {
        t.nodes
            .iter()
            .map(|n| [n.rect.x, n.rect.y, n.rect.w, n.rect.h])
            .collect()
    }

    #[test]
    fn a_column_stacks_children_with_gap_and_padding() {
        let mut t = Tree {
            nodes: vec![
                Node {
                    padding: [4.0; 4],
                    gap: 2.0,
                    ..node(None)
                },
                fixed(Some(0), 20.0, 10.0),
                fixed(Some(0), 30.0, 12.0),
            ],
        };
        layout(&mut t, [200.0, 100.0]);
        // Auto root: widest child + padding, children + gap + padding.
        assert_eq!(
            rects(&t),
            vec![
                [0.0, 0.0, 38.0, 32.0],
                [4.0, 4.0, 20.0, 10.0],
                [4.0, 16.0, 30.0, 12.0],
            ]
        );
    }

    #[test]
    fn a_row_with_fill_children_splits_the_rest_by_weight() {
        let mut t = Tree {
            nodes: vec![
                Node {
                    direction: Direction::Row,
                    width: Size::Fixed(100.0),
                    height: Size::Fixed(10.0),
                    gap: 5.0,
                    ..node(None)
                },
                fixed(Some(0), 20.0, 10.0),
                Node {
                    width: Size::Fill(1.0),
                    ..node(Some(0))
                },
                Node {
                    width: Size::Fill(3.0),
                    ..node(Some(0))
                },
            ],
        };
        layout(&mut t, [200.0, 100.0]);
        // 100 - 20 - two gaps of 5 = 70 shared 1:3 = 17.5 and 52.5.
        let r = rects(&t);
        assert_eq!(r[1], [0.0, 0.0, 20.0, 10.0]);
        assert_eq!(r[2][0], 25.0);
        assert_eq!(r[3][0] + r[3][2], 100.0, "the last child ends at the edge");
        // Fill on the cross axis stretches; an Auto child here has no
        // content, so it is 0 high only if nothing stretches it.
        assert_eq!(r[2][3], 0.0);
    }

    #[test]
    fn neighbors_share_edges_after_snapping() {
        let mut t = Tree {
            nodes: vec![Node {
                direction: Direction::Row,
                width: Size::Fixed(100.0),
                height: Size::Fixed(10.0),
                ..node(None)
            }],
        };
        for _ in 0..3 {
            t.nodes.push(Node {
                width: Size::Fill(1.0),
                height: Size::Fixed(10.0),
                ..node(Some(0))
            });
        }
        layout(&mut t, [100.0, 10.0]);
        let r = rects(&t);
        for k in 1..3 {
            assert_eq!(r[k][0] + r[k][2], r[k + 1][0], "no gap or overlap");
        }
        assert_eq!(r[3][0] + r[3][2], 100.0);
        // Every edge is a whole number.
        assert!(r.iter().flatten().all(|v| v.fract() == 0.0), "{r:?}");
    }

    #[test]
    fn alignment_and_justification() {
        let make = |align, justify| {
            let mut t = Tree {
                nodes: vec![
                    Node {
                        direction: Direction::Row,
                        width: Size::Fixed(100.0),
                        height: Size::Fixed(40.0),
                        align,
                        justify,
                        ..node(None)
                    },
                    fixed(Some(0), 10.0, 10.0),
                    fixed(Some(0), 10.0, 20.0),
                ],
            };
            layout(&mut t, [100.0, 40.0]);
            rects(&t)
        };
        let r = make(Align::Center, Justify::Center);
        assert_eq!(r[1], [40.0, 15.0, 10.0, 10.0]);
        assert_eq!(r[2], [50.0, 10.0, 10.0, 20.0]);
        let r = make(Align::End, Justify::End);
        assert_eq!(r[1], [80.0, 30.0, 10.0, 10.0]);
        let r = make(Align::Stretch, Justify::SpaceBetween);
        assert_eq!(r[1][0], 0.0);
        assert_eq!(r[2][0], 90.0);
        assert_eq!(r[1][3], 10.0, "a fixed height is kept even when stretching");
    }

    #[test]
    fn text_sets_the_size_of_a_leaf() {
        let mut t = Tree {
            nodes: vec![Node {
                text: "Hi".into(),
                text_scale: 2.0,
                padding: [3.0, 2.0, 3.0, 2.0],
                ..node(None)
            }],
        };
        layout(&mut t, [100.0, 100.0]);
        // "Hi": (1 * 6 + 5) * 2 = 22 wide, 7 * 2 = 14 high, plus padding.
        assert_eq!(rects(&t), vec![[0.0, 0.0, 28.0, 18.0]]);
        assert_eq!(text_size("", 3.0), [0.0, 0.0]);
        assert_eq!(text_size("a\nbcd", 1.0), [17.0, 16.0]);
    }

    #[test]
    fn absolute_children_leave_the_flow() {
        let mut t = Tree {
            nodes: vec![
                Node {
                    padding: [5.0; 4],
                    ..fixed(None, 100.0, 50.0)
                },
                fixed(Some(0), 10.0, 10.0),
                Node {
                    absolute: Some([20.0, 7.0]),
                    ..fixed(Some(0), 4.0, 4.0)
                },
                fixed(Some(0), 10.0, 10.0),
            ],
        };
        layout(&mut t, [200.0, 200.0]);
        let r = rects(&t);
        assert_eq!(r[2], [25.0, 12.0, 4.0, 4.0]);
        assert_eq!(
            r[3][1], 15.0,
            "the third child follows the first, not the absolute one"
        );
    }

    #[test]
    fn draw_order_follows_the_tree_and_z() {
        let mut t = Tree {
            nodes: vec![
                node(None),
                node(Some(0)),
                node(Some(0)),
                node(Some(1)),
                Node { z: 5, ..node(None) },
            ],
        };
        assert_eq!(t.draw_order(), vec![0, 1, 3, 2, 4]);
        // A child's z lifts its whole subtree above its siblings.
        t.nodes[1].z = 1;
        assert_eq!(t.draw_order(), vec![0, 2, 1, 3, 4]);
    }

    #[test]
    fn a_malformed_tree_cannot_loop() {
        let mut t = Tree {
            nodes: vec![node(Some(1)), node(Some(0))],
        };
        layout(&mut t, [10.0, 10.0]);
        assert!(t.draw_order().len() <= 2);
        let mut s = Tree {
            nodes: vec![node(Some(0)), node(Some(9))],
        };
        layout(&mut s, [10.0, 10.0]);
        assert_eq!(
            s.roots(),
            vec![0, 1],
            "self and dangling parents make roots"
        );
    }

    #[test]
    fn text_wraps_at_spaces_and_breaks_long_words() {
        // 11 columns: 5 + 10 * 6 = 65 units at scale 1.
        assert_eq!(chars_per_line(65.0, 1.0), 11);
        assert_eq!(chars_per_line(64.9, 1.0), 10);
        assert_eq!(chars_per_line(0.0, 1.0), 1, "never fewer than one column");
        assert_eq!(chars_per_line(130.0, 2.0), 11, "scale divides the width");
        assert_eq!(
            wrap_text("the quick brown fox", 1.0, 65.0),
            "the quick\nbrown fox"
        );
        assert_eq!(wrap_text("short", 1.0, 65.0), "short");
        assert_eq!(
            wrap_text("abcdefghijklmnop", 1.0, 65.0),
            "abcdefghijk\nlmnop"
        );
        assert_eq!(
            wrap_text("a\n\nb", 1.0, 65.0),
            "a\n\nb",
            "explicit breaks stay"
        );
        assert_eq!(wrap_text("", 1.0, 65.0), "");
        // One column: every character is its own line.
        assert_eq!(wrap_text("aa bb", 1.0, 5.0), "a\na\nb\nb");
    }

    #[test]
    fn a_wrapping_label_gets_taller_when_its_width_is_narrow() {
        let make = |width: f32| {
            let mut t = Tree {
                nodes: vec![
                    Node {
                        width: Size::Fixed(width),
                        padding: [2.0; 4],
                        ..node(None)
                    },
                    Node {
                        width: Size::Fill(1.0),
                        text: "the quick brown fox jumps".into(),
                        wrap: true,
                        ..node(Some(0))
                    },
                    fixed(Some(0), 10.0, 5.0),
                ],
            };
            layout(&mut t, [300.0, 300.0]);
            t
        };
        // Wide: one line of 7 units, then the box below it.
        let wide = make(300.0);
        assert_eq!(wide.nodes[1].lines, "the quick brown fox jumps");
        assert_eq!(wide.nodes[1].rect.h, 7.0);
        // 71 units wide inside the padding: 11 columns, so three lines, and the
        // box below moves down by the extra two lines.
        let narrow = make(75.0);
        assert_eq!(narrow.nodes[1].lines, "the quick\nbrown fox\njumps");
        assert_eq!(narrow.nodes[1].rect.h, 7.0 + 2.0 * 9.0);
        assert_eq!(narrow.nodes[2].rect.y, 2.0 + 25.0);
        // The parent grew to hold it (it is Auto high).
        assert_eq!(narrow.nodes[0].rect.h, 2.0 + 25.0 + 5.0 + 2.0);
    }

    #[test]
    fn a_scroll_container_shifts_and_clips_its_children() {
        let mut nodes = vec![Node {
            width: Size::Fixed(50.0),
            height: Size::Fixed(30.0),
            scroll: true,
            scroll_offset: 25.0,
            padding: [0.0, 5.0, 0.0, 5.0],
            ..node(None)
        }];
        for _ in 0..4 {
            nodes.push(fixed(Some(0), 50.0, 20.0));
        }
        let mut t = Tree { nodes };
        layout(&mut t, [200.0, 200.0]);
        // Content: 4 * 20 = 80 inside a 20-unit view (30 - padding).
        assert_eq!(t.nodes[0].content, 80.0);
        assert_eq!(t.nodes[0].scroll_offset, 25.0);
        assert_eq!(t.nodes[1].rect.y, 5.0 - 25.0);
        assert_eq!(t.nodes[2].rect.y, 0.0, "5 + 20 - 25");
        let clip = t.nodes[1]
            .clip
            .expect("children of a scroll container are clipped");
        assert_eq!((clip.x, clip.y, clip.w, clip.h), (0.0, 0.0, 50.0, 30.0));
        assert_eq!(
            t.nodes[0].clip, None,
            "the container itself is not clipped by itself"
        );
        // An offset past the end is clamped.
        t.nodes[0].scroll_offset = 1000.0;
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].scroll_offset, 60.0);
        t.nodes[0].scroll_offset = -5.0;
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].scroll_offset, 0.0);
    }

    #[test]
    fn nested_scroll_containers_intersect_their_clips() {
        let mut t = Tree {
            nodes: vec![
                Node {
                    scroll: true,
                    ..fixed(None, 100.0, 50.0)
                },
                Node {
                    scroll: true,
                    scroll_offset: 0.0,
                    ..fixed(Some(0), 100.0, 80.0)
                },
                fixed(Some(1), 40.0, 200.0),
            ],
        };
        layout(&mut t, [300.0, 300.0]);
        let c = t.nodes[2].clip.unwrap();
        assert_eq!(
            (c.w, c.h),
            (100.0, 50.0),
            "the outer view is the smaller one"
        );
        assert_eq!(t.nodes[1].clip.map(|c| c.h), Some(50.0));
    }

    #[test]
    fn rect_intersection() {
        let a = Rect {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
        };
        let b = Rect {
            x: 5.0,
            y: 8.0,
            w: 10.0,
            h: 10.0,
        };
        assert_eq!(
            a.intersect(&b),
            Rect {
                x: 5.0,
                y: 8.0,
                w: 5.0,
                h: 2.0
            }
        );
        let far = Rect {
            x: 50.0,
            y: 50.0,
            w: 1.0,
            h: 1.0,
        };
        let none = a.intersect(&far);
        assert!(none.w == 0.0 || none.h == 0.0);
    }

    #[test]
    fn a_hidden_node_and_its_subtree_take_no_space_and_are_not_live() {
        let mut t = Tree {
            nodes: vec![
                Node {
                    gap: 5.0,
                    ..node(None)
                },
                fixed(Some(0), 10.0, 10.0),
                Node {
                    hidden: true,
                    ..fixed(Some(0), 10.0, 30.0)
                },
                fixed(Some(2), 4.0, 4.0),
                fixed(Some(0), 10.0, 10.0),
            ],
        };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.live(), vec![true, true, false, false, true]);
        assert_eq!(
            t.nodes[0].rect.h, 25.0,
            "10 + gap 5 + 10: the hidden one is skipped"
        );
        assert_eq!(t.nodes[4].rect.y, 15.0);
        assert!(!t.draw_order().contains(&2) && !t.draw_order().contains(&3));
        // Showing it again brings it back into the flow.
        t.nodes[2].hidden = false;
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[0].rect.h, 10.0 + 5.0 + 30.0 + 5.0 + 10.0);
    }

    #[test]
    fn an_auto_sized_image_is_its_natural_frame_size() {
        let img = |cols, rows| ImageNode {
            asset: 1,
            fit: Fit::Stretch,
            tint: 0xffff_ffff,
            size: [64.0, 32.0],
            frame: 0,
            cols,
            rows,
        };
        let mut t = Tree {
            nodes: vec![Node {
                image: Some(img(1, 1)),
                padding: [2.0; 4],
                ..node(None)
            }],
        };
        layout(&mut t, [200.0, 200.0]);
        assert_eq!((t.nodes[0].rect.w, t.nodes[0].rect.h), (68.0, 36.0));
        // A 4x2 sprite sheet: each frame is 16x16.
        t.nodes[0].image = Some(img(4, 2));
        layout(&mut t, [200.0, 200.0]);
        assert_eq!((t.nodes[0].rect.w, t.nodes[0].rect.h), (20.0, 20.0));
        // A fixed size wins, as for any node.
        t.nodes[0].width = Size::Fixed(50.0);
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].rect.w, 50.0);
    }

    #[test]
    fn fade_multiplies_down_the_tree() {
        let t = Tree {
            nodes: vec![
                Node {
                    fade: 0.5,
                    ..node(None)
                },
                Node {
                    fade: 0.5,
                    ..node(Some(0))
                },
                node(Some(1)),
            ],
        };
        assert_eq!(t.effective_fade(), vec![0.5, 0.75, 0.75]);
    }

    /// An anchor button at (30, 40) of size 20 x 10 on a 100 x 100 screen,
    /// and a 30 x 20 layer anchored to it.
    fn with_layer(l: LayerNode) -> Tree {
        let mut t = Tree {
            nodes: vec![
                Node {
                    id: 1,
                    absolute: Some([30.0, 40.0]),
                    ..fixed(None, 20.0, 10.0)
                },
                Node {
                    id: 2,
                    layer: Some(l),
                    ..fixed(None, 30.0, 20.0)
                },
            ],
        };
        layout(&mut t, [100.0, 100.0]);
        t
    }

    fn layer(placement: Placement, align: Edge) -> LayerNode {
        LayerNode {
            anchor: 1,
            placement,
            align,
            gap: 2.0,
            point: [0.0; 2],
            flip: true,
            match_width: false,
            dismiss: true,
        }
    }

    fn at(t: &Tree, i: usize) -> (f32, f32) {
        (t.nodes[i].rect.x, t.nodes[i].rect.y)
    }

    #[test]
    fn a_layer_sits_next_to_its_anchor() {
        let below = with_layer(layer(Placement::Below, Edge::Start));
        assert_eq!(
            at(&below, 1),
            (30.0, 52.0),
            "under the anchor, left edges aligned, gap 2"
        );
        assert_eq!(
            at(&with_layer(layer(Placement::Below, Edge::Center)), 1),
            (25.0, 52.0)
        );
        assert_eq!(
            at(&with_layer(layer(Placement::Below, Edge::End)), 1),
            (20.0, 52.0)
        );
        assert_eq!(
            at(&with_layer(layer(Placement::Above, Edge::Start)), 1),
            (30.0, 18.0)
        );
        assert_eq!(
            at(&with_layer(layer(Placement::Right, Edge::Start)), 1),
            (52.0, 40.0)
        );
        // To the left would start at x = -2, off the screen, so it flips to the right.
        assert_eq!(
            at(&with_layer(layer(Placement::Left, Edge::Start)), 1),
            (52.0, 40.0)
        );
        // From further right it fits on the left.
        let mut far = with_layer(layer(Placement::Left, Edge::Start));
        far.nodes[0].absolute = Some([60.0, 40.0]);
        layout(&mut far, [100.0, 100.0]);
        assert_eq!(at(&far, 1), (60.0 - 30.0 - 2.0, 40.0));
    }

    #[test]
    fn a_layer_flips_to_the_other_side_when_it_would_not_fit_and_clamps_otherwise() {
        // Anchor near the bottom: below would run off the screen, so it goes above.
        let mut t = with_layer(layer(Placement::Below, Edge::Start));
        t.nodes[0].absolute = Some([30.0, 85.0]);
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(at(&t, 1), (30.0, 85.0 - 20.0 - 2.0), "flipped above");
        // With flipping off it is clamped into the viewport instead.
        let mut off = layer(Placement::Below, Edge::Start);
        off.flip = false;
        let mut t = with_layer(off);
        t.nodes[0].absolute = Some([30.0, 85.0]);
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(at(&t, 1).1, 80.0, "clamped: 100 - 20");
        // Near the right edge it is pulled back in horizontally.
        let mut t = with_layer(layer(Placement::Below, Edge::Start));
        t.nodes[0].absolute = Some([90.0, 40.0]);
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(at(&t, 1).0, 70.0);
        // A submenu to the right flips to the left at the right edge.
        let mut t = with_layer(layer(Placement::Right, Edge::Start));
        t.nodes[0].absolute = Some([75.0, 40.0]);
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(at(&t, 1).0, 75.0 - 30.0 - 2.0);
    }

    #[test]
    fn a_layer_can_match_its_anchors_width_and_sit_at_a_point() {
        let mut l = layer(Placement::Below, Edge::Start);
        l.match_width = true;
        let t = with_layer(l);
        assert_eq!(t.nodes[1].rect.w, 20.0, "as wide as the anchor");
        let mut p = layer(Placement::Point, Edge::Start);
        p.anchor = 0;
        p.point = [60.0, 70.0];
        p.gap = 0.0;
        let t = with_layer(p);
        assert_eq!(at(&t, 1), (60.0, 70.0));
        // A point near the corner opens up and to the left.
        let mut p = layer(Placement::Point, Edge::Start);
        p.anchor = 0;
        p.point = [95.0, 95.0];
        p.gap = 0.0;
        let t = with_layer(p);
        assert_eq!(at(&t, 1), (65.0, 75.0));
    }

    #[test]
    fn a_layer_anchored_to_another_layer_settles() {
        // A menu under a button, and a submenu to the right of the menu.
        let mut t = Tree {
            nodes: vec![
                Node {
                    id: 1,
                    absolute: Some([10.0, 10.0]),
                    ..fixed(None, 20.0, 10.0)
                },
                Node {
                    id: 2,
                    layer: Some(layer(Placement::Below, Edge::Start)),
                    ..fixed(None, 30.0, 20.0)
                },
                Node {
                    id: 3,
                    layer: Some(LayerNode {
                        anchor: 2,
                        ..layer(Placement::Right, Edge::Start)
                    }),
                    ..fixed(None, 25.0, 15.0)
                },
            ],
        };
        // The first layer's anchor is node 1.
        t.nodes[1].layer.as_mut().unwrap().anchor = 1;
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(at(&t, 1), (10.0, 22.0));
        assert_eq!(
            at(&t, 2),
            (10.0 + 30.0 + 2.0, 22.0),
            "next to the menu, wherever it ended up"
        );
    }

    #[test]
    fn a_closed_layer_takes_no_part() {
        let mut t = with_layer(layer(Placement::Below, Edge::Start));
        t.nodes[1].hidden = true;
        layout(&mut t, [100.0, 100.0]);
        assert!(!t.draw_order().contains(&1));
    }

    fn root_col(w: f32, h: f32) -> Node {
        fixed(None, w, h)
    }

    #[test]
    fn margins_add_space_around_a_child_in_both_directions() {
        let mut a = fixed(Some(0), 10.0, 10.0);
        a.margin = [2.0, 3.0, 4.0, 5.0];
        let b = fixed(Some(0), 10.0, 10.0);
        let mut t = Tree {
            nodes: vec![root_col(100.0, 100.0), a, b],
        };
        layout(&mut t, [100.0, 100.0]);
        // Column: a starts after its top margin; b after a, its bottom margin.
        assert_eq!(rects(&t)[1], [2.0, 3.0, 10.0, 10.0]);
        assert_eq!(rects(&t)[2], [0.0, 18.0, 10.0, 10.0]);
        // An auto parent includes the margins in its size.
        let mut a = fixed(Some(0), 10.0, 10.0);
        a.margin = [2.0, 3.0, 4.0, 5.0];
        let mut t = Tree {
            nodes: vec![node(None), a],
        };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(rects(&t)[0][2..], [16.0, 18.0]);
    }

    #[test]
    fn min_and_max_limit_a_size_whatever_asked_it() {
        let mut fill = node(Some(0));
        fill.width = Size::Fill(1.0);
        fill.height = Size::Fixed(10.0);
        fill.size_max = [30.0, 0.0];
        let mut small = fixed(Some(0), 5.0, 5.0);
        small.size_min = [20.0, 12.0];
        let mut t = Tree {
            nodes: vec![root_col(100.0, 100.0), fill, small],
        };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(rects(&t)[1][2], 30.0, "a filling child stops at its max");
        assert_eq!(
            rects(&t)[2][2..],
            [20.0, 12.0],
            "a small child grows to its min"
        );
    }

    #[test]
    fn a_percentage_is_of_the_parents_content_box() {
        let mut half = node(Some(0));
        half.width = Size::Percent(50.0);
        half.height = Size::Percent(25.0);
        let mut t = Tree {
            nodes: vec![
                Node {
                    padding: [10.0, 10.0, 10.0, 10.0],
                    ..root_col(120.0, 100.0)
                },
                half,
            ],
        };
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(rects(&t)[1], [10.0, 10.0, 50.0, 20.0]);
    }

    #[test]
    fn aspect_ratio_sizes_an_auto_axis_from_the_other() {
        let mut img = node(Some(0));
        img.width = Size::Fixed(80.0);
        img.aspect = 2.0;
        let mut t = Tree {
            nodes: vec![root_col(100.0, 100.0), img],
        };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(rects(&t)[1][2..], [80.0, 40.0]);
    }

    #[test]
    fn align_self_overrides_the_parents_cross_alignment() {
        let a = fixed(Some(0), 10.0, 10.0);
        let mut b = fixed(Some(0), 10.0, 10.0);
        b.align_self = Some(Align::End);
        let mut c = fixed(Some(0), 10.0, 10.0);
        c.align_self = Some(Align::Center);
        let mut t = Tree {
            nodes: vec![root_col(100.0, 100.0), a, b, c],
        };
        layout(&mut t, [100.0, 100.0]);
        let xs: Vec<f32> = rects(&t)[1..].iter().map(|r| r[0]).collect();
        assert_eq!(xs, vec![0.0, 90.0, 45.0]);
    }

    #[test]
    fn a_relative_offset_moves_the_node_and_its_children_but_not_its_siblings() {
        let mut a = fixed(Some(0), 20.0, 10.0);
        a.offset = [5.0, 7.0];
        let inner = fixed(Some(1), 4.0, 4.0);
        let b = fixed(Some(0), 20.0, 10.0);
        let mut t = Tree {
            nodes: vec![root_col(100.0, 100.0), a, inner, b],
        };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(rects(&t)[1][..2], [5.0, 7.0]);
        assert_eq!(rects(&t)[2][..2], [5.0, 7.0]);
        assert_eq!(rects(&t)[3][..2], [0.0, 10.0], "the flow did not move");
    }

    #[test]
    fn a_wrapping_row_starts_a_new_line_when_the_next_child_does_not_fit() {
        let mut row = root_col(50.0, 100.0);
        row.direction = Direction::Row;
        row.flow_wrap = true;
        row.gap = 2.0;
        row.cross_gap = 3.0;
        let kids: Vec<Node> = (0..5).map(|_| fixed(Some(0), 20.0, 10.0)).collect();
        let mut nodes = vec![row];
        nodes.extend(kids);
        let mut t = Tree { nodes };
        layout(&mut t, [100.0, 100.0]);
        let r = rects(&t);
        // 50 wide: two 20s and a 2 gap make 42; a third would need 64.
        assert_eq!(r[1][..2], [0.0, 0.0]);
        assert_eq!(r[2][..2], [22.0, 0.0]);
        assert_eq!(r[3][..2], [0.0, 13.0]);
        assert_eq!(r[5][..2], [0.0, 26.0]);
    }

    #[test]
    fn an_auto_height_wrapping_row_grows_to_hold_its_lines() {
        let mut row = node(None);
        row.width = Size::Fixed(50.0);
        row.direction = Direction::Row;
        row.flow_wrap = true;
        let mut nodes = vec![row];
        nodes.extend((0..4).map(|_| fixed(Some(0), 20.0, 10.0)));
        let mut t = Tree { nodes };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(rects(&t)[0][3], 20.0, "two lines of two");
    }

    fn grid_node(cols: &str, rows: &str, w: f32, h: Option<f32>) -> Node {
        let mut g = node(None);
        g.width = Size::Fixed(w);
        if let Some(h) = h {
            g.height = Size::Fixed(h);
        }
        g.grid = Some(GridNode {
            cols: parse_tracks(cols),
            rows: parse_tracks(rows),
            col_gap: 2.0,
            row_gap: 3.0,
        });
        g
    }

    #[test]
    fn a_grid_sizes_fixed_auto_and_fractional_tracks() {
        // 100 wide: a fixed 20, an auto (its widest cell, 30), then 1fr and
        // 3fr share what is left: 100 - 20 - 30 - 6 gaps = 44.
        let mut nodes = vec![grid_node("20 auto 1fr 3fr", "", 100.0, None)];
        for w in [10.0, 30.0, 5.0, 5.0, 10.0, 12.0, 5.0, 5.0] {
            nodes.push(fixed(Some(0), w, 8.0));
        }
        let mut t = Tree { nodes };
        layout(&mut t, [200.0, 200.0]);
        let r = rects(&t);
        let xs: Vec<f32> = r[1..5].iter().map(|r| r[0]).collect();
        assert_eq!(
            xs,
            vec![0.0, 22.0, 54.0, 67.0],
            "fr columns are 11 and 33 wide"
        );
        // The second row starts below the first plus the row gap.
        assert_eq!(r[5][..2], [0.0, 11.0]);
        // Rows are as tall as their cells.
        assert_eq!(r[0][3], 8.0 + 3.0 + 8.0);
    }

    #[test]
    fn grid_children_span_tracks_and_may_be_placed_by_hand() {
        let mut nodes = vec![grid_node("30 30 30", "10 10", 100.0, Some(30.0))];
        let mut wide = node(Some(0));
        wide.width = Size::Fill(1.0);
        wide.height = Size::Fill(1.0);
        wide.cell = Some(CellNode {
            col: 1,
            row: 1,
            col_span: 2,
            row_span: 1,
        });
        let mut placed = fixed(Some(0), 5.0, 5.0);
        placed.cell = Some(CellNode {
            col: 3,
            row: 2,
            col_span: 1,
            row_span: 1,
        });
        let auto = fixed(Some(0), 5.0, 5.0);
        nodes.extend([wide, placed, auto]);
        let mut t = Tree { nodes };
        layout(&mut t, [200.0, 200.0]);
        let r = rects(&t);
        assert_eq!(
            r[1],
            [0.0, 0.0, 62.0, 10.0],
            "two columns and the gap between"
        );
        assert_eq!(r[2][..2], [64.0, 13.0]);
        // The auto child fills the first free slot after the spanning one.
        assert_eq!(r[3][..2], [64.0, 0.0]);
    }

    #[test]
    fn order_keys_put_siblings_in_a_new_order_and_equal_keys_keep_tree_order() {
        let mut nodes = vec![Node {
            width: Size::Fixed(60.0),
            height: Size::Fixed(60.0),
            ..node(None)
        }];
        for k in 0..3 {
            nodes.push(Node {
                id: 10 + k,
                ..fixed(Some(0), 60.0, 10.0)
            });
        }
        let mut t = Tree { nodes };
        layout(&mut t, [100.0, 100.0]);
        let ys = |t: &Tree| (1..4).map(|k| t.nodes[k].rect.y).collect::<Vec<_>>();
        assert_eq!(ys(&t), [0.0, 10.0, 20.0]);
        t.nodes[1].order = 5; // the first goes last
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(ys(&t), [20.0, 0.0, 10.0]);
        t.nodes[3].order = 5; // ties keep tree order: second, then first? no: 1 then 3
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(ys(&t), [10.0, 0.0, 20.0]);
    }

    /// A 50x30 scroll column of five 50x10 rows, the first two sticky.
    fn sticky_list(offset: f32) -> Tree {
        let mut nodes = vec![Node {
            width: Size::Fixed(50.0),
            height: Size::Fixed(30.0),
            scroll: true,
            scroll_offset: offset,
            ..node(None)
        }];
        for k in 0..5 {
            let mut n = fixed(Some(0), 50.0, 10.0);
            n.id = 10 + k;
            nodes.push(n);
        }
        nodes[1].sticky = Some(0.0);
        let mut t = Tree { nodes };
        layout(&mut t, [100.0, 100.0]);
        t
    }

    #[test]
    fn a_sticky_row_stays_at_the_top_of_the_view_until_the_content_ends() {
        // Not scrolled: everything is where it flows.
        let t = sticky_list(0.0);
        assert_eq!(t.nodes[1].rect.y, 0.0);
        // Scrolled 15: the header would be at -15; it is held at the top, and
        // the row under it still scrolls.
        let t = sticky_list(15.0);
        assert_eq!(t.nodes[1].rect.y, 0.0, "held at the view's top");
        assert_eq!(t.nodes[2].rect.y, -5.0, "the others move on");
        // Content is 50 in a 30 view: the most it scrolls is 20; the header
        // never goes below the end of the content.
        let t = sticky_list(20.0);
        assert_eq!(t.nodes[1].rect.y, 0.0);
        assert!(t.nodes[1].rect.y + t.nodes[1].rect.h <= 30.0);
        // A second sticky row pushes the first one up as it arrives.
        let mut t = sticky_list(0.0);
        t.nodes[3].sticky = Some(0.0);
        t.nodes[0].scroll_offset = 18.0;
        layout(&mut t, [100.0, 100.0]);
        // Row 3 flows to y = 20 - 18 = 2, not yet at the top. Row 1 is held
        // at the top but stays above row 3: it is pushed up to 2 - 10.
        assert_eq!(t.nodes[3].rect.y, 2.0);
        assert_eq!(t.nodes[1].rect.y, -8.0, "pushed up by the next sticky row");
        // Scrolled further, row 3 reaches the top and takes over.
        t.nodes[0].scroll_offset = 20.0;
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[3].rect.y, 0.0);
        assert!(t.nodes[1].rect.y <= -10.0);
    }

    #[test]
    fn a_container_can_scroll_across_its_flow_too() {
        let mut nodes = vec![Node {
            width: Size::Fixed(40.0),
            height: Size::Fixed(30.0),
            scroll: true,
            scroll_cross: true,
            scroll_offset_cross: 25.0,
            ..node(None)
        }];
        // Three 100-wide, 10-high rows: 100 wide against a 40 view.
        for _ in 0..3 {
            nodes.push(fixed(Some(0), 100.0, 10.0));
        }
        let mut t = Tree { nodes };
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].content_cross, 100.0);
        assert_eq!(t.nodes[0].scroll_offset_cross, 25.0);
        assert_eq!(t.nodes[1].rect.x, -25.0);
        assert_eq!(t.nodes[1].rect.y, 0.0, "the other axis is untouched");
        assert_eq!(t.nodes[1].clip.map(|c| c.w), Some(40.0));
        // Clamped to what is left: 100 - 40.
        t.nodes[0].scroll_offset_cross = 999.0;
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].scroll_offset_cross, 60.0);
        t.nodes[0].scroll_offset_cross = -4.0;
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[1].rect.x, 0.0);
        // A row-flow container scrolls across vertically.
        let mut nodes = vec![Node {
            width: Size::Fixed(40.0),
            height: Size::Fixed(30.0),
            direction: Direction::Row,
            scroll: true,
            scroll_cross: true,
            scroll_offset_cross: 10.0,
            ..node(None)
        }];
        nodes.push(fixed(Some(0), 20.0, 80.0));
        let mut t = Tree { nodes };
        layout(&mut t, [200.0, 200.0]);
        assert_eq!(t.nodes[0].content_cross, 80.0);
        assert_eq!(t.nodes[1].rect.y, -10.0);
    }

    #[test]
    fn reveal_shows_a_fraction_of_an_auto_height_and_cuts_the_rest() {
        let mut nodes = vec![node(None)];
        nodes.push(Node {
            direction: Direction::Column,
            ..node(Some(0))
        });
        for _ in 0..4 {
            nodes.push(fixed(Some(1), 40.0, 10.0));
        }
        nodes.push(fixed(Some(0), 40.0, 5.0)); // a sibling below the body
        let mut t = Tree { nodes };
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[1].rect.h, 40.0);
        assert_eq!(t.nodes[6].rect.y, 40.0);
        t.nodes[1].reveal = 0.25;
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[1].rect.h, 10.0, "a quarter of 40");
        assert_eq!(t.nodes[6].rect.y, 10.0, "the sibling moved up with it");
        let clip = t.nodes[4].clip.expect("the rest is clipped");
        assert_eq!((clip.y, clip.h), (0.0, 10.0));
        t.nodes[1].reveal = 0.0;
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[6].rect.y, 0.0);
        t.nodes[1].reveal = 7.0; // out of range counts as fully shown
        layout(&mut t, [100.0, 100.0]);
        assert_eq!(t.nodes[1].rect.h, 40.0);
    }
}
