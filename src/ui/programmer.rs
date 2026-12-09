//! Programmer mode's display: the value in all four bases, or as a grid of
//! clickable bits. Built the first time programmer mode opens.

use std::rc::Rc;

use gtk::prelude::*;

use crate::engine::{Base, Word, format};

const BASES: [(Base, &str, &str); 4] = [
    (Base::Hex, "HEX", "Hexadecimal  Alt+H"),
    (Base::Dec, "DEC", "Decimal  Alt+D"),
    (Base::Oct, "OCT", "Octal  Alt+O"),
    (Base::Bin, "BIN", "Binary  Alt+B"),
];

pub struct Panel {
    /// The stack holding the base rows and the bit grid.
    pub root: gtk::Stack,
    rows: Vec<(Base, gtk::Button, gtk::Label)>,
    bits: Vec<gtk::Button>,
    bit_labels: Vec<gtk::Label>,
}

impl Panel {
    pub fn new(on_base: Rc<dyn Fn(Base)>, on_bit: Rc<dyn Fn(u32)>) -> Panel {
        // ---- base rows ----
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.add_css_class("bases");
        let mut rows = Vec::new();
        for (base, name, tip) in BASES {
            let tag = gtk::Label::new(Some(name));
            tag.add_css_class("tag");
            tag.set_xalign(0.0);
            let value = gtk::Label::new(Some("0"));
            value.add_css_class("value");
            value.set_xalign(1.0);
            value.set_hexpand(true);
            value.set_wrap(true);
            value.set_wrap_mode(gtk::pango::WrapMode::Char);
            value.set_justify(gtk::Justification::Right);
            value.set_selectable(false);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.append(&tag);
            line.append(&value);
            let button = gtk::Button::new();
            button.add_css_class("base-row");
            button.set_child(Some(&line));
            button.set_focus_on_click(false);
            button.set_tooltip_text(Some(tip));
            let on = on_base.clone();
            button.connect_clicked(move |_| on(base));
            list.append(&button);
            rows.push((base, button, value));
        }

        // ---- bit grid: 4 rows of 16, high bits first, in nibbles ----
        let grid = gtk::Box::new(gtk::Orientation::Vertical, 2);
        grid.add_css_class("bits");
        grid.set_valign(gtk::Align::Center);
        let mut bit_labels = Vec::new();
        let mut buttons: Vec<Option<gtk::Button>> = vec![None; 64];
        for row in 0..4u32 {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            line.set_halign(gtk::Align::End);
            let hi = 63 - row * 16;
            for nibble in 0..4u32 {
                let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                group.add_css_class("nibble");
                for k in 0..4u32 {
                    let i = hi - nibble * 4 - k;
                    let b = gtk::Button::with_label("0");
                    b.add_css_class("bit");
                    b.set_focus_on_click(false);
                    b.set_tooltip_text(Some(&format!("Bit {i}")));
                    let on = on_bit.clone();
                    b.connect_clicked(move |_| on(i));
                    group.append(&b);
                    buttons[i as usize] = Some(b);
                }
                line.append(&group);
            }
            let index = gtk::Label::new(Some(&(hi - 15).to_string()));
            index.add_css_class("index");
            index.set_width_chars(2);
            index.set_xalign(1.0);
            line.append(&index);
            bit_labels.push(index);
            grid.append(&line);
        }
        let bits: Vec<gtk::Button> = buttons.into_iter().map(|b| b.expect("all 64 bits built")).collect();

        let root = gtk::Stack::new();
        root.add_css_class("prog-panel");
        root.set_transition_type(gtk::StackTransitionType::Crossfade);
        root.set_transition_duration(180);
        // Both views take the taller one's height, so toggling never moves
        // the input and result below.
        root.set_vhomogeneous(true);
        root.add_named(&list, Some("bases"));
        root.add_named(&grid, Some("bits"));
        Panel { root, rows, bits, bit_labels }
    }

    pub fn show_bits(&self, on: bool) {
        self.root.set_visible_child_name(if on { "bits" } else { "bases" });
    }

    pub fn update(&self, value: u64, base: Base, word: Word) {
        for (b, button, label) in &self.rows {
            label.set_label(&format::int(value, *b, word, true));
            if *b == base {
                button.add_css_class("current");
            } else {
                button.remove_css_class("current");
            }
            button.update_property(&[gtk::accessible::Property::Label(&format!(
                "{}: {}",
                match b {
                    Base::Hex => "hexadecimal",
                    Base::Dec => "decimal",
                    Base::Oct => "octal",
                    Base::Bin => "binary",
                },
                label.label()
            ))]);
        }
        for (i, b) in self.bits.iter().enumerate() {
            let i = i as u32;
            let inside = i < word.bits;
            let set = inside && (value >> i) & 1 == 1;
            b.set_label(if set { "1" } else { "0" });
            b.set_sensitive(inside);
            if set {
                b.add_css_class("set");
            } else {
                b.remove_css_class("set");
            }
        }
        for l in &self.bit_labels {
            let low: u32 = l.label().parse().unwrap_or(0);
            l.set_sensitive(low < word.bits);
        }
    }
}
