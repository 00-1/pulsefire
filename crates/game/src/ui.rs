//! Flat world-space panels built from boxes: layout, pointer hit tests and
//! quad output. Panel space is metres, x right, y up, z towards the player,
//! origin at the panel centre.

use crate::font;
use crate::icon::{self, Icon};
use pulsefire_core::geom::{v3, Ray, Vec3};

mod tone;

/// One box to draw with the shared unit-cube mesh. `rot` is an (x, y, z, w)
/// quaternion; `colour` alpha is the emissive amount (Instance convention).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub pos: [f32; 3],
    pub size: [f32; 3],
    pub rot: [f32; 4],
    pub colour: [f32; 4],
}

/// Where a panel sits: centre and the yaw of its normal (0 = facing +z,
/// i.e. a panel in front of a player looking down -z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelPose {
    pub centre: Vec3,
    pub yaw: f32,
}

impl PanelPose {
    /// A panel `dist` metres along the player's view yaw, `drop` metres
    /// below eye height.
    pub fn in_front(head: Vec3, yaw: f32, dist: f32, drop: f32) -> PanelPose {
        let fwd = v3(-yaw.sin(), 0.0, -yaw.cos());
        PanelPose { centre: v3(head.x + fwd.x * dist, head.y - drop, head.z + fwd.z * dist), yaw }
    }
    fn rotate(&self, p: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        v3(p.x * c + p.z * s, p.y, -p.x * s + p.z * c)
    }
    fn unrotate(&self, p: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        v3(p.x * c - p.z * s, p.y, p.x * s + p.z * c)
    }
    pub fn to_world(&self, local: Vec3) -> Vec3 {
        self.centre + self.rotate(local)
    }
    pub fn quat(&self) -> [f32; 4] {
        let h = self.yaw * 0.5;
        [0.0, h.sin(), 0.0, h.cos()]
    }
    /// Where a ray meets the panel plane from the front, in panel space,
    /// with the distance along the (normalised) ray.
    pub fn hit(&self, ray: Ray) -> Option<(f32, f32, f32)> {
        let o = self.unrotate(ray.origin - self.centre);
        let d = self.unrotate(ray.dir.norm());
        if d.z >= -1e-4 || o.z <= 0.0 {
            return None;
        }
        let t = -o.z / d.z;
        Some((o.x + d.x * t, o.y + d.y * t, t))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub hw: f32,
    pub hh: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, hw: w * 0.5, hh: h * 0.5 }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        (x - self.x).abs() <= self.hw && (y - self.y).abs() <= self.hh
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label<T = String> {
    /// A layout owns its text; one made for a single frame borrows it, as
    /// drawing must not allocate.
    pub text: T,
    /// Anchor point (top edge of the text), panel space.
    pub x: f32,
    pub y: f32,
    /// Pixel size in metres.
    pub px: f32,
    pub align: Align,
    pub colour: [f32; 3],
    /// Extra scale about the anchor (animations).
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonLook {
    Normal,
    /// Chip that is currently chosen (difficulty, toggles).
    Selected,
    /// Primary call to action.
    Primary,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button<A> {
    pub act: A,
    pub rect: Rect,
    pub text: String,
    pub enabled: bool,
    /// Can be inspected with the stick even while locked.
    pub previewable: bool,
    pub look: ButtonLook,
    pub accent: [f32; 3],
    /// Drawn left of the text (alone when the text is empty).
    pub icon: Option<Icon>,
    /// Menu stack row: icon and text start at fixed columns, so a column of
    /// buttons lines up. Otherwise the pair is centred.
    pub row: bool,
    /// Small text whatever the height: chips in one line share a size.
    pub small: bool,
}

/// A free-standing icon (top-left corner, panel space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconMark {
    pub icon: Icon,
    pub x: f32,
    pub y: f32,
    pub px: f32,
    pub colour: [f32; 3],
}

/// Where a button's icon and text go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Content {
    /// Icon left edge and pixel size; None when there is none or the text
    /// leaves no room for it.
    pub icon: Option<(f32, f32)>,
    /// Text left edge and pixel size.
    pub text: (f32, f32),
}

/// Clear space kept each side of a button's content.
const PAD: f32 = 0.006;
/// Icon pixel size cap: icons never outgrow body text by much.
const ICON_MAX_PX: f32 = 0.0098;
const ROW_ICON_X: f32 = 0.032;
const ROW_TEXT_X: f32 = 0.15;

impl<A> Button<A> {
    /// Text at its usual size beside the icon; else small text; else no icon.
    pub fn content(&self) -> Content {
        let r = self.rect;
        let px = if self.small { SMALL_PX } else { button_px(r) };
        let n = font::text_width(&self.text) as f32;
        let side = icon::SIZE as f32;
        let left = r.x - r.hw;
        if self.icon.is_some() {
            // Roomy gap first; a tight one before losing the icon.
            for (px, gap) in [(px, 4.0), (SMALL_PX, 4.0), (SMALL_PX, 2.0)] {
                let ipx = px.min(ICON_MAX_PX);
                if self.row {
                    if ROW_TEXT_X + n * px + PAD <= 2.0 * r.hw {
                        return Content { icon: Some((left + ROW_ICON_X, ipx)), text: (left + ROW_TEXT_X, px) };
                    }
                    continue;
                }
                let gap = if n > 0.0 { gap * ipx } else { 0.0 };
                let w = side * ipx + gap + n * px;
                if w + 2.0 * PAD <= 2.0 * r.hw {
                    let x0 = r.x - w * 0.5;
                    return Content { icon: Some((x0, ipx)), text: (x0 + side * ipx + gap, px) };
                }
            }
        }
        Content { icon: None, text: (r.x - n * px * 0.5, px) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout<A> {
    pub w: f32,
    pub h: f32,
    pub labels: Vec<Label>,
    pub buttons: Vec<Button<A>>,
    /// Decorative filled rects (bars, swatches): rect, colour, emissive.
    pub fills: Vec<(Rect, [f32; 3], f32)>,
    pub icons: Vec<IconMark>,
}

pub const BODY_PX: f32 = 0.0085;
pub const SMALL_PX: f32 = 0.0065;
pub const HEAD_PX: f32 = 0.013;
pub const TITLE_PX: f32 = 0.024;

pub const TEXT: [f32; 3] = [0.92, 0.95, 1.0];
pub const DIM: [f32; 3] = [0.45, 0.52, 0.62];
pub const ACCENT: [f32; 3] = [0.25, 0.90, 1.0];
pub const WARN: [f32; 3] = [1.0, 0.45, 0.35];
pub const GOLD: [f32; 3] = [1.0, 0.82, 0.30];

impl<A: Copy + PartialEq> Layout<A> {
    pub fn new(w: f32, h: f32) -> Self {
        Layout { w, h, labels: Vec::new(), buttons: Vec::new(), fills: Vec::new(), icons: Vec::new() }
    }
    pub fn label(&mut self, text: impl Into<String>, x: f32, y: f32, px: f32, align: Align, colour: [f32; 3]) {
        self.labels.push(Label { text: text.into(), x, y, px, align, colour, scale: 1.0 });
    }
    pub fn button(&mut self, act: A, rect: Rect, text: impl Into<String>, enabled: bool, look: ButtonLook) {
        self.buttons.push(Button { act, rect, text: text.into(), enabled, previewable: false, look, accent: ACCENT, icon: None, row: false, small: false });
    }
    /// A button led by an icon.
    pub fn icon_button(&mut self, act: A, rect: Rect, icon: Icon, text: impl Into<String>, enabled: bool, look: ButtonLook) {
        self.button(act, rect, text, enabled, look);
        self.buttons.last_mut().expect("just pushed").icon = Some(icon);
    }
    /// One row of a menu stack (see `Button::row`).
    pub fn row_button(&mut self, act: A, rect: Rect, icon: Icon, text: impl Into<String>, enabled: bool, look: ButtonLook) {
        self.icon_button(act, rect, icon, text, enabled, look);
        self.buttons.last_mut().expect("just pushed").row = true;
    }
    /// A chip: icon and small text, so a line of chips matches.
    pub fn chip(&mut self, act: A, rect: Rect, icon: Icon, text: impl Into<String>, enabled: bool, look: ButtonLook) {
        self.icon_button(act, rect, icon, text, enabled, look);
        self.buttons.last_mut().expect("just pushed").small = true;
    }
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, px: f32, colour: [f32; 3]) {
        self.icons.push(IconMark { icon, x, y, px, colour });
    }
    pub fn fill(&mut self, rect: Rect, colour: [f32; 3], emissive: f32) {
        self.fills.push((rect, colour, emissive));
    }
    /// Topmost enabled-or-not button under a panel-space point.
    pub fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        if x.abs() > self.w * 0.5 || y.abs() > self.h * 0.5 {
            return None;
        }
        self.buttons.iter().rposition(|b| b.rect.contains(x, y))
    }
    pub fn find(&self, act: A) -> Option<usize> {
        self.buttons.iter().position(|b| b.act == act)
    }
    /// Focus navigation: nearest focusable button in a direction, within
    /// 75 degrees of it (`STICK_CONE_TAN`). A button further off to the side is not that way:
    /// a left push from a bottom corner used to climb to a song arrow at the
    /// top of the panel.
    pub fn neighbour(&self, from: usize, dx: f32, dy: f32) -> Option<usize> {
        let a = self.buttons.get(from)?.rect;
        self.buttons
            .iter()
            .enumerate()
            .filter(|(i, b)| *i != from && (b.enabled || b.previewable))
            .filter_map(|(i, b)| {
                let (ox, oy) = (b.rect.x - a.x, b.rect.y - a.y);
                let along = ox * dx + oy * dy;
                let across = (ox * dy - oy * dx).abs();
                (along > 0.005 && across <= along * STICK_CONE_TAN).then_some((along + 2.5 * across, i))
            })
            .min_by(|p, q| p.0.total_cmp(&q.0))
            .map(|(_, i)| i)
    }
}

/// The stick moves focus at most 75 degrees off the way it is pushed
/// (tan 75 = 3.73). Up from a song arrow to RECORDS, above and to one side,
/// is 73 degrees; the side jumps it stops are 80 and more.
const STICK_CONE_TAN: f32 = 3.73;

/// Text size for a button: large buttons get heading text, slim rows small.
pub fn button_px(r: Rect) -> f32 {
    if r.hh > 0.05 {
        HEAD_PX
    } else if r.hh >= 0.035 {
        BODY_PX
    } else {
        SMALL_PX
    }
}

/// Per-button visual state supplied by the caller.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonState {
    pub hovered: bool,
    pub focused: bool,
    /// 1 right after a press, decaying to 0.
    pub flash: f32,
}

const Z_PANEL: f32 = 0.0;
const Z_FILL: f32 = 0.008;
const Z_TEXT: f32 = 0.016;
const DEPTH: f32 = 0.004;

/// Quads at least this deep are blocks whose sides show; thinner ones are
/// pixels and only their front is drawn.
pub const SOLID_DEPTH: f32 = 0.012;
/// How far a pointed-at button stands out. A press pushes it back in. Its
/// front stays behind `Z_TEXT`, so a label is never swallowed.
pub const HOVER_LIFT: f32 = 0.006;
/// Front of a button at rest: just over the fills.
const BUTTON_FRONT: f32 = 0.0105;
/// One voxel off each corner of a button, and its lit and shaded edges.
const BUTTON_EDGE: f32 = 0.008;
/// Side of the stone blocks around a panel.
const BLOCK: f32 = 0.03;
/// Side of the faint patches on a panel's face.
const PATCH: f32 = 0.1;
const FACE: [f32; 3] = [0.015, 0.02, 0.04];

/// A fixed random number in 0..1 per cell, so a panel looks the same in
/// every frame.
fn grain(x: i32, y: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// A box given by its front face.
fn block(pose: &PanelPose, r: Rect, front: f32, depth: f32, colour: [f32; 3], emissive: f32) -> Quad {
    rect_quad(pose, r, front - depth * 0.5, depth, colour, emissive)
}

/// Stone and crystals of a panel's rim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub stone: [f32; 3],
    pub crystal: [f32; 3],
}

impl Default for Rim {
    fn default() -> Rim {
        Rim { stone: [0.10, 0.13, 0.20], crystal: ACCENT }
    }
}

impl Rim {
    /// Quarried where the song plays: the arena's colours, greyed and about
    /// as dark as the plain stone, so that the panel stays calm.
    pub fn of(base: [f32; 3], accent: [f32; 3]) -> Rim {
        let plain = Rim::default().stone;
        Rim { stone: [0, 1, 2].map(|i| 0.4 * plain[i] + 0.22 * base[i]), crystal: accent }
    }
}

/// The panel itself: a dark face in dithered tone steps (see `tone`), in a
/// rim of uneven stone blocks with a few glowing crystals. The rim lies outside `w` x `h`,
/// so it never covers content; the bottom is one even row because the play
/// HUD is right under the pause panel.
fn slab(pose: &PanelPose, w: f32, h: f32, rim: &Rim, out: &mut Vec<Quad>) {
    out.push(rect_quad(pose, Rect::new(0.0, 0.0, w, h), Z_PANEL, 0.01, FACE, 0.6));
    let cells = |len: f32, side: f32| ((len / side).round() as i32).max(1);
    let (nx, ny) = (cells(w, PATCH), cells(h, PATCH));
    let (cw, ch) = (w / nx as f32, h / ny as f32);
    let tones = tone::ramp(FACE, rim.stone);
    for y in 0..ny {
        for x in 0..nx {
            let step = tone::step(x, y, nx, ny);
            if step == tone::BASE {
                continue;
            }
            let r = Rect::new((x as f32 + 0.5) * cw - w * 0.5, (y as f32 + 0.5) * ch - h * 0.5, cw, ch);
            out.push(rect_quad(pose, r, 0.004, DEPTH, tones[step], 0.6));
        }
    }
    let (nx, ny) = (cells(w, BLOCK), cells(h, BLOCK));
    let (bw, bh) = (w / nx as f32, h / ny as f32);
    let mut stone = |x: i32, y: i32| {
        let r = Rect::new((x as f32 + 0.5) * bw - w * 0.5, (y as f32 + 0.5) * bh - h * 0.5, bw, bh);
        let front = 0.008 + 0.024 * grain(x, y, 2);
        if grain(x, y, 3) > 0.94 {
            out.push(block(pose, r, front + 0.008, 0.05, scale3(rim.crystal, 0.7), 0.9));
        } else {
            out.push(block(pose, r, front, 0.05, scale3(rim.stone, 0.6 + 0.8 * grain(x, y, 4)), 0.35));
        }
    };
    for x in -1..=nx {
        stone(x, -1);
        stone(x, ny);
        // A broken skyline on top.
        if grain(x, 0, 5) > 0.66 {
            stone(x, ny + 1);
        }
    }
    for y in 0..ny {
        for (x, beyond) in [(-1, -2), (nx, nx + 1)] {
            stone(x, y);
            if grain(x, y, 5) > 0.82 {
                stone(beyond, y);
            }
        }
    }
}

/// Short text that changes while it is shown, on the stack. What does not fit
/// is left out.
#[derive(Default)]
pub struct ShortText {
    buf: [u8; 32],
    len: usize,
}

impl std::fmt::Write for ShortText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for c in s.chars() {
            let end = self.len + c.len_utf8();
            let Some(room) = self.buf.get_mut(self.len..end) else { return Err(std::fmt::Error) };
            c.encode_utf8(room);
            self.len = end;
        }
        Ok(())
    }
}

impl AsRef<str> for ShortText {
    fn as_ref(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or_default()
    }
}

/// Text at least this big (pixel size, metres) is built from blocks.
const BLOCK_TEXT_PX: f32 = 0.018;

/// Large text: a block per pixel, lit from above, each a little different.
pub fn block_text<T: AsRef<str>>(pose: &PanelPose, l: &Label<T>, out: &mut Vec<Quad>) {
    let px = l.px * l.scale;
    let w = font::text_width(l.text.as_ref()) as f32 * px;
    let x0 = match l.align {
        Align::Left => l.x,
        Align::Centre => l.x - w * 0.5,
        Align::Right => l.x - w,
    };
    font::for_each_run(l.text.as_ref(), |x, y, len| {
        for x in x as i32..(x + len) as i32 {
            let y = y as i32;
            let r = Rect::new(x0 + (x as f32 + 0.5) * px, l.y - (y as f32 + 0.5) * px, px, px);
            let g = grain(x, y, 6);
            let c = scale3(l.colour, 1.1 - 0.07 * y as f32 + 0.12 * (g - 0.5));
            out.push(block(pose, r, Z_TEXT + DEPTH * 0.5 + 0.25 * px * g, px.max(SOLID_DEPTH), c, 0.85));
        }
    });
}

pub fn text_quads<T: AsRef<str>>(pose: &PanelPose, l: &Label<T>, z: f32, out: &mut Vec<Quad>) {
    let px = l.px * l.scale;
    let w = font::text_width(l.text.as_ref()) as f32 * px;
    let x0 = match l.align {
        Align::Left => l.x,
        Align::Centre => l.x - w * 0.5,
        Align::Right => l.x - w,
    };
    let q = pose.quat();
    let c = [l.colour[0], l.colour[1], l.colour[2], 1.0];
    font::for_each_run(l.text.as_ref(), |x, y, len| {
        let cx = x0 + (x as f32 + len as f32 * 0.5) * px;
        let cy = l.y - (y as f32 + 0.5) * px;
        let p = pose.to_world(v3(cx, cy, z));
        out.push(Quad { pos: [p.x, p.y, p.z], size: [len as f32 * px, px, DEPTH], rot: q, colour: c });
    });
}

fn icon_quads(pose: &PanelPose, m: &IconMark, z: f32, out: &mut Vec<Quad>) {
    let q = pose.quat();
    icon::for_each_run(m.icon, |x, y, len| {
        let p = pose.to_world(v3(m.x + (x as f32 + len as f32 * 0.5) * m.px, m.y - (y as f32 + 0.5) * m.px, z));
        out.push(Quad { pos: [p.x, p.y, p.z], size: [len as f32 * m.px, m.px, DEPTH], rot: q, colour: [m.colour[0], m.colour[1], m.colour[2], 1.0] });
    });
}

fn rect_quad(pose: &PanelPose, r: Rect, z: f32, depth: f32, colour: [f32; 3], emissive: f32) -> Quad {
    let p = pose.to_world(v3(r.x, r.y, z));
    Quad { pos: [p.x, p.y, p.z], size: [r.hw * 2.0, r.hh * 2.0, depth], rot: pose.quat(), colour: [colour[0], colour[1], colour[2], emissive] }
}

fn scale3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Emits the whole panel. `state(i)` gives each button's visual state.
pub fn render<A: Copy + PartialEq>(
    pose: &PanelPose,
    l: &Layout<A>,
    rim: &Rim,
    calm: bool,
    state: impl Fn(usize) -> ButtonState,
    out: &mut Vec<Quad>,
) {
    slab(pose, l.w, l.h, rim, out);
    for (r, c, e) in &l.fills {
        out.push(fill_quad(pose, *r, *c, *e));
    }
    for (i, b) in l.buttons.iter().enumerate() {
        let s = state(i);
        let lit = b.enabled && (s.hovered || s.focused);
        let base = match (b.enabled, b.look) {
            (false, _) => [0.05, 0.05, 0.07],
            (true, ButtonLook::Selected) => scale3(b.accent, 0.45),
            (true, ButtonLook::Primary) => scale3(b.accent, 0.30),
            (true, ButtonLook::Normal) => [0.07, 0.09, 0.15],
        };
        // Reduce Motion leaves the face and lettering in place. A press
        // changes only the narrow top bevel, including on repeat.
        let k = if calm { 1.0 } else { (if lit { 1.6 } else { 1.0 }) + s.flash * 1.5 };
        let grow = if lit && !calm { 1.04 } else { 1.0 };
        let r = Rect { hw: b.rect.hw * grow, hh: b.rect.hh * grow, ..b.rect };
        let lift = if lit && !calm { HOVER_LIFT * (1.0 - s.flash) } else { 0.0 };
        let face = scale3(base, k);
        let e = BUTTON_EDGE.min(r.hh * 0.3);
        out.push(block(pose, Rect { hh: r.hh - e, ..r }, BUTTON_FRONT + lift, SOLID_DEPTH, face, 0.9));
        for (side, shade) in [(1.0, 1.5), (-1.0, 0.5)] {
            let lip = Rect { x: r.x, y: r.y + side * (r.hh - e * 0.5), hw: r.hw - e, hh: e * 0.5 };
            // Mark the preview on the existing rim. Locked rows stay dim and flat.
            let colour = if calm && b.enabled && side > 0.0 && s.flash > 0.0 {
                GOLD
            } else if b.previewable && side > 0.0 && s.hovered {
                if b.enabled { ACCENT } else { WARN }
            } else if b.previewable && side < 0.0 && s.focused {
                TEXT
            } else {
                scale3(face, shade)
            };
            out.push(block(pose, lip, BUTTON_FRONT + lift, SOLID_DEPTH, colour, 0.9));
        }
        let z_text = Z_TEXT + lift;
        if lit || b.look == ButtonLook::Selected {
            // Underline glow marks hover/focus and chosen chips.
            let ul = Rect::new(r.x, r.y - r.hh + 0.004, (r.hw - e) * 2.0, 0.006);
            let c = if b.previewable && s.focused { TEXT } else if lit { b.accent } else { scale3(b.accent, 0.7) };
            out.push(rect_quad(pose, ul, z_text, DEPTH, c, 1.0));
        }
        let colour = if !b.enabled {
            DIM
        } else if lit || b.look != ButtonLook::Normal {
            [1.0, 1.0, 1.0]
        } else {
            TEXT
        };
        let c = b.content();
        if let (Some(icon), Some((x, px))) = (b.icon, c.icon) {
            // Icons carry the accent so they lead; white once lit or chosen.
            let colour = if b.enabled && !lit && b.look == ButtonLook::Normal { b.accent } else { colour };
            icon_quads(pose, &IconMark { icon, x, y: b.rect.y + icon::SIZE as f32 * px * 0.5, px, colour }, z_text, out);
        }
        let (x, px) = c.text;
        let label = Label {
            text: b.text.as_str(),
            x,
            y: b.rect.y + font::HEIGHT as f32 * px * 0.5,
            px,
            align: Align::Left,
            colour,
            scale: 1.0,
        };
        text_quads(pose, &label, z_text, out);
    }
    for m in &l.icons {
        icon_quads(pose, m, Z_TEXT, out);
    }
    for lab in &l.labels {
        label_quads(pose, lab, out);
    }
}

/// One of a panel's fills, drawn by itself.
pub fn fill_quad(pose: &PanelPose, rect: Rect, colour: [f32; 3], emissive: f32) -> Quad {
    rect_quad(pose, rect, Z_FILL, DEPTH, colour, emissive)
}

/// One label as a panel shows it: large ones are built from blocks.
pub fn label_quads<T: AsRef<str>>(pose: &PanelPose, lab: &Label<T>, out: &mut Vec<Quad>) {
    if lab.px * lab.scale >= BLOCK_TEXT_PX {
        block_text(pose, lab, out);
    } else {
        text_quads(pose, lab, Z_TEXT, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_keeps_what_fits() {
        use std::fmt::Write as _;
        let mut t = ShortText::default();
        write!(t, "{} / {}   TAPS {}", 24, 24, 24).unwrap();
        assert_eq!(t.as_ref(), "24 / 24   TAPS 24");
        assert!(write!(t, "{}é", "x".repeat(14)).is_err(), "two bytes do not fit in one");
        assert_eq!(t.as_ref().len(), 31);
    }

    #[test]
    fn ray_hits_panel_in_front_at_the_expected_point() {
        let head = v3(0.0, 1.6, 0.0);
        for yaw in [0.0f32, 0.7, -2.0, 3.1] {
            let pose = PanelPose::in_front(head, yaw, 2.5, 0.2);
            let target = pose.to_world(v3(0.3, -0.1, 0.0));
            let (x, y, t) = pose.hit(Ray { origin: head, dir: target - head }).expect("hit");
            assert!((x - 0.3).abs() < 1e-4 && (y + 0.1).abs() < 1e-4, "yaw {yaw}: {x} {y}");
            assert!((t - (target - head).len()).abs() < 1e-3);
            // Pointing away misses.
            assert!(pose.hit(Ray { origin: head, dir: head - target }).is_none());
        }
    }

    #[test]
    fn quat_matches_rotation() {
        let pose = PanelPose { centre: Vec3::ZERO, yaw: 0.9 };
        let [x, y, z, w] = pose.quat();
        // Rotate +x by the quaternion: v' = v + 2w(q x v) + 2 q x (q x v).
        let q = v3(x, y, z);
        let v = v3(1.0, 0.0, 0.0);
        let t = q.cross(v) * 2.0;
        let r = v + t * w + q.cross(t);
        let e = pose.to_world(v);
        assert!((r - e).len() < 1e-5, "{r:?} vs {e:?}");
    }

    #[test]
    fn neighbour_navigation_prefers_aligned_buttons() {
        let mut l: Layout<u8> = Layout::new(1.6, 1.0);
        l.button(0, Rect::new(0.0, 0.2, 0.3, 0.08), "A", true, ButtonLook::Normal);
        l.button(1, Rect::new(0.0, 0.0, 0.3, 0.08), "B", true, ButtonLook::Normal);
        l.button(2, Rect::new(0.5, 0.05, 0.3, 0.08), "C", true, ButtonLook::Normal);
        l.button(3, Rect::new(0.0, -0.2, 0.3, 0.08), "D", false, ButtonLook::Normal);
        assert_eq!(l.neighbour(0, 0.0, -1.0), Some(1));
        assert_eq!(l.neighbour(1, 0.0, -1.0), None, "disabled skipped");
        assert_eq!(l.neighbour(1, 1.0, 0.0), Some(2));
        assert_eq!(l.button_at(0.1, 0.01), Some(1));
        assert_eq!(l.button_at(5.0, 0.0), None);
    }

    #[test]
    fn calm_buttons_keep_focus_visible_and_confine_presses_to_the_bevel() {
        let pose = PanelPose { centre: Vec3::ZERO, yaw: 0.0 };
        let mut l = Layout::new(1.0, 0.6);
        l.button(0, Rect::new(0.0, 0.0, 0.4, 0.1), "GO", true, ButtonLook::Primary);
        let draw = |hovered, focused, flash| {
            let mut out = Vec::new();
            render(&pose, &l, &Rim::default(), true, |_| ButtonState { hovered, focused, flash }, &mut out);
            out
        };
        let idle = draw(false, false, 0.0);
        let focus = draw(false, true, 0.0);
        assert_eq!(focus, draw(true, false, 0.0));
        assert_eq!(focus.len(), idle.len() + 1); // underline
        let body = |v: &[Quad]| *v.iter().find(|q| q.size[0] == 0.4 && q.size[2] == SOLID_DEPTH).unwrap();
        assert_eq!(body(&idle), body(&focus));
        let pressed = draw(true, false, 1.0);
        assert_eq!(focus.len(), pressed.len());
        let mut changes = focus.iter().zip(&pressed).filter(|(a, b)| a != b);
        let (a, b) = changes.next().unwrap();
        assert_eq!((a.pos, a.size), (b.pos, b.size));
        assert!(b.size[1] <= BUTTON_EDGE && changes.next().is_none());
    }

    #[test]
    fn a_button_stands_out_under_the_pointer_and_sinks_when_pressed() {
        let pose = PanelPose { centre: Vec3::ZERO, yaw: 0.0 };
        let mut l: Layout<u8> = Layout::new(1.0, 0.6);
        l.button(0, Rect::new(0.0, 0.0, 0.4, 0.1), "GO", true, ButtonLook::Normal);
        let front = |hovered: bool, flash: f32| {
            let mut out = Vec::new();
            render(&pose, &l, &Rim::default(), false, |_| ButtonState { hovered, focused: false, flash }, &mut out);
            let text = out.last().unwrap();
            let body = out.iter().filter(|q| q.size[2] == SOLID_DEPTH && q.size[0] > 0.39).map(|q| q.pos[2] + q.size[2] * 0.5).next().unwrap();
            assert!(text.pos[2] + text.size[2] * 0.5 > body, "text in front of its button");
            assert!(body < Z_TEXT + DEPTH * 0.5, "a button never covers a label");
            body
        };
        assert!(front(true, 0.0) > front(true, 0.5) && front(true, 0.5) > front(true, 1.0));
        assert_eq!(front(true, 1.0), front(false, 0.0));
    }

    #[test]
    fn the_stone_rim_leaves_the_panel_free_and_is_low_at_the_bottom() {
        let pose = PanelPose { centre: Vec3::ZERO, yaw: 0.0 };
        let (w, h) = (1.4, 0.95);
        let mut out = Vec::new();
        slab(&pose, w, h, &Rim::default(), &mut out);
        let rim: Vec<&Quad> = out.iter().filter(|q| q.size[2] >= SOLID_DEPTH).collect();
        assert!((100..250).contains(&rim.len()), "{}", rim.len());
        for q in rim {
            let (x, y) = (q.pos[0].abs() - q.size[0] * 0.5, q.pos[1].abs() - q.size[1] * 0.5);
            assert!(x > w * 0.5 - 1e-4 || y > h * 0.5 - 1e-4, "a block over the content at {:?}", q.pos);
            assert!(q.pos[1] - q.size[1] * 0.5 > -h * 0.5 - 1.1 * BLOCK);
        }
    }

    #[test]
    fn button_content_shrinks_then_drops_the_icon_and_rows_line_up() {
        let mut l: Layout<u8> = Layout::new(1.6, 1.0);
        for (w, text) in [(0.6, "REPLAY"), (0.32, "REPLAY"), (0.26, "REPLAY"), (0.12, "")] {
            l.icon_button(0, Rect::new(0.1, 0.0, w, 0.1), Icon::Replay, text, true, ButtonLook::Normal);
        }
        let c: Vec<Content> = l.buttons.iter().map(Button::content).collect();
        assert!(c[0].icon.is_some() && c[0].text.1 == BODY_PX);
        assert!(c[1].icon.is_some() && c[1].text.1 == SMALL_PX, "small text keeps the icon");
        assert_eq!(c[2].icon, None, "no room: the word wins");
        let (x, px) = c[3].icon.unwrap();
        assert!((x + 4.5 * px - 0.1).abs() < 1e-5, "icon alone is centred");
        let mut l: Layout<u8> = Layout::new(1.6, 1.0);
        for text in ["PLAY", "CALIBRATE"] {
            l.row_button(0, Rect::new(0.0, 0.0, 0.62, 0.09), Icon::Play, text, true, ButtonLook::Normal);
        }
        assert_eq!(l.buttons[0].content().icon.unwrap().0, l.buttons[1].content().icon.unwrap().0);
        assert_eq!(l.buttons[0].content().text.0, l.buttons[1].content().text.0);
    }
}
