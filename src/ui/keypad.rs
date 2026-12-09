//! The on-screen keys: what each one is called, shows, and does.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;

use crate::engine::Base;
use crate::session::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Insert this text at the cursor.
    Insert(&'static str),
    Backspace,
    Clear,
    Sign,
    Equals,
    /// Toggle the second function of the function keys.
    Second,
}

/// One face of a key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Pango markup, or an icon name when it starts with `icon:`.
    pub label: &'static str,
    pub action: Action,
    /// Spoken name for screen readers.
    pub name: &'static str,
    /// What to type instead, shown as a tooltip.
    pub hint: Option<&'static str>,
}

const fn face(label: &'static str, action: Action, name: &'static str, hint: Option<&'static str>) -> Face {
    Face { label, action, name, hint }
}

const fn ins(label: &'static str, text: &'static str, name: &'static str) -> Face {
    face(label, Action::Insert(text), name, None)
}

const fn fnk(label: &'static str, text: &'static str, name: &'static str, hint: &'static str) -> Face {
    face(label, Action::Insert(text), name, Some(hint))
}

pub struct KeyDef {
    pub face: Face,
    /// The face while 2nd is on.
    pub second: Option<Face>,
    /// The face in programmer mode, for keys shared by both modes.
    pub prog: Option<Face>,
    /// Style: `digit`, `fn`, `hex`, `op`, `util`, `clear`, `eq`.
    pub class: &'static str,
}

const fn key(face: Face, class: &'static str) -> KeyDef {
    KeyDef { face, second: None, prog: None, class }
}

const fn dual(face: Face, second: Face) -> KeyDef {
    KeyDef { face, second: Some(second), prog: None, class: "fn" }
}

const fn shared(face: Face, prog: Face, class: &'static str) -> KeyDef {
    KeyDef { face, second: None, prog: Some(prog), class }
}

/// Scientific function block, 3 columns by 5 rows.
pub const SCI_FUNCTIONS: [KeyDef; 15] = [
    key(face("2nd", Action::Second, "second functions", Some("Show inverse functions")), "fn"),
    key(ins("(", "(", "open parenthesis"), "fn"),
    key(ins(")", ")", "close parenthesis"), "fn"),
    dual(fnk("sin", "sin(", "sine", "Type sin"), fnk("sin<sup>−1</sup>", "asin(", "inverse sine", "Type asin")),
    dual(fnk("cos", "cos(", "cosine", "Type cos"), fnk("cos<sup>−1</sup>", "acos(", "inverse cosine", "Type acos")),
    dual(fnk("tan", "tan(", "tangent", "Type tan"), fnk("tan<sup>−1</sup>", "atan(", "inverse tangent", "Type atan")),
    dual(fnk("ln", "ln(", "natural logarithm", "Type ln"), fnk("e<sup>x</sup>", "exp(", "e to the power", "Type exp")),
    dual(fnk("log", "log(", "logarithm base 10", "Type log"), fnk("10<sup>x</sup>", "10^", "ten to the power", "Type 10^")),
    dual(fnk("√", "√", "square root", "Type sqrt"), fnk("∛", "∛", "cube root", "Type cbrt")),
    dual(fnk("x<sup>2</sup>", "²", "squared", "Type ^2"), fnk("x<sup>3</sup>", "³", "cubed", "Type ^3")),
    dual(fnk("x<sup>y</sup>", "^", "power", "Type ^"), fnk("x<sup>−1</sup>", "⁻¹", "reciprocal", "Type ^-1")),
    dual(fnk("x!", "!", "factorial", "Type !"), fnk("|x|", "abs(", "absolute value", "Type abs")),
    dual(fnk("π", "π", "pi", "Type pi"), fnk("Ans", "ans", "previous answer", "Type ans")),
    key(fnk("e", "e", "e", "Type e"), "fn"),
    dual(fnk("EE", "E", "times ten to the power", "Type E: 2E3 is 2×10³"), fnk("mod", " mod ", "modulo", "Type mod")),
];

/// Programmer function block, 3 columns by 5 rows.
pub const PROG_FUNCTIONS: [KeyDef; 15] = [
    key(ins("A", "A", "hex digit A"), "hex"),
    key(ins("B", "B", "hex digit B"), "hex"),
    key(ins("C", "C", "hex digit C"), "hex"),
    key(ins("D", "D", "hex digit D"), "hex"),
    key(ins("E", "E", "hex digit E"), "hex"),
    key(ins("F", "F", "hex digit F"), "hex"),
    key(fnk("AND", " AND ", "bitwise and", "Type &"), "fn"),
    key(fnk("OR", " OR ", "bitwise or", "Type |"), "fn"),
    key(fnk("XOR", " XOR ", "bitwise exclusive or", "Type ^"), "fn"),
    key(fnk("NOT", "NOT ", "bitwise not", "Type ~"), "fn"),
    key(fnk("&lt;&lt;", "<<", "shift left", "Type <<"), "fn"),
    key(fnk("&gt;&gt;", ">>", "shift right", "Type >>"), "fn"),
    key(ins("(", "(", "open parenthesis"), "fn"),
    key(ins(")", ")", "close parenthesis"), "fn"),
    key(fnk("Ans", "ans", "previous answer", "Type ans"), "fn"),
];

/// Digits and operators, 4 columns by 5 rows, shared by both modes.
pub const NUMBERS: [KeyDef; 20] = [
    key(face("C", Action::Clear, "clear", Some("Clear  Esc")), "clear"),
    key(face("icon:edit-clear-symbolic", Action::Backspace, "backspace", Some("Delete  Backspace")), "util"),
    shared(ins("%", "%", "percent"), fnk("mod", " mod ", "modulo", "Type mod"), "util"),
    key(ins("÷", "÷", "divide"), "op"),
    key(ins("7", "7", "7"), "digit"),
    key(ins("8", "8", "8"), "digit"),
    key(ins("9", "9", "9"), "digit"),
    key(ins("×", "×", "multiply"), "op"),
    key(ins("4", "4", "4"), "digit"),
    key(ins("5", "5", "5"), "digit"),
    key(ins("6", "6", "6"), "digit"),
    key(ins("−", "−", "minus"), "op"),
    key(ins("1", "1", "1"), "digit"),
    key(ins("2", "2", "2"), "digit"),
    key(ins("3", "3", "3"), "digit"),
    key(ins("+", "+", "plus"), "op"),
    key(face("±", Action::Sign, "change sign", None), "digit"),
    key(ins("0", "0", "0"), "digit"),
    key(ins(".", ".", "decimal point"), "digit"),
    key(face("=", Action::Equals, "equals", Some("Enter")), "eq"),
];

/// A built key that can change face.
pub struct Key {
    pub button: gtk::Button,
    pub def: &'static KeyDef,
    current: Rc<Cell<Face>>,
}

impl Key {
    fn show(&self, f: Face) {
        if self.current.get() == f && self.button.child().is_some() {
            return;
        }
        self.current.set(f);
        if let Some(icon) = f.label.strip_prefix("icon:") {
            let img = gtk::Image::from_icon_name(icon);
            img.set_pixel_size(20);
            self.button.set_child(Some(&img));
        } else {
            let label = gtk::Label::new(None);
            label.set_markup(f.label);
            self.button.set_child(Some(&label));
        }
        // Words like `mod` on a digit-sized key read better at function size.
        if f.label.len() > 1 && f.label.bytes().all(|b| b.is_ascii_lowercase()) {
            self.button.add_css_class("word");
        } else {
            self.button.remove_css_class("word");
        }
        self.button.update_property(&[gtk::accessible::Property::Label(f.name)]);
        self.button.set_tooltip_text(f.hint);
    }

    /// What pressing the key does right now.
    pub fn action(&self) -> Action {
        self.current.get().action
    }

    pub fn set_second(&self, second: bool) {
        if let Some(s) = self.def.second {
            self.show(if second { s } else { self.def.face });
        }
        if self.def.face.action == Action::Second {
            if second {
                self.button.add_css_class("on");
            } else {
                self.button.remove_css_class("on");
            }
        }
    }

    /// Adjust a shared key to the mode and base: its programmer face, and
    /// whether it means anything here (no `.` for integers, no 8 in octal).
    pub fn set_mode(&self, mode: Mode, base: Base) {
        let prog = mode == Mode::Programmer;
        if let Some(p) = self.def.prog {
            self.show(if prog { p } else { self.def.face });
        }
        let usable = match self.def.face.action {
            Action::Insert(".") => !prog,
            Action::Insert(t) if prog && t.len() == 1 => {
                t.chars().next().is_some_and(|c| !c.is_ascii_hexdigit() || c.is_digit(base.radix()))
            }
            _ => true,
        };
        self.button.set_sensitive(usable);
    }
}

pub type OnAction = Rc<dyn Fn(Action)>;

/// Lay out `defs` in a grid `cols` wide, starting at column `col0`.
pub fn build(grid: &gtk::Grid, defs: &'static [KeyDef], cols: i32, col0: i32, on: OnAction) -> Vec<Key> {
    defs.iter()
        .enumerate()
        .map(|(i, def)| {
            let button = gtk::Button::new();
            button.set_focus_on_click(false);
            button.add_css_class("key");
            button.add_css_class(def.class);
            let key = Key { button, def, current: Rc::new(Cell::new(def.face)) };
            key.button.set_child(None::<&gtk::Widget>);
            key.show(def.face);
            let current = key.current.clone();
            let on = on.clone();
            key.button.connect_clicked(move |_| on(current.get().action));
            grid.attach(&key.button, col0 + i as i32 % cols, i as i32 / cols, 1, 1);
            key
        })
        .collect()
}
