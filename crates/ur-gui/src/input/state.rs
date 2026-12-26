use super::routing::may_type;
use super::{Event, Key, KeyChord, Modifiers, MouseButton, Owner, WheelDelta};
use crate::ViewportId;
use crate::context::Config;
use crate::id::Id;
use crate::math::{PixelGrid, Rect, Vec2};

/// How far the mouse may move in a frame and still count as resting.
const STATIONARY_DISTANCE: f32 = 2.0;

/// Who a key or a button belongs to while it is held.
#[derive(Clone, Copy, Debug, Default)]
struct Ownership {
    current: Option<Id>,
    /// Takes effect with the next frame. Differs from `current` only in the frame of a release.
    next: Option<Id>,
}

impl Ownership {
    /// Ownership ends in the frame after a release, so that when a click closes a window,
    /// nothing below it sees the release.
    fn advance(&mut self, down: bool) {
        self.current = self.next;
        if !down {
            self.next = None;
        }
    }

    fn allows(&self, owner: Owner) -> bool {
        match owner {
            Owner::None => self.current.is_none(),
            Owner::Id(id) => self.current.is_none_or(|current| current == id),
        }
    }

    fn set(&mut self, id: Id) {
        self.current = Some(id);
        self.next = Some(id);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct KeyState {
    pub down: bool,
    pub pressed: bool,
    pub repeated: bool,
    pub released: bool,
    owner: Ownership,
}

#[derive(Clone, Copy, Debug, Default)]
struct ButtonState {
    down: bool,
    /// For how long it has been held: 0 in the frame it was pressed in.
    duration: Option<f32>,
    /// The same in the last frame.
    previous_duration: Option<f32>,
    /// Where it was pressed last.
    clicked_pos: Option<Vec2>,
    clicked_time: f64,
    released_time: f64,
    /// How often it has been pressed in quick succession.
    click_count: u32,
    /// The square of how far the mouse has been away from `clicked_pos` since.
    drag_distance_sq: f32,
    /// Pressed over a window of ur-gui, and not over the application's own content.
    owned_by_ui: bool,
    owner: Ownership,
}

/// Mouse and keyboard in the current frame. See [`Ui::input`](crate::Ui::input).
///
/// What is asked here does not take into account whether the mouse is over a widget, or whether
/// the keyboard is used for something else.
#[derive(Debug)]
pub struct Input {
    queue: Vec<Event>,

    mouse_pos: Option<Vec2>,
    mouse_viewport: Option<ViewportId>,
    last_mouse_pos: Vec2,
    previous_mouse_pos: Option<Vec2>,
    mouse_delta: Vec2,
    pub(super) stationary_time: f32,
    buttons: [ButtonState; MouseButton::ALL.len()],
    /// In lines.
    wheel: Vec2,
    /// In logical pixels.
    smooth_wheel: Vec2,

    keys: [KeyState; Key::COUNT],
    modifiers: Modifiers,
    text: String,
    /// What an input method is composing, and which part of that is selected.
    composition: String,
    composition_cursor: Option<(usize, usize)>,
    has_focus: bool,

    // Copied from the configuration.
    double_click_time: f32,
    double_click_distance: f32,
    drag_threshold: f32,
    ignore_focus_loss: bool,
}

impl Input {
    pub(crate) fn new() -> Self {
        Self {
            queue: Vec::new(),
            mouse_pos: None,
            mouse_viewport: None,
            last_mouse_pos: Vec2::ZERO,
            previous_mouse_pos: None,
            mouse_delta: Vec2::ZERO,
            stationary_time: 0.0,
            buttons: Default::default(),
            wheel: Vec2::ZERO,
            smooth_wheel: Vec2::ZERO,
            keys: [KeyState::default(); Key::COUNT],
            modifiers: Modifiers::empty(),
            text: String::new(),
            composition: String::new(),
            composition_cursor: None,
            has_focus: true,
            double_click_time: 0.0,
            double_click_distance: 0.0,
            drag_threshold: 0.0,
            ignore_focus_loss: false,
        }
    }

    pub(crate) fn push(&mut self, event: Event) {
        self.queue.push(event);
    }

    /// Whether events had to be left for the next frame.
    pub(crate) fn has_queued_events(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Applies events and updates what depends on time. Returns whether there were any events.
    /// `is_typing` if a text is being edited.
    pub(crate) fn begin_frame(
        &mut self,
        config: &Config,
        is_typing: bool,
        time: f64,
        delta_time: f32,
        grid: PixelGrid,
    ) -> bool {
        self.double_click_time = config.double_click_time;
        self.double_click_distance = config.double_click_distance;
        self.drag_threshold = config.drag_threshold;
        self.ignore_focus_loss = config.ignore_focus_loss;

        for key in &mut self.keys {
            (key.pressed, key.repeated, key.released) = (false, false, false);
        }
        let had_events = !self.queue.is_empty();
        self.apply_events(is_typing);
        for key in &mut self.keys {
            key.owner.advance(key.down);
        }
        self.update_mouse(time, delta_time, grid);
        had_events
    }

    /// Forgets what is only valid for one frame.
    pub(crate) fn end_frame(&mut self) {
        self.previous_mouse_pos = self.mouse_pos;
        self.wheel = Vec2::ZERO;
        self.smooth_wheel = Vec2::ZERO;
        self.text.clear();
    }

    /// Applies as many events as can be told apart afterwards: when a button is pressed and
    /// released within a frame, the release waits for the next one. Without that, a slow frame
    /// would swallow clicks.
    ///
    /// While a text is being edited, that also goes for typing and keys such as the arrow keys, since
    /// it matters which of them came first.
    ///
    /// Modifiers stay as they were when a key was pressed. Upstream only makes sure that they are not
    /// both pressed and released.
    ///
    /// Ported from `UpdateInputEvents`.
    fn apply_events(&mut self, is_typing: bool) {
        let mut queue = std::mem::take(&mut self.queue);
        let mut focus_lost = false;
        let (mut moved, mut wheeled, mut key_changed, mut typed) = (false, false, false, false);
        // Something else than typing was done with the keyboard, while that makes a difference.
        let mut key_acted = false;
        // A key that modifiers make a difference for.
        let mut key_pressed = false;
        let mut buttons_changed = 0_u32;
        let mut keys_changed = 0_u128;
        const { assert!(Key::COUNT <= 128) };

        let mut applied = 0;
        for event in &queue {
            match event {
                Event::MouseMove { .. } | Event::MouseLeave => {
                    if buttons_changed != 0 || wheeled || key_changed || typed {
                        break;
                    }
                    self.mouse_pos = match event {
                        Event::MouseMove { pos } => Some(*pos),
                        _ => None,
                    };
                    moved = true;
                }
                Event::MouseViewport(viewport) => self.mouse_viewport = *viewport,
                Event::TouchStart => {
                    let bit = 1 << MouseButton::Left as u32;
                    if moved || buttons_changed & bit != 0 || wheeled {
                        break;
                    }
                    self.buttons[MouseButton::Left as usize].down = true;
                    buttons_changed |= bit;
                }
                &Event::MouseButton { button, pressed } => {
                    let bit = 1 << button as u32;
                    if buttons_changed & bit != 0 || wheeled {
                        break;
                    }
                    self.buttons[button as usize].down = pressed;
                    buttons_changed |= bit;
                }
                Event::MouseWheel { delta } => {
                    if moved || buttons_changed != 0 {
                        break;
                    }
                    match *delta {
                        WheelDelta::Lines(lines) => self.wheel += lines,
                        WheelDelta::Pixels(pixels) => self.smooth_wheel += pixels,
                    }
                    wheeled = true;
                }
                &Event::Key { key, pressed } => {
                    let bit = 1 << key as u32;
                    let acts = is_typing && !may_type(self.modifiers + key);
                    if typed && acts {
                        break;
                    }
                    let state = &mut self.keys[key as usize];
                    if state.down != pressed {
                        if keys_changed & bit != 0 || buttons_changed != 0 {
                            break;
                        }
                        state.pressed = pressed;
                        state.released = !pressed;
                        state.down = pressed;
                        keys_changed |= bit;
                        key_changed = true;
                    } else {
                        state.repeated |= pressed;
                    }
                    key_acted |= acts;
                    key_pressed |= pressed && !key.is_modifier();
                }
                Event::Modifiers(modifiers) => {
                    if self.modifiers != *modifiers {
                        if buttons_changed != 0 || key_pressed || typed && is_typing {
                            break;
                        }
                        self.modifiers = *modifiers;
                        key_changed = true;
                        key_acted |= is_typing;
                    }
                }
                Event::Text(text) => {
                    if buttons_changed != 0 || moved || wheeled || key_acted {
                        break;
                    }
                    self.text.push_str(text);
                    typed = true;
                }
                Event::Compose { text, cursor } => {
                    if typed {
                        break;
                    }
                    self.composition.clone_from(text);
                    self.composition_cursor = *cursor;
                }
                Event::Focus(false) if self.ignore_focus_loss => {}
                Event::Focus(focus) => {
                    self.has_focus = *focus;
                    focus_lost = !focus;
                }
            }
            applied += 1;
        }
        queue.drain(..applied);
        self.queue = queue;
        if focus_lost {
            self.release_everything();
        }
    }

    /// The releases of keys that are held will not be reported to a window without focus.
    fn release_everything(&mut self) {
        for key in &mut self.keys {
            key.released |= key.down;
            (key.down, key.pressed, key.repeated) = (false, false, false);
        }
        for button in &mut self.buttons {
            button.down = false;
        }
        self.modifiers = Modifiers::empty();
        self.text.clear();
        self.composition.clear();
        self.wheel = Vec2::ZERO;
        self.smooth_wheel = Vec2::ZERO;
    }

    /// Ported from `UpdateMouseInputs`.
    fn update_mouse(&mut self, time: f64, delta_time: f32, grid: PixelGrid) {
        // Nothing that follows the mouse should leave the pixel grid.
        self.mouse_pos = self.mouse_pos.map(|pos| grid.floor(pos));
        self.last_mouse_pos = self.mouse_pos.unwrap_or(self.last_mouse_pos);
        // Appearing somewhere is not a movement.
        self.mouse_delta = match (self.mouse_pos, self.previous_mouse_pos) {
            (Some(pos), Some(previous)) => pos - previous,
            _ => Vec2::ZERO,
        };
        if self.mouse_delta.length_sq() <= STATIONARY_DISTANCE * STATIONARY_DISTANCE {
            self.stationary_time += delta_time;
        } else {
            self.stationary_time = 0.0;
        }

        for button in &mut self.buttons {
            button.owner.advance(button.down);
            button.previous_duration = button.duration;
            button.duration = button.down.then(|| {
                button
                    .duration
                    .map_or(0.0, |duration| duration + delta_time)
            });
            let distance_sq = match (self.mouse_pos, button.clicked_pos) {
                (Some(pos), Some(clicked)) => (pos - clicked).length_sq(),
                _ => 0.0,
            };
            if button.duration == Some(0.0) && button.previous_duration.is_none() {
                let is_quick = time - button.clicked_time < f64::from(self.double_click_time);
                let is_near = distance_sq < self.double_click_distance * self.double_click_distance;
                button.click_count = if button.click_count > 0 && is_quick && is_near {
                    button.click_count + 1
                } else {
                    1
                };
                button.clicked_time = time;
                button.clicked_pos = self.mouse_pos;
                button.drag_distance_sq = 0.0;
            } else if button.duration.is_none() && button.previous_duration.is_some() {
                button.released_time = time;
            } else if button.down {
                button.drag_distance_sq = button.drag_distance_sq.max(distance_sq);
            }
        }
    }

    /// Where the mouse is, in logical pixels. `None` when it is outside of all windows.
    pub fn mouse_pos(&self) -> Option<Vec2> {
        self.mouse_pos
    }

    /// The viewport under the mouse, if the platform knows it.
    pub(crate) fn mouse_viewport(&self) -> Option<ViewportId> {
        self.mouse_viewport
    }

    /// How far the mouse has moved since the last frame.
    pub fn mouse_delta(&self) -> Vec2 {
        self.mouse_delta
    }

    pub fn is_mouse_down(&self, button: MouseButton) -> bool {
        self.buttons[button as usize].down
    }

    pub fn is_any_mouse_down(&self) -> bool {
        self.buttons.iter().any(|button| button.down)
    }

    /// Whether the button was pressed in this frame.
    pub fn is_mouse_clicked(&self, button: MouseButton) -> bool {
        let button = &self.buttons[button as usize];
        button.duration.is_some() && button.previous_duration.is_none()
    }

    /// Whether the button was pressed for the second time in quick succession.
    pub fn is_mouse_double_clicked(&self, button: MouseButton) -> bool {
        self.mouse_click_count(button) == 2
    }

    /// 1 when the button was pressed in this frame, 2 when that is a double click, and so on. 0
    /// when it was not pressed in this frame.
    pub fn mouse_click_count(&self, button: MouseButton) -> u32 {
        if self.is_mouse_clicked(button) {
            self.last_click_count(button)
        } else {
            0
        }
    }

    pub fn is_mouse_released(&self, button: MouseButton) -> bool {
        let button = &self.buttons[button as usize];
        button.duration.is_none() && button.previous_duration.is_some()
    }

    /// Where the button was pressed last.
    pub fn mouse_clicked_pos(&self, button: MouseButton) -> Option<Vec2> {
        self.buttons[button as usize].clicked_pos
    }

    /// Whether the button is held and the mouse has been moved with it, not just trembled.
    pub fn is_mouse_dragging(&self, button: MouseButton) -> bool {
        self.is_mouse_down(button) && self.was_dragged(button)
    }

    /// When the button was released, if it is not held again.
    pub(crate) fn released_time(&self, button: MouseButton) -> Option<f64> {
        let button = &self.buttons[button as usize];
        (!button.down && button.click_count > 0).then_some(button.released_time)
    }

    /// The way from where the button was pressed to where the mouse is, while it is being
    /// dragged and in the frame of the release. Zero otherwise.
    pub fn mouse_drag_delta(&self, button: MouseButton) -> Vec2 {
        let in_use = self.is_mouse_down(button) || self.is_mouse_released(button);
        match (self.mouse_pos, self.mouse_clicked_pos(button)) {
            (Some(pos), Some(clicked)) if in_use && self.was_dragged(button) => pos - clicked,
            _ => Vec2::ZERO,
        }
    }

    fn was_dragged(&self, button: MouseButton) -> bool {
        self.buttons[button as usize].drag_distance_sq >= self.drag_threshold * self.drag_threshold
    }

    /// How far the mouse wheel was turned, in notches.
    pub fn wheel(&self) -> Vec2 {
        self.wheel
    }

    /// How far a touchpad scrolled, in logical pixels.
    pub fn smooth_wheel(&self) -> Vec2 {
        self.smooth_wheel
    }

    pub fn is_key_down(&self, key: Key) -> bool {
        self.keys[key as usize].down
    }

    /// Whether the key was pressed in this frame, not counting repetitions.
    pub fn is_key_pressed(&self, key: Key) -> bool {
        self.keys[key as usize].pressed
    }

    /// Whether the key was pressed in this frame or is repeated because it is held.
    pub fn is_key_pressed_or_repeated(&self, key: Key) -> bool {
        let key = &self.keys[key as usize];
        key.pressed || key.repeated
    }

    pub fn is_key_released(&self, key: Key) -> bool {
        self.keys[key as usize].released
    }

    /// Whether the key was pressed with exactly these modifiers. To react to a shortcut,
    /// [`Ui::shortcut`](crate::Ui::shortcut) is the better choice.
    pub fn is_chord_pressed(&self, chord: impl Into<KeyChord>) -> bool {
        let chord = chord.into();
        self.modifiers == chord.modifiers && self.is_key_pressed(chord.key)
    }

    /// The modifiers that are held.
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// What was typed since the last frame.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the window has the keyboard focus.
    pub fn has_focus(&self) -> bool {
        self.has_focus
    }

    /// What an input method is composing. It is not part of any text yet.
    pub fn composition(&self) -> &str {
        &self.composition
    }

    /// The selected bytes of the [`composition`](Self::composition), or where its cursor is if the
    /// range is empty.
    pub fn composition_cursor(&self) -> Option<(usize, usize)> {
        self.composition_cursor
    }

    /// Where the mouse is, or was before it left.
    pub(crate) fn last_mouse_pos(&self) -> Vec2 {
        self.last_mouse_pos
    }

    /// Whether any key was pressed in this frame.
    pub(crate) fn is_any_key_pressed(&self) -> bool {
        self.keys.iter().any(|key| key.pressed)
    }

    pub(crate) fn clear_button_owner(&mut self, button: MouseButton) {
        self.buttons[button as usize].owner = Ownership::default();
    }

    /// Whether the mouse has been moved this far since the button was pressed.
    pub(crate) fn was_dragged_past(&self, button: MouseButton, distance: f32) -> bool {
        self.is_mouse_down(button)
            && self.buttons[button as usize].drag_distance_sq >= distance * distance
    }

    /// Takes what was typed, so that nothing else reacts to it.
    pub(crate) fn take_text(&mut self) -> String {
        std::mem::take(&mut self.text)
    }

    /// Keeps the memory for the next time.
    pub(crate) fn give_back_text(&mut self, text: String) {
        self.text = text;
        self.text.clear();
    }

    pub(crate) fn set_key_owner(&mut self, key: Key, id: Id) {
        self.keys[key as usize].owner.set(id);
    }

    pub(crate) fn mouse_is_in(&self, rect: Rect, padding: Vec2) -> bool {
        self.mouse_pos
            .is_some_and(|pos| rect.expand(padding).contains(pos))
    }

    pub(crate) fn stationary_time(&self) -> f32 {
        self.stationary_time
    }

    /// The number of the last click, also after the frame it happened in.
    pub(crate) fn last_click_count(&self, button: MouseButton) -> u32 {
        self.buttons[button as usize].click_count
    }

    pub(crate) fn mouse_down_duration(&self, button: MouseButton) -> Option<f32> {
        self.buttons[button as usize].duration
    }

    pub(crate) fn previous_mouse_down_duration(&self, button: MouseButton) -> Option<f32> {
        self.buttons[button as usize].previous_duration
    }

    pub(crate) fn button_allows(&self, button: MouseButton, owner: Owner) -> bool {
        self.buttons[button as usize].owner.allows(owner)
    }

    pub(crate) fn set_button_owner(&mut self, button: MouseButton, id: Id) {
        self.buttons[button as usize].owner.set(id);
    }

    pub(crate) fn key_allows(&self, key: Key, owner: Owner) -> bool {
        self.keys[key as usize].owner.allows(owner)
    }

    pub(crate) fn key_has_owner(&self, key: Key) -> bool {
        self.keys[key as usize].owner.current.is_some()
    }

    pub(crate) fn key_owner(&self, key: Key) -> Option<Id> {
        self.keys[key as usize].owner.current
    }

    pub(crate) fn button_owner(&self, button: MouseButton) -> Option<Id> {
        self.buttons[button as usize].owner.current
    }

    pub(super) fn key_state(&self, key: Key) -> &KeyState {
        &self.keys[key as usize]
    }

    /// For this frame only.
    pub(super) fn route_key_to(&mut self, key: Key, id: Id) {
        self.keys[key as usize].owner.current = Some(id);
    }

    /// Notes who the buttons pressed in this frame belong to, and returns whether the mouse is
    /// available to ur-gui: not while a button is held that was pressed over something else.
    pub(crate) fn update_click_ownership(&mut self, over_ui: bool) -> bool {
        let mut earliest: Option<&ButtonState> = None;
        for button in &mut self.buttons {
            let clicked = button.duration.is_some() && button.previous_duration.is_none();
            if clicked {
                button.owned_by_ui = over_ui;
            }
            // Including the frame of the release.
            let in_use = button.down || button.previous_duration.is_some();
            if in_use && earliest.is_none_or(|e| button.clicked_time < e.clicked_time) {
                earliest = Some(button);
            }
        }
        earliest.is_none_or(|button| button.owned_by_ui)
    }
}
