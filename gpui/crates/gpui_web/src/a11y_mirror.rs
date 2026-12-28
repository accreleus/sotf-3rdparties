//! What a screen reader finds in the page: elements that stand for gpui's accessibility tree
//! (PHOTON A2).
//!
//! The page is a canvas, which has nothing to read. While accessibility is on, each node of the
//! tree that gpui builds with a frame has an element in the page, with its role, its name and its
//! state. `Mirror::update` compares a tree with what is in the page and says what to change;
//! `a11y.rs` reads gpui's tree and carries the steps out.
//!
//! Plain `std`, so that the tests run on the host.

use std::collections::{HashMap, HashSet};

/// A node of the tree, as the page can show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Item {
    pub(crate) id: u64,
    /// The ARIA role. `None`: the node only groups others, and its children stand in its place.
    pub(crate) role: Option<&'static str>,
    pub(crate) name: String,
    /// The other ARIA attributes, each at most once.
    pub(crate) attributes: Vec<(&'static str, String)>,
    /// Left, top, width and height in the page's pixels.
    pub(crate) rect: [i32; 4],
    pub(crate) children: Vec<u64>,
    pub(crate) text_field: bool,
    pub(crate) secure: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tree {
    pub(crate) root: u64,
    pub(crate) items: HashMap<u64, Item>,
    pub(crate) focus: Option<u64>,
}

/// One change to the page. Carried out in order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// A new element, in no place yet.
    Create {
        id: u64,
        role: &'static str,
    },
    Set {
        id: u64,
        attribute: &'static str,
        value: String,
    },
    Unset {
        id: u64,
        attribute: &'static str,
    },
    Rect {
        id: u64,
        rect: [i32; 4],
    },
    /// Into `parent` (`None`: the top), behind `after` (`None`: first).
    Place {
        id: u64,
        parent: Option<u64>,
        after: Option<u64>,
    },
    Remove {
        id: u64,
    },
    /// The page's focus goes to this element.
    Focus {
        id: u64,
    },
    /// The page's focus goes to the browser's own text element.
    FocusTextInput,
}

/// The value that the page may have for a field: never one for a secure text field. gpui's tree
/// has a mask there, which gives away the password's length. Every value goes through here.
pub(crate) fn field_value(secure: bool, value: Option<&str>) -> Option<String> {
    if secure {
        return None;
    }
    value.filter(|value| !value.is_empty()).map(str::to_owned)
}

/// The name and the description of the text field with focus, for the browser's own text element,
/// which stands for that field. From its label, never from its value.
pub(crate) fn text_input_label(tree: &Tree) -> Option<(String, Option<String>)> {
    let item = tree.items.get(&tree.focus?)?;
    let description = item
        .attributes
        .iter()
        .find(|(attribute, _)| *attribute == "aria-description");
    item.text_field
        .then(|| (item.name.clone(), description.map(|(_, text)| text.clone())))
}

/// Everything inside an element with such a role is presentational: a screen reader does not
/// find it. Its children go behind it.
fn hides_children(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "checkbox"
            | "img"
            | "menuitemcheckbox"
            | "menuitemradio"
            | "meter"
            | "option"
            | "progressbar"
            | "radio"
            | "scrollbar"
            | "separator"
            | "slider"
            | "switch"
            | "tab"
            | "textbox"
            | "searchbox"
    )
}

/// An element of the page.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    id: u64,
    role: &'static str,
    parent: Option<u64>,
    attributes: Vec<(&'static str, String)>,
    rect: [i32; 4],
    secure: bool,
}

/// The elements for `tree`, each parent before its children, children in their order.
fn elements(tree: &Tree) -> Vec<Shown> {
    let mut shown = Vec::new();
    let mut seen = HashSet::from([tree.root]);
    if let Some(root) = tree.items.get(&tree.root) {
        for child in &root.children {
            add(tree, *child, None, &mut seen, &mut shown);
        }
    }
    shown
}

fn add(tree: &Tree, id: u64, parent: Option<u64>, seen: &mut HashSet<u64>, shown: &mut Vec<Shown>) {
    let Some(item) = tree.items.get(&id) else {
        return;
    };
    if !seen.insert(id) {
        return;
    }
    let inside = match item.role {
        None => parent,
        Some(role) => {
            let mut attributes = Vec::with_capacity(item.attributes.len() + 2);
            if !item.name.is_empty() {
                attributes.push(("aria-label", item.name.clone()));
            }
            attributes.extend(item.attributes.iter().cloned());
            // The browser's text element stands for the field with focus, so it is there once.
            if item.text_field && tree.focus == Some(id) {
                attributes.push(("aria-hidden", "true".to_owned()));
            }
            shown.push(Shown {
                id,
                role,
                parent,
                attributes,
                rect: item.rect,
                secure: item.secure,
            });
            if hides_children(role) {
                parent
            } else {
                Some(id)
            }
        }
    };
    for child in &item.children {
        add(tree, *child, inside, seen, shown);
    }
}

/// What to do when the page moved the focus to an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageFocus {
    /// gpui has it there already.
    Known,
    /// gpui is asked to follow.
    Ask,
    /// The browser's text element takes it: it stands for this field.
    TextInput,
}

/// What is in the page.
#[derive(Debug, Default)]
pub(crate) struct Mirror {
    shown: Vec<Shown>,
    focus: Option<u64>,
}

impl Mirror {
    /// Whether a tree cannot wait for the timer: its focus moved, or one of its secure text fields
    /// was none when the page last heard of it, so that its value may stand there.
    pub(crate) fn is_urgent(
        &self,
        focus: Option<u64>,
        secure: impl IntoIterator<Item = u64>,
    ) -> bool {
        focus != self.focus
            || secure.into_iter().any(|id| {
                self.shown
                    .iter()
                    .any(|shown| shown.id == id && !shown.secure)
            })
    }

    /// The steps from what is in the page to `tree`. None when nothing changed.
    pub(crate) fn update(&mut self, tree: &Tree) -> Vec<Step> {
        let new = elements(tree);
        let mut steps = Vec::new();
        let old: HashMap<u64, &Shown> = self.shown.iter().map(|shown| (shown.id, shown)).collect();
        // An element keeps its role: another role is another element.
        let kept = |shown: &Shown| {
            old.get(&shown.id)
                .filter(|old| old.role == shown.role)
                .copied()
        };
        let staying: HashSet<u64> = new
            .iter()
            .filter(|new| kept(new).is_some())
            .map(|new| new.id)
            .collect();

        // First what must not stand there any longer, then what is new.
        for gone in self
            .shown
            .iter()
            .filter(|shown| !staying.contains(&shown.id))
        {
            // A kept element inside it is placed again below, and `Remove` leaves it alone.
            steps.push(Step::Remove { id: gone.id });
        }
        for element in &new {
            let before = kept(element);
            if before.is_none() {
                steps.push(Step::Create {
                    id: element.id,
                    role: element.role,
                });
            }
            let had = before.map_or(&[][..], |before| &before.attributes);
            for (attribute, _) in had {
                if !element.attributes.iter().any(|(new, _)| new == attribute) {
                    steps.push(Step::Unset {
                        id: element.id,
                        attribute,
                    });
                }
            }
            for (attribute, value) in &element.attributes {
                if !had
                    .iter()
                    .any(|(old, text)| old == attribute && text == value)
                {
                    steps.push(Step::Set {
                        id: element.id,
                        attribute,
                        value: value.clone(),
                    });
                }
            }
            if before.is_none_or(|before| before.rect != element.rect) {
                steps.push(Step::Rect {
                    id: element.id,
                    rect: element.rect,
                });
            }
        }
        place(&self.shown, &new, &staying, &mut steps);

        // The page's focus follows gpui's, and only when gpui's changes: so the two never chase
        // each other. A node without an element, or none: the text element, which hears the keys.
        let recreated = tree.focus.is_some_and(|id| !staying.contains(&id));
        if tree.focus != self.focus
            || (recreated && new.iter().any(|new| Some(new.id) == tree.focus))
        {
            let target = tree.focus.filter(|id| {
                new.iter().any(|new| new.id == *id)
                    && tree.items.get(id).is_some_and(|item| !item.text_field)
            });
            steps.push(target.map_or(Step::FocusTextInput, |id| Step::Focus { id }));
        }
        self.focus = tree.focus;
        self.shown = new;
        steps
    }

    /// The page has no element any more.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The page moved the focus itself, to the element of this node.
    pub(crate) fn page_focused(&mut self, id: u64) -> PageFocus {
        let known = self.focus == Some(id);
        if self.is_text_field(id) {
            // What is typed goes to the browser's text element, so the focus must not stay here.
            // When gpui has moved its own, `update` takes the page's there.
            return if known {
                PageFocus::TextInput
            } else {
                PageFocus::Ask
            };
        }
        self.focus = Some(id);
        // gpui's answer to this moves nothing again.
        if known {
            PageFocus::Known
        } else {
            PageFocus::Ask
        }
    }

    /// The element that has the page's focus when all is well. None: the browser's text element.
    pub(crate) fn focused_element(&self) -> Option<u64> {
        self.focus
            .filter(|id| self.shown.iter().any(|shown| shown.id == *id) && !self.is_text_field(*id))
    }

    fn is_text_field(&self, id: u64) -> bool {
        self.shown
            .iter()
            .any(|shown| shown.id == id && matches!(shown.role, "textbox" | "searchbox"))
    }
}

/// Each element that is new, has another parent, or stands in another order than before.
fn place(old: &[Shown], new: &[Shown], staying: &HashSet<u64>, steps: &mut Vec<Step>) {
    let mut families: Vec<(Option<u64>, Vec<u64>)> = Vec::new();
    let mut at: HashMap<Option<u64>, usize> = HashMap::new();
    for element in new {
        let index = *at.entry(element.parent).or_insert_with(|| {
            families.push((element.parent, Vec::new()));
            families.len() - 1
        });
        families[index].1.push(element.id);
    }
    let parents: HashMap<u64, Option<u64>> = old.iter().map(|old| (old.id, old.parent)).collect();
    // Removing or making the parent anew takes its children out of the page.
    let stays_in = |id: u64, parent: Option<u64>| {
        staying.contains(&id)
            && parents.get(&id) == Some(&parent)
            && parent.is_none_or(|parent| staying.contains(&parent))
    };
    for (parent, children) in families {
        let stayed: Vec<u64> = children
            .iter()
            .copied()
            .filter(|id| stays_in(*id, parent))
            .collect();
        let before: Vec<u64> = old
            .iter()
            .filter(|old| old.parent == parent && stayed.contains(&old.id))
            .map(|old| old.id)
            .collect();
        let in_order = stayed == before;
        let mut after = None;
        for id in children {
            if !(in_order && stays_in(id, parent)) {
                steps.push(Step::Place { id, parent, after });
            }
            after = Some(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: u64 = 0;

    fn item(id: u64, role: &'static str, name: &str, children: &[u64]) -> Item {
        Item {
            id,
            role: Some(role),
            name: name.to_owned(),
            children: children.to_vec(),
            ..Item::default()
        }
    }

    fn field(id: u64, name: &str, secure: bool, value: &str) -> Item {
        let value = field_value(secure, Some(value));
        Item {
            text_field: true,
            secure,
            attributes: value
                .into_iter()
                .map(|value| ("aria-valuetext", value))
                .collect(),
            ..item(id, "textbox", name, &[])
        }
    }

    fn tree(top: &[u64], items: Vec<Item>) -> Tree {
        let root = Item {
            id: ROOT,
            children: top.to_vec(),
            ..Item::default()
        };
        Tree {
            root: ROOT,
            items: items
                .into_iter()
                .chain([root])
                .map(|item| (item.id, item))
                .collect(),
            focus: None,
        }
    }

    /// A page that does what `a11y.rs` does with the steps.
    #[derive(Debug, Default, PartialEq)]
    struct Page {
        elements: HashMap<u64, (&'static str, HashMap<&'static str, String>)>,
        children: HashMap<Option<u64>, Vec<u64>>,
        focus: Option<Option<u64>>,
    }

    impl Page {
        fn take(&mut self, id: u64) {
            for children in self.children.values_mut() {
                children.retain(|child| *child != id);
            }
        }

        fn run(&mut self, steps: &[Step]) {
            for step in steps {
                match step.clone() {
                    Step::Create { id, role } => {
                        assert!(self.elements.insert(id, (role, HashMap::new())).is_none());
                    }
                    Step::Set {
                        id,
                        attribute,
                        value,
                    } => {
                        self.elements
                            .get_mut(&id)
                            .unwrap()
                            .1
                            .insert(attribute, value);
                    }
                    Step::Unset { id, attribute } => {
                        assert!(
                            self.elements
                                .get_mut(&id)
                                .unwrap()
                                .1
                                .remove(attribute)
                                .is_some()
                        );
                    }
                    Step::Rect { id, .. } => assert!(self.elements.contains_key(&id)),
                    Step::Place { id, parent, after } => {
                        assert!(self.elements.contains_key(&id));
                        assert!(parent.is_none_or(|parent| self.elements.contains_key(&parent)));
                        self.take(id);
                        let children = self.children.entry(parent).or_default();
                        let at = after.map_or(0, |after| {
                            children.iter().position(|child| *child == after).unwrap() + 1
                        });
                        children.insert(at, id);
                    }
                    Step::Remove { id } => {
                        self.take(id);
                        self.children.remove(&Some(id));
                        self.elements.remove(&id).unwrap();
                    }
                    Step::Focus { id } => {
                        assert!(self.elements.contains_key(&id));
                        self.focus = Some(Some(id));
                    }
                    Step::FocusTextInput => self.focus = Some(None),
                }
            }
            self.children.retain(|_, children| !children.is_empty());
        }

        fn outline(&self) -> String {
            fn write(page: &Page, parent: Option<u64>, depth: usize, out: &mut String) {
                for id in page.children.get(&parent).into_iter().flatten() {
                    let (role, attributes) = &page.elements[id];
                    let name = attributes.get("aria-label").map_or("", String::as_str);
                    out.push_str(&format!("{}{role} {name}\n", "  ".repeat(depth)));
                    write(page, Some(*id), depth + 1, out);
                }
            }
            let mut out = String::new();
            write(self, None, 0, &mut out);
            out
        }

        fn has(&self, text: &str) -> bool {
            self.elements
                .values()
                .any(|(_, attributes)| attributes.values().any(|value| value.contains(text)))
        }
    }

    /// A mirror and its page, which must always be what the tree says from nothing.
    #[derive(Default)]
    struct Both {
        mirror: Mirror,
        page: Page,
    }

    impl Both {
        fn show(&mut self, tree: &Tree) -> Vec<Step> {
            let steps = self.mirror.update(tree);
            self.page.run(&steps);
            let mut fresh = Page::default();
            fresh.run(&Mirror::default().update(tree));
            assert_eq!(self.page.elements, fresh.elements);
            assert_eq!(self.page.children, fresh.children);
            steps
        }
    }

    fn home() -> Tree {
        tree(
            &[1, 4],
            vec![
                item(1, "navigation", "Primary", &[2, 3]),
                item(2, "button", "Home", &[]),
                item(3, "button", "Library", &[]),
                item(4, "button", "Rally. Show details", &[5]),
                item(5, "button", "Play Rally", &[]),
            ],
        )
    }

    #[test]
    fn a_button_inside_a_button_stands_behind_it() {
        let mut both = Both::default();
        both.show(&home());
        let outline = "navigation Primary\n  button Home\n  button Library\n\
                       button Rally. Show details\nbutton Play Rally\n";
        assert_eq!(both.page.outline(), outline);
    }

    #[test]
    fn a_node_that_only_groups_gives_its_place_to_its_children() {
        let group = Item {
            role: None,
            ..item(9, "", "", &[2, 3])
        };
        let mut both = Both::default();
        both.show(&tree(
            &[9, 4],
            vec![
                group,
                item(2, "button", "A", &[]),
                item(3, "button", "B", &[]),
                item(4, "button", "C", &[]),
            ],
        ));
        assert_eq!(both.page.outline(), "button A\nbutton B\nbutton C\n");
    }

    #[test]
    fn the_same_tree_changes_nothing() {
        let mut both = Both::default();
        assert!(!both.show(&home()).is_empty());
        assert_eq!(both.show(&home()), []);
    }

    #[test]
    fn a_new_name_is_one_step() {
        let mut both = Both::default();
        both.show(&home());
        let mut tree = home();
        tree.items.get_mut(&3).unwrap().name = "Games".to_owned();
        let set = Step::Set {
            id: 3,
            attribute: "aria-label",
            value: "Games".to_owned(),
        };
        assert_eq!(both.show(&tree), [set]);
    }

    #[test]
    fn a_state_that_ends_is_taken_away() {
        let mut selected = home();
        selected.items.get_mut(&2).unwrap().attributes = vec![("aria-current", "true".to_owned())];
        let mut both = Both::default();
        both.show(&selected);
        let unset = Step::Unset {
            id: 2,
            attribute: "aria-current",
        };
        assert_eq!(both.show(&home()), [unset]);
    }

    #[test]
    fn one_more_tile_moves_no_other() {
        let mut both = Both::default();
        both.show(&home());
        let mut more = home();
        more.items.insert(6, item(6, "button", "Desktop", &[]));
        more.items.get_mut(&ROOT).unwrap().children = vec![1, 6, 4];
        let steps = both.show(&more);
        let placed: Vec<_> = steps
            .iter()
            .filter(|step| matches!(step, Step::Place { .. }))
            .collect();
        let place = Step::Place {
            id: 6,
            parent: None,
            after: Some(1),
        };
        assert_eq!(placed, [&place]);
    }

    /// Every way from one small tree to another ends with the page that the second one has.
    #[test]
    fn any_change_ends_with_the_page_of_the_new_tree() {
        let shapes = [
            home(),
            tree(
                &[4, 1],
                home()
                    .items
                    .into_values()
                    .filter(|item| item.id != ROOT)
                    .collect(),
            ),
            tree(
                &[3],
                vec![
                    item(3, "region", "Library", &[2, 5]),
                    item(2, "button", "B", &[]),
                    item(5, "button", "E", &[]),
                ],
            ),
            tree(
                &[5, 2, 3],
                vec![
                    item(5, "button", "E", &[]),
                    item(2, "region", "B", &[4]),
                    item(3, "button", "C", &[]),
                    item(4, "button", "D", &[]),
                ],
            ),
            tree(
                &[4],
                vec![
                    item(4, "region", "R", &[1]),
                    item(1, "navigation", "N", &[3, 2]),
                    item(2, "button", "B", &[]),
                    item(3, "button", "C", &[]),
                ],
            ),
            tree(&[], vec![]),
        ];
        for first in &shapes {
            for second in &shapes {
                for third in &shapes {
                    let mut both = Both::default();
                    both.show(first);
                    both.show(second);
                    both.show(third);
                }
            }
        }
    }

    #[test]
    fn the_page_takes_the_focus_only_when_it_moves() {
        let mut both = Both::default();
        both.show(&home());
        assert_eq!(both.page.focus, None);
        let mut focused = home();
        focused.focus = Some(3);
        assert_eq!(both.show(&focused), [Step::Focus { id: 3 }]);
        assert_eq!(both.show(&focused), []);
        focused.items.get_mut(&3).unwrap().name = "Games".to_owned();
        assert!(
            !both
                .show(&focused)
                .iter()
                .any(|step| matches!(step, Step::Focus { .. }))
        );
        assert_eq!(both.show(&home()).last(), Some(&Step::FocusTextInput));
    }

    #[test]
    fn a_focus_that_the_page_moved_is_not_moved_again() {
        let mut both = Both::default();
        both.show(&home());
        assert_eq!(both.mirror.page_focused(3), PageFocus::Ask);
        assert_eq!(both.mirror.page_focused(3), PageFocus::Known);
        let mut focused = home();
        focused.focus = Some(3);
        assert_eq!(both.show(&focused), []);
    }

    /// A screen reader puts the page's focus on the element of a field; what is typed goes to the
    /// browser's text element.
    #[test]
    fn a_focus_on_a_text_field_ends_on_the_text_element() {
        let mut both = Both::default();
        both.show(&sign_in(true, "", Some(1)));
        // Another field: gpui follows, and then the page's focus goes on.
        assert_eq!(both.mirror.page_focused(2), PageFocus::Ask);
        let steps = both.show(&sign_in(true, "", Some(2)));
        assert_eq!(steps.last(), Some(&Step::FocusTextInput));
        // The field that gpui has already: no tree will come, so at once.
        assert_eq!(both.mirror.page_focused(2), PageFocus::TextInput);
        assert_eq!(both.show(&sign_in(true, "", Some(2))), []);
    }

    /// The page takes the focus from an element that it moves, and gpui's has not changed.
    #[test]
    fn the_focus_is_known_after_its_element_was_moved() {
        let mut both = Both::default();
        assert_eq!(both.mirror.focused_element(), None);
        let mut focused = home();
        focused.focus = Some(3);
        both.show(&focused);
        focused.items.get_mut(&1).unwrap().children = vec![3, 2];
        let steps = both.show(&focused);
        assert!(
            steps
                .iter()
                .any(|step| matches!(step, Step::Place { id: 3, .. }))
        );
        assert!(!steps.iter().any(|step| matches!(step, Step::Focus { .. })));
        assert_eq!(both.mirror.focused_element(), Some(3));
        // For a text field, and for a node that is not in the page, it is the text element.
        both.show(&sign_in(true, "", Some(2)));
        assert_eq!(both.mirror.focused_element(), None);
        both.show(&Tree {
            focus: Some(99),
            ..home()
        });
        assert_eq!(both.mirror.focused_element(), None);
    }

    fn sign_in(secure: bool, value: &str, focus: Option<u64>) -> Tree {
        let fields = vec![
            field(1, "Email", false, "a@b.example"),
            field(2, "Password", secure, value),
        ];
        Tree {
            focus,
            ..tree(&[1, 2], fields)
        }
    }

    #[test]
    fn a_field_with_focus_is_there_once_and_the_text_element_has_its_name() {
        let mut both = Both::default();
        let tree = sign_in(true, "", Some(1));
        both.show(&tree);
        assert_eq!(both.page.focus, Some(None));
        assert!(both.page.elements[&1].1.contains_key("aria-hidden"));
        assert!(!both.page.elements[&2].1.contains_key("aria-hidden"));
        assert_eq!(text_input_label(&tree), Some(("Email".to_owned(), None)));
        both.show(&sign_in(true, "", Some(2)));
        assert!(!both.page.elements[&1].1.contains_key("aria-hidden"));
        assert_eq!(text_input_label(&home()), None);
    }

    #[test]
    fn a_password_is_never_in_the_page_nor_its_length() {
        assert_eq!(field_value(true, Some("hunter2")), None);
        assert_eq!(field_value(true, Some("•••••••")), None);
        assert_eq!(field_value(false, Some("")), None);
        assert_eq!(field_value(false, Some("a@b")), Some("a@b".to_owned()));
        for focus in [None, Some(1), Some(2)] {
            let mut both = Both::default();
            both.show(&sign_in(true, "", focus));
            let empty = both.page.elements[&2].clone();
            for typed in ["•", "••", "•••", "hunter2"] {
                assert_eq!(both.show(&sign_in(true, typed, focus)), []);
                assert_eq!(both.page.elements[&2], empty);
            }
            let label = text_input_label(&sign_in(true, "hunter2", Some(2)));
            assert_eq!(label, Some(("Password".to_owned(), None)));
        }
    }

    #[test]
    fn a_password_shown_on_request_leaves_the_page_at_once_when_it_is_hidden_again() {
        let mut both = Both::default();
        both.show(&sign_in(false, "hunter2", None));
        assert!(both.page.has("hunter2"));
        let hidden = sign_in(true, "•••••••", None);
        assert!(both.mirror.is_urgent(None, [2]));
        both.show(&hidden);
        assert!(!both.page.has("hunter2") && !both.page.has("•"));
        assert!(!both.mirror.is_urgent(None, [2]));
    }

    #[test]
    fn a_change_of_words_can_wait_and_a_change_of_focus_cannot() {
        let mut both = Both::default();
        both.show(&home());
        assert!(!both.mirror.is_urgent(None, []));
        assert!(both.mirror.is_urgent(Some(3), []));
    }

    #[test]
    fn after_a_pause_the_page_is_built_anew() {
        let mut both = Both::default();
        both.show(&home());
        both.mirror.clear();
        both.page = Page::default();
        both.show(&home());
        assert_eq!(both.page.elements.len(), 5);
    }
}
