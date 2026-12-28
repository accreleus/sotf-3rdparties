//! Accessibility in the page (PHOTON A2): gpui's tree, read into `a11y_mirror`'s terms, and that
//! module's steps carried out on elements over the canvas.
//!
//! It is off until the page asks for it (`set_accessibility`): a browser does not say that a
//! screen reader is there. While it is off, gpui builds no tree and the page has no element for it.
//! While it is paused (a game has the input) gpui builds none either, and one line of text stands
//! in the page.
//!
//! The elements take no pointer events, so the mouse and touch reach the canvas as before. They are
//! in the text elements' parent, where keys are heard, so a key pressed on one of them does what it
//! does without them.

use crate::a11y_mirror::{Item, Mirror, PageFocus, Step, Tree, field_value, text_input_label};
use crate::events::EventListenerHandle;
use crate::window::WebWindowInner;
use gpui::accesskit::{
    Action, ActionRequest, Node, NodeId, Orientation, Role, Toggled, TreeId, TreeUpdate,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use wasm_bindgen::prelude::*;

/// How long a change of the tree waits, so that a page in motion is compared ten times a second and
/// not with every frame.
const DELAY_MS: i32 = 100;

/// The attribute that says which node an element stands for.
const NODE: &str = "data-node";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Off,
    On,
    Paused,
}

/// What the page says in the app's own words.
#[derive(Clone, Copy, Debug)]
pub struct AccessibilityWords {
    /// The name of the text element while accessibility is off: a screen reader is there when the
    /// page opens, and hears how to turn it on.
    pub off: &'static str,
    /// Its name while accessibility is on and no text field has focus.
    pub on: &'static str,
    /// The one line that is there while it is paused.
    pub paused: &'static str,
}

#[derive(Default)]
pub(crate) struct Accessibility {
    callbacks: RefCell<Option<gpui::A11yCallbacks>>,
    state: Cell<State>,
    /// gpui's last tree, until the page has it.
    latest: RefCell<Option<TreeUpdate>>,
    due: Cell<bool>,
    mirror: RefCell<Mirror>,
    elements: RefCell<HashMap<u64, web_sys::HtmlElement>>,
    top: RefCell<Option<web_sys::HtmlElement>>,
    listeners: RefCell<Vec<EventListenerHandle>>,
}

thread_local! {
    static WINDOW: RefCell<Weak<WebWindowInner>> = const { RefCell::new(Weak::new()) };
    static WORDS: Cell<Option<AccessibilityWords>> = const { Cell::new(None) };
    static WANTED: Cell<State> = const { Cell::new(State::Off) };
}

/// The app's words. Before it opens a window.
pub fn set_accessibility_words(words: AccessibilityWords) {
    WORDS.with(|own| own.set(Some(words)));
}

/// Turn accessibility on or off.
pub fn set_accessibility(on: bool) {
    let paused = WANTED.with(Cell::get) == State::Paused;
    want(match (on, paused) {
        (false, _) => State::Off,
        (true, true) => State::Paused,
        (true, false) => State::On,
    });
}

/// Leave the page alone while something else has the input, and go on after it. Nothing happens
/// while accessibility is off.
pub fn pause_accessibility(pause: bool) {
    match (WANTED.with(Cell::get), pause) {
        (State::On, true) => want(State::Paused),
        (State::Paused, false) => want(State::On),
        _ => {}
    }
}

fn want(state: State) {
    WANTED.with(|wanted| wanted.set(state));
    if let Some(window) = WINDOW.with(|window| window.borrow().upgrade()) {
        window.enter_accessibility(state);
    }
}

impl WebWindowInner {
    pub(crate) fn accessibility_init(self: &Rc<Self>, callbacks: gpui::A11yCallbacks) {
        *self.accessibility.callbacks.borrow_mut() = Some(callbacks);
        // Nothing can be read in it, and it has no name.
        self.canvas.set_attribute("aria-hidden", "true").ok();
        WINDOW.with(|window| *window.borrow_mut() = Rc::downgrade(self));
        self.name_text_input(None);
        self.enter_accessibility(WANTED.with(Cell::get));
    }

    fn enter_accessibility(self: &Rc<Self>, state: State) {
        let own = &self.accessibility;
        if own.state.replace(state) == state {
            return;
        }
        // gpui builds a tree with each frame from its activation on, and none after the end of it.
        if let Some(callbacks) = own.callbacks.borrow().as_ref() {
            if state == State::On {
                (callbacks.activation)();
            } else {
                (callbacks.deactivation)();
            }
        }
        self.empty_page();
        match state {
            State::Off => {}
            State::On => {
                self.open_page();
            }
            State::Paused => {
                if let (Some(top), Some(words)) = (self.open_page(), WORDS.with(Cell::get)) {
                    top.set_text_content(Some(words.paused));
                }
            }
        }
        self.name_text_input(None);
        self.focus_text_input();
    }

    /// The parent of the elements.
    fn open_page(self: &Rc<Self>) -> Option<web_sys::HtmlElement> {
        let document = self.browser_window.document()?;
        let top: web_sys::HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
        top.style().set_property("pointer-events", "none").ok();
        top.style().set_property("color", "transparent").ok();
        self.ime_mirror.container().append_child(&top).ok()?;
        let node = |event: &JsValue| {
            let event: &web_sys::Event = event.unchecked_ref();
            let element: web_sys::Element = event.target()?.dyn_into().ok()?;
            element
                .closest("[data-node]")
                .ok()??
                .get_attribute(NODE)?
                .parse::<u64>()
                .ok()
        };
        let clicked = EventListenerHandle::add(top.as_ref(), "click", {
            let this = Rc::downgrade(self);
            move |event| {
                if let (Some(this), Some(id)) = (this.upgrade(), node(&event)) {
                    let field = this.accessibility.is_text_field(id);
                    this.accessibility
                        .ask(id, if field { Action::Focus } else { Action::Click });
                }
            }
        });
        let focused = EventListenerHandle::add(top.as_ref(), "focusin", {
            let this = Rc::downgrade(self);
            move |event| {
                let (Some(this), Some(id)) = (this.upgrade(), node(&event)) else {
                    return;
                };
                let answer = this.accessibility.mirror.borrow_mut().page_focused(id);
                match answer {
                    PageFocus::Ask => this.accessibility.ask(id, Action::Focus),
                    PageFocus::TextInput => this.focus_text_input(),
                    PageFocus::Known => {}
                }
            }
        });
        *self.accessibility.listeners.borrow_mut() = vec![clicked, focused];
        *self.accessibility.top.borrow_mut() = Some(top.clone());
        Some(top)
    }

    fn empty_page(&self) {
        let own = &self.accessibility;
        own.listeners.borrow_mut().clear();
        own.latest.borrow_mut().take();
        own.mirror.borrow_mut().clear();
        own.elements.borrow_mut().clear();
        if let Some(top) = own.top.borrow_mut().take() {
            top.remove();
        }
    }

    pub(crate) fn accessibility_update(self: &Rc<Self>, update: TreeUpdate) {
        let own = &self.accessibility;
        if own.state.get() != State::On {
            return;
        }
        let secure = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::PasswordInput)
            .map(|(id, _)| id.0);
        let urgent = own.mirror.borrow().is_urgent(focus_of(&update), secure);
        *own.latest.borrow_mut() = Some(update);
        if urgent {
            self.write_accessibility();
        } else if !own.due.replace(true) {
            let write = Closure::once_into_js({
                let this = Rc::downgrade(self);
                move || {
                    if let Some(this) = this.upgrade() {
                        this.accessibility.due.set(false);
                        this.write_accessibility();
                    }
                }
            });
            self.browser_window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    write.unchecked_ref(),
                    DELAY_MS,
                )
                .ok();
        }
    }

    fn write_accessibility(self: &Rc<Self>) {
        let own = &self.accessibility;
        let Some(update) = own.latest.borrow_mut().take() else {
            return;
        };
        if own.state.get() != State::On {
            return;
        }
        let tree = tree_of(&update, f64::from(self.state.borrow().scale_factor));
        let steps = own.mirror.borrow_mut().update(&tree);
        if steps.is_empty() {
            return;
        }
        self.name_text_input(text_input_label(&tree));
        for step in steps {
            self.carry_out(step);
        }
        // An element that had the page's focus may be gone, or was moved, which takes the focus from
        // it. The keys would go with it.
        let nowhere = self
            .browser_window
            .document()
            .and_then(|document| document.active_element())
            .is_none_or(|active| active.tag_name() == "BODY");
        if nowhere {
            let focused = own.mirror.borrow().focused_element();
            self.carry_out(focused.map_or(Step::FocusTextInput, |id| Step::Focus { id }));
        }
    }

    fn carry_out(self: &Rc<Self>, step: Step) {
        let own = &self.accessibility;
        let element = |id: u64| own.elements.borrow().get(&id).cloned();
        match step {
            Step::Create { id, role } => {
                let Some(element) = self
                    .browser_window
                    .document()
                    .and_then(|document| document.create_element("div").ok())
                    .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                else {
                    return;
                };
                element.set_attribute("role", role).ok();
                element.set_attribute(NODE, &id.to_string()).ok();
                element.style().set_property("position", "fixed").ok();
                element.style().set_property("outline", "none").ok();
                own.elements.borrow_mut().insert(id, element);
            }
            Step::Set {
                id,
                attribute,
                value,
            } => {
                if let Some(element) = element(id) {
                    element.set_attribute(attribute, &value).ok();
                }
            }
            Step::Unset { id, attribute } => {
                if let Some(element) = element(id) {
                    element.remove_attribute(attribute).ok();
                }
            }
            Step::Rect { id, rect } => {
                if let Some(element) = element(id) {
                    let style = element.style();
                    for (side, pixels) in ["left", "top", "width", "height"].into_iter().zip(rect) {
                        style.set_property(side, &format!("{pixels}px")).ok();
                    }
                }
            }
            Step::Place { id, parent, after } => {
                let top = own.top.borrow().clone();
                let parent = parent.map_or(top, element);
                if let (Some(parent), Some(child)) = (parent, element(id)) {
                    let next = match after.and_then(element) {
                        Some(after) => after.next_sibling(),
                        None => parent.first_child(),
                    };
                    // Before itself: it is in its place.
                    if next.as_ref() != Some(child.as_ref()) {
                        parent.insert_before(&child, next.as_ref()).ok();
                    }
                }
            }
            Step::Remove { id } => {
                if let Some(element) = own.elements.borrow_mut().remove(&id) {
                    element.remove();
                }
            }
            Step::Focus { id } => {
                if let Some(element) = element(id) {
                    let options = web_sys::FocusOptions::new();
                    options.set_prevent_scroll(true);
                    element.focus_with_options(&options).ok();
                }
            }
            Step::FocusTextInput => self.focus_text_input(),
        }
    }

    /// In a page that is not in use too, so that the keys are heard when the person comes back.
    fn focus_text_input(self: &Rc<Self>) {
        if !self.ime_mirror.is_focused() {
            self.focus_ime_mirror();
        }
    }

    /// The browser's text element has the name of the field it stands for, and without one the
    /// app's own words.
    fn name_text_input(&self, field: Option<(String, Option<String>)>) {
        let Some(words) = WORDS.with(Cell::get) else {
            return;
        };
        let (name, description) = field.unwrap_or_else(|| {
            let name = match self.accessibility.state.get() {
                State::Off => words.off,
                State::On => words.on,
                State::Paused => words.paused,
            };
            (name.to_owned(), None)
        });
        self.ime_mirror.set_label(&name, description.as_deref());
    }
}

impl Accessibility {
    fn ask(&self, id: u64, action: Action) {
        if let Some(callbacks) = self.callbacks.borrow().as_ref() {
            (callbacks.action)(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(id),
                data: None,
            });
        }
    }

    fn is_text_field(&self, id: u64) -> bool {
        self.elements.borrow().get(&id).is_some_and(|element| {
            matches!(
                element.get_attribute("role").as_deref(),
                Some("textbox" | "searchbox")
            )
        })
    }
}

/// gpui names the root when nothing has focus.
fn focus_of(update: &TreeUpdate) -> Option<u64> {
    let root = update.tree.as_ref().map_or(0, |tree| tree.root.0);
    Some(update.focus.0).filter(|focus| *focus != root)
}

fn tree_of(update: &TreeUpdate, scale: f64) -> Tree {
    let root = update.tree.as_ref().map_or(0, |tree| tree.root.0);
    let mut tree = Tree {
        root,
        items: HashMap::with_capacity(update.nodes.len()),
        focus: focus_of(update),
    };
    for (id, node) in &update.nodes {
        tree.items.insert(id.0, item_of(id.0, node, scale));
    }
    tree
}

fn item_of(id: u64, node: &Node, scale: f64) -> Item {
    let role = role_of(node);
    let secure = node.role() == Role::PasswordInput;
    let text_field = matches!(role, Some("textbox" | "searchbox"));
    let mut attributes: Vec<(&'static str, String)> = Vec::new();
    let mut say = |attribute, value: Option<String>| {
        attributes.extend(value.map(|value| (attribute, value)));
    };
    let truth = |is: bool| is.to_string();
    say("aria-description", node.description().map(str::to_owned));
    say("aria-placeholder", node.placeholder().map(str::to_owned));
    say(
        "aria-keyshortcuts",
        node.keyboard_shortcut().map(str::to_owned),
    );
    say("aria-expanded", node.is_expanded().map(truth));
    say("aria-level", node.level().map(|level| level.to_string()));
    say(
        "aria-posinset",
        node.position_in_set().map(|at| at.to_string()),
    );
    say(
        "aria-setsize",
        node.size_of_set().map(|size| size.to_string()),
    );
    say(
        "aria-valuenow",
        node.numeric_value().map(|value| value.to_string()),
    );
    say(
        "aria-valuemin",
        node.min_numeric_value().map(|value| value.to_string()),
    );
    say(
        "aria-valuemax",
        node.max_numeric_value().map(|value| value.to_string()),
    );
    say(
        "aria-orientation",
        node.orientation().map(|orientation| match orientation {
            Orientation::Horizontal => "horizontal".to_owned(),
            Orientation::Vertical => "vertical".to_owned(),
        }),
    );
    let toggled = node.toggled().map(|toggled| match toggled {
        Toggled::False => "false".to_owned(),
        Toggled::True => "true".to_owned(),
        Toggled::Mixed => "mixed".to_owned(),
    });
    let button = role == Some("button");
    say(
        if button {
            "aria-pressed"
        } else {
            "aria-checked"
        },
        toggled,
    );
    let selected = node.is_selected();
    if matches!(
        role,
        Some("tab" | "option" | "row" | "gridcell" | "treeitem")
    ) {
        say("aria-selected", selected.map(truth));
    } else {
        say(
            "aria-current",
            selected.filter(|selected| *selected).map(truth),
        );
    }
    // gpui has no word for a disabled control, which offers no press.
    let pressable = node.supports_action(Action::Click);
    say(
        "aria-disabled",
        (node.is_disabled() || button && !pressable).then(|| truth(true)),
    );
    say("aria-modal", node.is_modal().then(|| truth(true)));
    say(
        "tabindex",
        node.supports_action(Action::Focus).then(|| "-1".to_owned()),
    );
    say("aria-valuetext", field_value(secure, node.value()));
    let rect = node.bounds().map_or([0; 4], |rect| {
        [rect.x0, rect.y0, rect.x1 - rect.x0, rect.y1 - rect.y0]
            .map(|length| (length / scale).round() as i32)
    });
    Item {
        id,
        role,
        name: node.label().unwrap_or_default().to_owned(),
        attributes,
        rect,
        children: if node.is_hidden() {
            Vec::new()
        } else {
            node.children().iter().map(|child| child.0).collect()
        },
        text_field,
        secure,
    }
}

/// The ARIA role of a node, or `None` for one that only groups others.
fn role_of(node: &Node) -> Option<&'static str> {
    if node.is_hidden() {
        return None;
    }
    let named = node.label().is_some_and(|label| !label.is_empty());
    Some(match node.role() {
        Role::Button | Role::DefaultButton | Role::DisclosureTriangle => "button",
        Role::Link => "link",
        Role::CheckBox => "checkbox",
        Role::RadioButton => "radio",
        Role::RadioGroup => "radiogroup",
        Role::Switch => "switch",
        Role::Slider => "slider",
        Role::SpinButton => "spinbutton",
        Role::ProgressIndicator => "progressbar",
        Role::Meter => "meter",
        Role::ComboBox | Role::EditableComboBox => "combobox",
        Role::SearchInput => "searchbox",
        Role::TextInput
        | Role::MultilineTextInput
        | Role::EmailInput
        | Role::PasswordInput
        | Role::PhoneNumberInput
        | Role::UrlInput
        | Role::NumberInput => "textbox",
        Role::Image | Role::Video | Role::Canvas => "img",
        Role::Navigation => "navigation",
        Role::Region => "region",
        Role::Main => "main",
        Role::Search => "search",
        Role::Form => "form",
        Role::Heading => "heading",
        Role::Status => "status",
        Role::Alert => "alert",
        Role::Dialog => "dialog",
        Role::AlertDialog => "alertdialog",
        Role::Toolbar => "toolbar",
        Role::Tooltip => "tooltip",
        Role::List => "list",
        Role::ListItem => "listitem",
        Role::ListBox => "listbox",
        Role::ListBoxOption => "option",
        Role::Menu => "menu",
        Role::MenuBar => "menubar",
        Role::MenuItem => "menuitem",
        Role::MenuItemCheckBox => "menuitemcheckbox",
        Role::MenuItemRadio => "menuitemradio",
        Role::Tab => "tab",
        Role::TabList => "tablist",
        Role::TabPanel => "tabpanel",
        Role::Table => "table",
        Role::Grid => "grid",
        Role::Row => "row",
        Role::Cell => "cell",
        Role::GridCell => "gridcell",
        Role::RowHeader => "rowheader",
        Role::ColumnHeader => "columnheader",
        Role::Splitter => "separator",
        // A group that nobody can name says nothing.
        _ if named => "group",
        _ => return None,
    })
}
