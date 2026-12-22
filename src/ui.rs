//! Layout and interaction state for custom GPUI canvases. Workers only need a
//! cloneable wake handle. All window operations run on GPUI's foreground thread.
mod edit;
mod layout;
mod overlay;
mod widgets;
pub use edit::*;
#[cfg(test)]
pub use epaint::Rgba;
use epaint::mutex::{Mutex, RwLock};
pub use epaint::{
    self, ClippedShape, Color32, ColorImage, CornerRadius, FontFamily, FontId, Fonts, FontsView,
    Galley, Margin, Mesh, Pos2, Rect, Shadow, Shape, Stroke, StrokeKind, TextureHandle, TextureId,
    TextureManager, Vec2, ecolor, emath,
    emath::{Align, Align2, Rangef, lerp, remap_clamp},
    pos2,
    text::{FontData, FontDefinitions, TextFormat},
    textures,
    textures::TextureOptions,
    vec2,
};
pub use layout::*;
pub use overlay::*;
use std::{
    any::{Any, TypeId},
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
pub use widgets::*;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(u64);
impl Id {
    pub const NULL: Self = Self(0);
    pub fn unique(value: impl Hash) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut h);
        Self(h.finish())
    }
    pub fn with(self, value: impl Hash) -> Self {
        Self::unique((self, value))
    }
    pub fn value(self) -> u64 {
        self.0
    }
}
#[derive(Default)]
pub struct Data {
    values: HashMap<(Id, TypeId), (u64, Box<dyn Any + Send + Sync>)>,
    generation: u64,
}
impl Data {
    pub fn get_temp<T: Clone + 'static>(&self, id: Id) -> Option<T> {
        self.values
            .get(&(id, TypeId::of::<T>()))?
            .1
            .downcast_ref::<T>()
            .cloned()
    }
    pub fn insert_temp<T: Send + Sync + 'static>(&mut self, id: Id, value: T) {
        self.values
            .insert((id, TypeId::of::<T>()), (self.generation, Box::new(value)));
    }
    pub fn get_temp_mut_or_insert_with<T: Send + Sync + 'static>(
        &mut self,
        id: Id,
        f: impl FnOnce() -> T,
    ) -> &mut T {
        let item = self
            .values
            .entry((id, TypeId::of::<T>()))
            .or_insert_with(|| (self.generation, Box::new(f())));
        item.0 = self.generation;
        item.1.downcast_mut().unwrap()
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub command: bool,
    pub mac_cmd: bool,
}
impl Modifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
        command: false,
        mac_cmd: false,
    };
    pub const COMMAND: Self = Self {
        command: true,
        ..Self::NONE
    };
    pub const CTRL: Self = Self {
        ctrl: true,
        ..Self::NONE
    };
    pub const SHIFT: Self = Self {
        shift: true,
        ..Self::NONE
    };
    pub const ALT: Self = Self {
        alt: true,
        ..Self::NONE
    };
    pub fn is_none(self) -> bool {
        self == Self::NONE
    }
    pub fn matches_exact(self, other: Self) -> bool {
        self.matches(other)
    }
    pub fn matches(self, other: Self) -> bool {
        self.alt == other.alt
            && self.shift == other.shift
            && (if other.command {
                self.command
            } else if other.ctrl {
                self.ctrl
            } else {
                !self.command && !self.ctrl
            })
    }
}
impl std::ops::BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, b: Self) -> Self {
        Self {
            ctrl: self.ctrl || b.ctrl,
            shift: self.shift || b.shift,
            alt: self.alt || b.alt,
            command: self.command || b.command,
            mac_cmd: self.mac_cmd || b.mac_cmd,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    A,
    B,
    C,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    N,
    P,
    S,
    T,
    V,
    W,
    X,
    Y,
    Z,
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Home,
    End,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Comma,
    Quote,
    Slash,
    Questionmark,
    OpenBracket,
    CloseBracket,
    Backtick,
    D,
    M,
    O,
    Q,
    R,
    U,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Minus,
    Equals,
    Semicolon,
    Period,
    Backslash,
    PageUp,
    PageDown,
}
impl Key {
    pub fn name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::N => "N",
            Self::P => "P",
            Self::S => "S",
            Self::T => "T",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Enter => "Enter",
            Self::Escape => "Escape",
            Self::Tab => "Tab",
            Self::Space => "Space",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Home => "Home",
            Self::End => "End",
            Self::ArrowLeft => "ArrowLeft",
            Self::ArrowRight => "ArrowRight",
            Self::ArrowUp => "ArrowUp",
            Self::ArrowDown => "ArrowDown",
            Self::Comma => "Comma",
            Self::Quote => "Quote",
            Self::Slash => "Slash",
            Self::Questionmark => "Questionmark",
            Self::OpenBracket => "OpenBracket",
            Self::CloseBracket => "CloseBracket",
            Self::Backtick => "Backtick",
            Self::D => "D",
            Self::M => "M",
            Self::O => "O",
            Self::Q => "Q",
            Self::R => "R",
            Self::U => "U",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::Minus => "Minus",
            Self::Equals => "Equals",
            Self::Semicolon => "Semicolon",
            Self::Period => "Period",
            Self::Backslash => "Backslash",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "a" => Self::A,
            "b" => Self::B,
            "c" => Self::C,
            "e" => Self::E,
            "f" => Self::F,
            "g" => Self::G,
            "h" => Self::H,
            "i" => Self::I,
            "j" => Self::J,
            "k" => Self::K,
            "l" => Self::L,
            "n" => Self::N,
            "p" => Self::P,
            "s" => Self::S,
            "t" => Self::T,
            "v" => Self::V,
            "w" => Self::W,
            "x" => Self::X,
            "y" => Self::Y,
            "z" => Self::Z,
            "enter" | "return" => Self::Enter,
            "escape" => Self::Escape,
            "space" => Self::Space,
            "tab" => Self::Tab,
            "backspace" => Self::Backspace,
            "delete" => Self::Delete,
            "home" => Self::Home,
            "end" => Self::End,
            "left" | "arrowleft" => Self::ArrowLeft,
            "right" | "arrowright" => Self::ArrowRight,
            "up" | "arrowup" => Self::ArrowUp,
            "down" | "arrowdown" => Self::ArrowDown,
            "," | "comma" => Self::Comma,
            "'" | "quote" => Self::Quote,
            "/" | "slash" => Self::Slash,
            "?" | "questionmark" => Self::Questionmark,
            "[" | "openbracket" => Self::OpenBracket,
            "]" | "closebracket" => Self::CloseBracket,
            "`" | "backtick" => Self::Backtick,
            "d" => Self::D,
            "m" => Self::M,
            "o" => Self::O,
            "q" => Self::Q,
            "r" => Self::R,
            "u" => Self::U,
            "0" => Self::Num0,
            "1" => Self::Num1,
            "2" => Self::Num2,
            "3" => Self::Num3,
            "4" => Self::Num4,
            "5" => Self::Num5,
            "6" => Self::Num6,
            "7" => Self::Num7,
            "8" => Self::Num8,
            "9" => Self::Num9,
            "f1" => Self::F1,
            "f2" => Self::F2,
            "f3" => Self::F3,
            "f4" => Self::F4,
            "f5" => Self::F5,
            "f6" => Self::F6,
            "f7" => Self::F7,
            "f8" => Self::F8,
            "f9" => Self::F9,
            "f10" => Self::F10,
            "f11" => Self::F11,
            "f12" => Self::F12,
            "-" | "minus" => Self::Minus,
            "=" | "equals" => Self::Equals,
            ";" | "semicolon" => Self::Semicolon,
            "." | "period" => Self::Period,
            "\\" | "backslash" => Self::Backslash,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardShortcut {
    pub modifiers: Modifiers,
    pub logical_key: Key,
}
impl KeyboardShortcut {
    pub const fn new(modifiers: Modifiers, logical_key: Key) -> Self {
        Self {
            modifiers,
            logical_key,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Activate(Id),
    Key {
        key: Key,
        physical_key: Option<Key>,
        pressed: bool,
        repeat: bool,
        modifiers: Modifiers,
    },
    PointerMoved(Pos2),
    PointerButton {
        pos: Pos2,
        button: PointerButton,
        pressed: bool,
        modifiers: Modifiers,
    },
    Text(String),
    Paste(String),
    WindowFocused(bool),
    Scroll(Vec2),
}
#[derive(Default, Clone)]
pub struct RawInput {
    pub events: Vec<Event>,
    pub screen_rect: Option<Rect>,
    pub time: Option<f64>,
    pub focused: bool,
    pub maximized: bool,
    pub close: bool,
    pub double: bool,
    pub modifiers: Modifiers,
    pub scale: f32,
}
#[derive(Default, Clone)]
pub struct Pointer {
    pub pos: Option<Pos2>,
    pub start: Option<Pos2>,
    pub pressed: bool,
    pub released: bool,
    pub down: bool,
    pub dragging: bool,
    pub was_dragging: bool,
    pub drag_started: bool,
    pub right: bool,
    pub double: bool,
    pub movement: Vec2,
}
impl Pointer {
    pub fn delta(&self) -> Vec2 {
        self.movement
    }
    pub fn primary_pressed(&self) -> bool {
        self.pressed
    }
    pub fn primary_clicked(&self) -> bool {
        self.released
    }
}
#[derive(Default)]
pub struct Input {
    pub events: Vec<Event>,
    pub focused: bool,
    pub pointer: Pointer,
    pub time: f64,
    pub stable_dt: f32,
    pub modifiers: Modifiers,
    pub maximized: Option<bool>,
    pub close: bool,
    pub scroll: Vec2,
    keys: HashSet<Key>,
}
impl Input {
    pub fn key_pressed(&self, k: Key) -> bool {
        self.events
            .iter()
            .any(|e| matches!(e,Event::Key{key,pressed:true,..} if *key==k))
    }
    pub fn key_down(&self, k: Key) -> bool {
        self.keys.contains(&k)
    }
    pub fn consume_key(&mut self, m: Modifiers, k: Key) -> bool {
        let n = self.events.len();
        self.events.retain(|e|!matches!(e,Event::Key{key,pressed:true,modifiers,..} if *key==k&&modifiers.matches(m)));
        n != self.events.len()
    }
    pub fn viewport(&self) -> &Self {
        self
    }
    pub fn close_requested(&self) -> bool {
        self.close
    }
    fn update(&mut self, raw: RawInput, now: f64) {
        self.stable_dt = ((now - self.time) as f32).clamp(0., 0.1);
        self.time = now;
        self.events = raw.events;
        self.modifiers = raw.modifiers;
        self.focused = raw.focused;
        self.maximized = Some(raw.maximized);
        self.close = raw.close;
        self.scroll = Vec2::ZERO;
        let p = &mut self.pointer;
        p.pressed = false;
        p.released = false;
        p.was_dragging = false;
        p.drag_started = false;
        p.right = false;
        p.movement = Vec2::ZERO;
        p.double = raw.double;
        for event in &self.events {
            match *event {
                Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    self.modifiers = modifiers;
                    if pressed {
                        self.keys.insert(key);
                    } else {
                        self.keys.remove(&key);
                    }
                }
                Event::PointerMoved(pos) => {
                    p.movement += pos - p.pos.unwrap_or(pos);
                    p.pos = Some(pos);
                    if p.down
                        && !p.dragging
                        && p.start.is_some_and(|start| start.distance(pos) >= 4.)
                    {
                        p.dragging = true;
                        p.drag_started = true;
                    }
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    p.pos = Some(pos);
                    if button == PointerButton::Primary {
                        p.down = pressed;
                        if pressed {
                            p.pressed = true;
                            p.start = Some(pos);
                            p.dragging = false;
                            p.was_dragging = false;
                            p.drag_started = false;
                        } else {
                            p.released = true;
                            p.was_dragging = p.dragging;
                            p.dragging = false;
                            p.drag_started = false;
                        }
                    } else {
                        p.right = pressed;
                    }
                }
                Event::Scroll(delta) => self.scroll += delta,
                Event::WindowFocused(false) => {
                    self.keys.clear();
                    p.down = false;
                    p.start = None;
                    p.dragging = false;
                    p.was_dragging = false;
                    p.drag_started = false;
                }
                _ => {}
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub enum CursorIcon {
    #[default]
    Default,
    PointingHand,
    ResizeHorizontal,
    ResizeNorthWest,
    ResizeNorthEast,
    ResizeSouthWest,
    ResizeSouthEast,
    ResizeWest,
    ResizeEast,
    ResizeNorth,
    ResizeSouth,
    Text,
}
#[derive(Clone, Copy)]
pub enum ResizeDirection {
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
    West,
    East,
    North,
    South,
}
pub enum UserAttentionType {
    Informational,
}
pub struct IconData {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}
pub enum ViewportCommand {
    Icon(Option<Arc<IconData>>),
    Close,
    CancelClose,
    StartDrag,
    Maximized(bool),
    Minimized(bool),
    BeginResize(ResizeDirection),
    RequestUserAttention(UserAttentionType),
    Copy(String),
    CopyImage(Vec<u8>),
    Open(String),
}
pub struct OpenUrl(String);
impl OpenUrl {
    pub fn new_tab(url: impl Into<String>) -> Self {
        Self(url.into())
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Order {
    #[default]
    Background,
    Foreground,
    Tooltip,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct LayerId {
    pub order: Order,
    pub id: Id,
}
impl LayerId {
    pub fn new(order: Order, id: Id) -> Self {
        Self { order, id }
    }
}
#[derive(Default)]
pub struct Memory {
    pub focus: Option<Id>,
    pub focus_request: Option<Id>,
    pub last_focus: Option<Id>,
    pub modal: Option<LayerId>,
    pub popup: Option<Id>,
    /// In drawing order, so the last one under the pointer is on top.
    pub areas: Vec<(LayerId, Rect)>,
    pub previous: Vec<(LayerId, Rect)>,
    pub blocked: Option<LayerId>,
    pub close: bool,
    pub popup_opened: bool,
    pub selection: String,
    pub selection_start: Option<Pos2>,
    pub selection_end: Option<Pos2>,
    pub scroll_to: Option<(Rect, Option<Align>)>,
    /// Widgets under the pointer when it went down. They keep the drag even if they move away.
    pub captured: HashSet<Id>,
    /// A link clicked in the chat, when links open inside the app.
    pub link: Option<String>,
}
impl Memory {
    pub fn has_focus(&self, id: Id) -> bool {
        self.focus == Some(id)
    }
    pub fn focused(&self) -> Option<Id> {
        self.focus
    }
    pub fn request_focus(&mut self, id: Id) {
        self.focus = Some(id);
        self.focus_request = Some(id);
    }
    pub fn top_modal_layer(&self) -> Option<LayerId> {
        self.modal
    }
}
#[derive(Default)]
pub struct Scene {
    pub shapes: Vec<ClippedShape>,
    pub overlays: Vec<ClippedShape>,
    pub controls: Vec<Control>,
    pub transforms: HashMap<LayerId, emath::TSTransform>,
    pub commands: Vec<ViewportCommand>,
    pub cursor: CursorIcon,
    pub hits: HashMap<Id, Rect>,
    pub labels: Vec<(Rect, Arc<Galley>)>,
    pub delay: Option<Duration>,
    pub textures_delta: textures::TexturesDelta,
}
impl Scene {
    pub fn shapes(&mut self, layer: LayerId) -> &mut Vec<ClippedShape> {
        if layer.order == Order::Background {
            &mut self.shapes
        } else {
            &mut self.overlays
        }
    }
}
#[derive(Clone)]
pub struct Context(Arc<State>);
struct State {
    start: Instant,
    wake: Option<async_channel::Sender<()>>,
    in_render: AtomicBool,
    repaint: AtomicBool,
    input: Mutex<Input>,
    memory: Mutex<Memory>,
    data: Mutex<Data>,
    scene: Mutex<Scene>,
    fonts: Mutex<Fonts>,
    textures: Arc<RwLock<TextureManager>>,
    geometry: Mutex<(Rect, f32, f32, u64)>,
}
impl Default for Context {
    fn default() -> Self {
        Self::new(None)
    }
}
impl Context {
    pub fn new(wake: Option<async_channel::Sender<()>>) -> Self {
        let textures = Arc::new(RwLock::new(TextureManager::default()));
        textures.write().alloc(
            "solid".into(),
            ColorImage::filled([1, 1], Color32::WHITE).into(),
            TextureOptions::NEAREST,
        );
        Self(Arc::new(State {
            start: Instant::now(),
            wake,
            in_render: AtomicBool::new(false),
            repaint: AtomicBool::new(false),
            input: Default::default(),
            memory: Default::default(),
            data: Default::default(),
            scene: Default::default(),
            fonts: Mutex::new(Fonts::new(Default::default(), Default::default())),
            textures,
            geometry: Mutex::new((
                Rect::from_min_size(Pos2::ZERO, vec2(1460., 900.)),
                1.,
                1.,
                0,
            )),
        }))
    }
    pub fn request_repaint(&self) {
        self.0.repaint.store(true, Ordering::Release);
        if !self.0.in_render.load(Ordering::Acquire)
            && let Some(w) = &self.0.wake
        {
            let _ = w.try_send(());
        }
    }
    pub fn take_repaint(&self) -> bool {
        self.0.repaint.swap(false, Ordering::AcqRel)
    }
    /// Whether something wants the user's attention, for a window that is not drawn.
    pub fn take_attention(&self) -> bool {
        let mut scene = self.0.scene.lock();
        let before = scene.commands.len();
        scene
            .commands
            .retain(|command| !matches!(command, ViewportCommand::RequestUserAttention(_)));
        scene.commands.len() != before
    }
    pub fn request_repaint_after(&self, d: Duration) {
        let mut s = self.0.scene.lock();
        s.delay = Some(s.delay.map_or(d, |old| old.min(d)));
    }
    pub fn input<R>(&self, f: impl FnOnce(&Input) -> R) -> R {
        f(&self.0.input.lock())
    }
    pub fn input_mut<R>(&self, f: impl FnOnce(&mut Input) -> R) -> R {
        f(&mut self.0.input.lock())
    }
    pub fn memory<R>(&self, f: impl FnOnce(&Memory) -> R) -> R {
        f(&self.0.memory.lock())
    }
    pub fn memory_mut<R>(&self, f: impl FnOnce(&mut Memory) -> R) -> R {
        f(&mut self.0.memory.lock())
    }
    pub fn data<R>(&self, f: impl FnOnce(&Data) -> R) -> R {
        f(&self.0.data.lock())
    }
    pub fn data_mut<R>(&self, f: impl FnOnce(&mut Data) -> R) -> R {
        f(&mut self.0.data.lock())
    }
    pub fn pointer_hover_pos(&self) -> Option<Pos2> {
        self.input(|i| i.pointer.pos)
    }
    pub fn wants_keyboard_input(&self) -> bool {
        self.memory(|m| m.focus.is_some())
    }
    pub fn has_selection(&self) -> bool {
        self.memory(|m| !m.selection.is_empty())
    }
    pub fn take_selection(&self) -> Option<String> {
        self.memory_mut(|m| {
            m.selection_start = None;
            Some(std::mem::take(&mut m.selection))
        })
    }
    pub fn set_fonts(&self, defs: FontDefinitions) {
        *self.0.fonts.lock() = Fonts::new(Default::default(), defs);
    }
    pub fn fonts_mut<R>(&self, f: impl FnOnce(&mut FontsView<'_>) -> R) -> R {
        f(&mut self
            .0
            .fonts
            .lock()
            .with_pixels_per_point(self.pixels_per_point()))
    }
    pub fn load_texture(
        &self,
        name: impl Into<String>,
        image: ColorImage,
        options: TextureOptions,
    ) -> TextureHandle {
        let manager = &self.0.textures;
        let id = manager.write().alloc(name.into(), image.into(), options);
        TextureHandle::new(manager.clone(), id)
    }
    pub fn send_viewport_cmd(&self, command: ViewportCommand) {
        self.0.scene.lock().commands.push(command);
    }
    pub fn copy_text(&self, s: String) {
        self.send_viewport_cmd(ViewportCommand::Copy(s))
    }
    pub fn open_url(&self, url: OpenUrl) {
        self.send_viewport_cmd(ViewportCommand::Open(url.0))
    }
    pub fn content_rect(&self) -> Rect {
        self.0.geometry.lock().0
    }
    pub fn zoom_factor(&self) -> f32 {
        self.0.geometry.lock().1
    }
    pub fn set_zoom_factor(&self, s: f32) {
        self.0.geometry.lock().1 = s.clamp(0.5, 3.);
        self.request_repaint();
    }
    pub fn pixels_per_point(&self) -> f32 {
        let g = self.0.geometry.lock();
        g.1 * g.2
    }
    pub fn cumulative_frame_nr(&self) -> u64 {
        self.0.geometry.lock().3
    }
    pub fn global_style(&self) -> Style {
        Style::default()
    }
    pub fn layer_painter(&self, layer: LayerId) -> Painter {
        Painter {
            ctx: self.clone(),
            layer,
            clip: self.content_rect(),
            opacity: 1.,
        }
    }
    pub fn set_transform_layer(&self, layer: LayerId, t: emath::TSTransform) {
        self.0.scene.lock().transforms.insert(layer, t);
    }
    pub fn set_cursor_icon(&self, c: CursorIcon) {
        self.0.scene.lock().cursor = c;
    }
    pub fn animate_bool_with_time_and_easing(
        &self,
        id: Id,
        open: bool,
        d: f32,
        ease: fn(f32) -> f32,
    ) -> f32 {
        self.tween(id, if open { 1. } else { 0. }, d, ease)
    }
    pub fn animate_bool_with_time(&self, id: Id, open: bool, d: f32) -> f32 {
        self.animate_bool_with_time_and_easing(id, open, d, emath::easing::cubic_out)
    }
    pub fn animate_value_with_time(&self, id: Id, v: f32, d: f32) -> f32 {
        self.tween(id, v, d, emath::easing::cubic_out)
    }
    fn tween(&self, id: Id, target: f32, d: f32, ease: fn(f32) -> f32) -> f32 {
        let d = d * crate::appearance::motion_scale();
        let now = self.input(|i| i.time);
        let (start, then) = self.data_mut(|data| {
            let anim = data.get_temp_mut_or_insert_with(id.with("anim"), || (target, target, now));
            if anim.1 != target {
                let t = ease(((now - anim.2) as f32 / d.max(0.001)).clamp(0., 1.));
                *anim = (lerp(anim.0..=anim.1, t), target, now);
            }
            (anim.0, anim.2)
        });
        let t = ((now - then) as f32 / d.max(0.001)).clamp(0., 1.);
        if t < 1. && start != target {
            self.request_repaint();
        }
        lerp(start..=target, ease(t))
    }
    pub fn run_ui(&self, raw: RawInput, draw: impl FnOnce(&mut Ui)) -> Scene {
        {
            let mut g = self.0.geometry.lock();
            if let Some(r) = raw.screen_rect {
                g.0 = r;
            }
            if raw.scale > 0. {
                g.2 = raw.scale;
            }
            g.3 += 1;
        }
        let now = raw
            .time
            .unwrap_or_else(|| self.0.start.elapsed().as_secs_f64());
        self.input_mut(|i| i.update(raw, now));
        let pointer = self.input(|i| i.pointer.clone());
        self.memory_mut(|m| {
            m.previous = std::mem::take(&mut m.areas);
            m.blocked = m.modal.take().or_else(|| {
                m.previous
                    .iter()
                    .rev()
                    .find(|(l, r)| {
                        l.order == Order::Foreground && pointer.pos.is_some_and(|p| r.contains(p))
                    })
                    .map(|(l, _)| *l)
            });
            m.close = false;
            m.popup_opened = false;
            m.last_focus = m.focus;
            m.focus_request = None;
            if pointer.pressed {
                m.captured.clear();
                m.focus = None;
                m.selection.clear();
                m.selection_start = pointer.pos;
                m.selection_end = pointer.pos;
            }
            if pointer.down || pointer.released {
                m.selection_end = pointer.pos;
            }
        });
        self.0
            .fonts
            .lock()
            .begin_pass(Default::default(), Default::default());
        self.data_mut(|d| {
            d.generation += 1;
            if d.generation % 240 == 0 {
                d.values
                    .retain(|_, (frame, _)| *frame + 480 >= d.generation);
            }
        });
        let mut ui = Ui::root(self.clone(), self.content_rect(), LayerId::default());
        self.0.repaint.store(false, Ordering::Release);
        self.0.in_render.store(true, Ordering::Release);
        draw(&mut ui);
        self.finish_selection();
        self.0.in_render.store(false, Ordering::Release);
        let mut scene = std::mem::take(&mut *self.0.scene.lock());
        scene.textures_delta = self.0.textures.write().take_delta();
        self.0.fonts.lock().font_image_delta();
        if self.memory(|m| m.last_focus != m.focus) {
            self.0.repaint.store(true, Ordering::Release);
        }
        scene
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;

    #[test]
    fn the_last_area_drawn_gets_the_click() {
        let ctx = Context::default();
        let at = pos2(50., 50.);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut clicks = (0, 0);
        let frames = [vec![], vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)]];
        for (i, events) in frames.into_iter().enumerate() {
            let input = RawInput {
                time: Some(i as f64 * 0.1),
                events,
                ..Default::default()
            };
            let mut scene = ctx.run_ui(input, |ui| {
                let layer = |name: &str, count: &mut i32| {
                    Area::new(Id::unique(name))
                        .order(Order::Foreground)
                        .fixed_pos(Pos2::ZERO)
                        .show(ui.ctx(), |ui| {
                            let r = Rect::from_min_size(Pos2::ZERO, vec2(100., 100.));
                            *count += i32::from(ui.allocate_rect(r, Sense::click()).clicked());
                        });
                };
                layer("scrim", &mut clicks.0);
                layer("panel", &mut clicks.1);
            });
            scene.textures_delta.clear();
        }
        assert_eq!(clicks, (0, 1));
    }
}
