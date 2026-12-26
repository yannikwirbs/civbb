//! Pages of a form (ADR 0229): titles, text, lines to type in, buttons and entries of a list, one under the other in the middle of
//! the screen. The caller says in each frame what is on the page and gets back what was pressed; it keeps the lines' text.

use crate::draw::{DrawList, Texture};
use crate::radial::{ACCENT, BACKGROUND, HOVERED, LABEL, Pointer, SECTOR};
use crate::text::Text;

/// Letters a line takes at most.
pub const LETTERS: usize = 300;

/// A key that edits a line, besides those that write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// The caret one letter back.
    Left,
    /// The caret one letter on.
    Right,
    /// The caret before the text.
    Home,
    /// The caret after the text.
    End,
    /// Removes the letter before the caret.
    Backspace,
    /// Removes the letter after the caret.
    Delete,
}

/// One line of text and the caret in it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Line {
    text: String,
    /// The byte it is before.
    caret: usize,
}

impl Line {
    /// What was typed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the text; the caret is after it.
    pub fn set(&mut self, text: &str) {
        *self = Line::default();
        self.insert(text.trim());
    }

    /// Writes `text` at the caret, without line breaks and other control characters, as far as there is room.
    pub fn insert(&mut self, text: &str) {
        let room = LETTERS.saturating_sub(self.text.chars().count());
        for c in text.chars().filter(|c| !c.is_control()).take(room) {
            self.text.insert(self.caret, c);
            self.caret += c.len_utf8();
        }
    }

    /// Does what `key` does.
    pub fn key(&mut self, key: Key) {
        let (before, after) = self.text.split_at(self.caret);
        let back = before.chars().next_back().map_or(0, char::len_utf8);
        let on = after.chars().next().map_or(0, char::len_utf8);
        match key {
            Key::Left => self.caret -= back,
            Key::Right => self.caret += on,
            Key::Home => self.caret = 0,
            Key::End => self.caret = self.text.len(),
            Key::Backspace if back > 0 => {
                self.caret -= back;
                self.text.remove(self.caret);
            }
            Key::Delete if on > 0 => _ = self.text.remove(self.caret),
            Key::Backspace | Key::Delete => {}
        }
    }
}

/// Something on a page. `A` is what pressing it means.
pub enum Item<'a, A> {
    /// What the page is about.
    Title(String),
    /// Text, as many lines as it takes.
    Text(String),
    /// Text that has to be seen: what went wrong.
    Problem(String),
    /// A line to type in, and a button beside it that pastes.
    Line {
        /// What to type.
        label: &'static str,
        /// What was typed.
        line: &'a Line,
        /// Whether it gets the keys.
        focused: bool,
        /// It was pressed: it wants them.
        press: A,
        /// Its button was pressed.
        paste: A,
    },
    /// Buttons beside each other; grey ones do nothing.
    Buttons(Vec<(String, Option<A>)>),
    /// An entry of a list.
    Entry {
        /// What it is.
        title: String,
        /// More about it, smaller.
        detail: String,
        /// Grey without.
        press: Option<A>,
    },
}

/// The page's state between frames.
#[derive(Debug, Default)]
pub struct Form {
    hover: Option<usize>,
}

/// Sizes in units, of which [`TALL`] are as high as a screen, and [`WIDE`] as wide, whichever is smaller.
const TALL: f32 = 720.0;
const WIDE: f32 = 760.0;
/// The column's width.
const WIDTH: f32 = 680.0;
/// The empty edge around it.
const EDGE: f32 = 24.0;
const GAP: f32 = 12.0;
const TITLE: f32 = 32.0;
const TEXT: f32 = 20.0;
const SMALL: f32 = 16.0;
/// The height of a button and of a line.
const BUTTON: f32 = 44.0;
const ENTRY: f32 = 52.0;
/// The width of the button that pastes.
const PASTE: f32 = 100.0;

const GREY: [f32; 4] = [0.25, 0.25, 0.27, 1.0];
const FAINT: [f32; 4] = [0.45, 0.47, 0.5, 1.0];
const PROBLEM: [f32; 4] = [1.0, 0.45, 0.15, 1.0];

impl<A> Item<'_, A> {
    /// Its height in a column with `u` pixels to the unit.
    fn height(&self, text: &mut Text, u: f32) -> f32 {
        match self {
            Item::Title(t) => text.height(t, WIDTH * u, TITLE * u),
            Item::Text(t) | Item::Problem(t) => text.height(t, WIDTH * u, TEXT * u),
            Item::Line { .. } => (SMALL * 1.5 + BUTTON) * u,
            Item::Buttons(_) => BUTTON * u,
            Item::Entry { .. } => ENTRY * u,
        }
    }
}

/// Draws a page's controls, one after the other, and finds the one under the pointer.
struct Pen<'a, A> {
    list: &'a mut DrawList,
    pointer: &'a Pointer,
    /// The number of controls so far.
    count: usize,
    /// The number of the one under the pointer, and what pressing it means.
    over: Option<(usize, A)>,
}

impl<A: Copy> Pen<'_, A> {
    /// A box from `min` to `max` that means `press`.
    fn control(&mut self, min: [f32; 2], max: [f32; 2], press: Option<A>) {
        let p = self.pointer.pos;
        let inside = (0..2).all(|i| (min[i]..max[i]).contains(&p[i]));
        let over = press.filter(|_| inside).map(|a| (self.count, a));
        self.count += 1;
        plain(self.list, min, max, if over.is_some() { HOVERED } else { SECTOR });
        self.over = over.or(self.over);
    }
}

fn plain(list: &mut DrawList, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
    list.rect(min, max, [0.0; 2], [0.0; 2], color, Texture::None);
}

impl Form {
    /// The number of the control under the pointer, counted from the page's top.
    pub fn hover(&self) -> Option<usize> {
        self.hover
    }

    /// Draws `items` into a screen of `screen` pixels, smaller where they are too many, and returns what `pointer` pressed.
    pub fn show<A: Copy>(
        &mut self,
        items: &[Item<A>],
        pointer: &Pointer,
        list: &mut DrawList,
        text: &mut Text,
        screen: [f32; 2],
    ) -> Option<A> {
        let mut u = (screen[0] / WIDE).min(screen[1] / TALL);
        let mut tall = |u: f32| {
            let gaps = GAP * items.len().saturating_sub(1) as f32 + 2.0 * EDGE;
            items.iter().map(|i| i.height(text, u)).sum::<f32>() + gaps * u
        };
        let mut height = tall(u);
        // Text may break elsewhere when it is smaller.
        for _ in 0..3 {
            if height > screen[1] {
                u *= 0.98 * screen[1] / height;
                height = tall(u);
            }
        }
        let (left, right) = ((screen[0] - WIDTH * u) / 2.0, (screen[0] + WIDTH * u) / 2.0);
        let (middle, mut y) = (screen[0] / 2.0, ((screen[1] - height) / 2.0).max(0.0));
        let edge = EDGE * u;
        plain(list, [left - edge, y], [right + edge, y + height], BACKGROUND);
        y += edge;
        let mut pen = Pen {
            list,
            pointer,
            count: 0,
            over: None,
        };
        for item in items {
            let high = item.height(text, u);
            match item {
                Item::Title(t) => text.label(pen.list, t, [middle, y + high / 2.0], WIDTH * u, TITLE * u, LABEL),
                Item::Text(t) => text.label(pen.list, t, [middle, y + high / 2.0], WIDTH * u, TEXT * u, LABEL),
                Item::Problem(t) => text.label(pen.list, t, [middle, y + high / 2.0], WIDTH * u, TEXT * u, PROBLEM),
                Item::Line {
                    label,
                    line,
                    focused,
                    press,
                    paste,
                } => {
                    let (top, bottom) = (y + high - BUTTON * u, y + high);
                    let end = right - (PASTE + GAP) * u;
                    let (inner, wide) = (left + GAP * u, end - left - 2.0 * GAP * u);
                    let above = [left, y + SMALL * 0.6 * u];
                    text.line(pen.list, label, 0, above, WIDTH * u, SMALL * u, FAINT);
                    if *focused {
                        let rim = 2.0 * u;
                        plain(pen.list, [left - rim, top - rim], [end + rim, bottom + rim], ACCENT);
                    }
                    pen.control([left, top], [end, bottom], Some(*press));
                    let at = [inner, (top + bottom) / 2.0];
                    let caret = text.line(pen.list, &line.text, line.caret, at, wide, TEXT * u, LABEL);
                    if *focused {
                        let half = TEXT * 0.6 * u;
                        plain(
                            pen.list,
                            [caret, at[1] - half],
                            [caret + (1.5 * u).max(1.0), at[1] + half],
                            LABEL,
                        );
                    }
                    let min = [right - PASTE * u, top];
                    pen.control(min, [right, bottom], Some(*paste));
                    let at = [right - PASTE * u / 2.0, at[1]];
                    text.label(pen.list, "Paste", at, PASTE * u, TEXT * u, LABEL);
                }
                Item::Buttons(buttons) => {
                    let n = buttons.len().max(1) as f32;
                    let wide = (WIDTH - GAP * (n - 1.0)) / n * u;
                    for (i, (label, press)) in buttons.iter().enumerate() {
                        let x = left + i as f32 * (wide + GAP * u);
                        pen.control([x, y], [x + wide, y + high], *press);
                        let color = if press.is_some() { LABEL } else { GREY };
                        let at = [x + wide / 2.0, y + high / 2.0];
                        text.label(pen.list, label, at, wide, TEXT * u, color);
                    }
                }
                Item::Entry { title, detail, press } => {
                    pen.control([left, y], [right, y + high], *press);
                    let (x, wide) = (left + GAP * u, (WIDTH - 2.0 * GAP) * u);
                    let (title_color, color) = if press.is_some() { (LABEL, FAINT) } else { (GREY, GREY) };
                    let at = |part: f32| [x, y + high * part];
                    text.line(pen.list, title, 0, at(0.33), wide, TEXT * u, title_color);
                    text.line(pen.list, detail, 0, at(0.75), wide, SMALL * u, color);
                }
            }
            y += high + GAP * u;
        }
        let over = pen.over;
        self.hover = over.map(|(i, _)| i);
        over.filter(|_| pointer.press).map(|(_, a)| a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_edited_at_its_caret() {
        let mut line = Line::default();
        line.insert("Añ\r\nna\u{1b}");
        assert_eq!(line.text(), "Añna");
        for key in [Key::Left, Key::Left, Key::Backspace] {
            line.key(key);
        }
        line.insert("n");
        assert_eq!(line.text(), "Anna");
        for key in [Key::Home, Key::Left, Key::Backspace, Key::Delete, Key::Right] {
            line.key(key);
        }
        line.insert("-");
        assert_eq!(line.text(), "n-na");
        for key in [Key::End, Key::Right, Key::Delete] {
            line.key(key);
        }
        line.insert("!");
        assert_eq!(line.text(), "n-na!");
        line.set("  a link\n");
        assert_eq!(line.text(), "a link");
        line.insert(&"é".repeat(2 * LETTERS));
        assert_eq!(line.text().chars().count(), LETTERS);
    }

    /// Without fonts, as where a control is does not depend on them. A page with more than fits is as high as the screen.
    #[test]
    fn every_control_is_pressed_where_it_is_drawn() {
        let (line, entries) = (Line::default(), 30);
        let mut items = vec![
            Item::Title("a page".into()),
            Item::Line {
                label: "name",
                line: &line,
                focused: true,
                press: 0,
                paste: 1,
            },
            Item::Buttons(vec![
                ("yes".into(), Some(2)),
                ("no".into(), None),
                ("maybe".into(), Some(3)),
            ]),
        ];
        items.extend((0..entries).map(|i| Item::Entry {
            title: i.to_string(),
            detail: String::new(),
            press: Some(4 + i),
        }));
        let (mut form, mut text) = (Form::default(), Text::without_fonts());
        for screen in [[1280.0, 720.0], [1024.0, 1024.0], [400.0, 900.0]] {
            let mut found = Vec::new();
            let mut list = DrawList::default();
            for y in (0..screen[1] as u32).step_by(4) {
                for x in (0..screen[0] as u32).step_by(60) {
                    let pointer = Pointer {
                        pos: [x as f32, y as f32],
                        press: true,
                        ..Pointer::default()
                    };
                    list.clear();
                    let pressed = form.show(&items, &pointer, &mut list, &mut text, screen);
                    assert_eq!(pressed.is_some(), form.hover().is_some());
                    if let Some(a) = pressed.filter(|a| !found.contains(a)) {
                        found.push(a);
                    }
                }
            }
            found.sort_unstable();
            assert_eq!(found, (0..4 + entries).collect::<Vec<_>>(), "{screen:?}");
            let inside = |v: &crate::draw::Vertex| (0..2).all(|i| (-2.0..screen[i] + 2.0).contains(&v.pos[i]));
            assert!(list.vertices.iter().all(inside), "{screen:?}");
        }
        assert_eq!(
            form.show(
                &items,
                &Pointer::default(),
                &mut DrawList::default(),
                &mut text,
                [1280.0, 720.0]
            ),
            None
        );
    }
}
