//! The full history as a searchable list, newest first, grouped by day.
//!
//! Two places show it: a side panel beside the calculator in wide windows,
//! and a popover from the clock button in the header. Both are built the
//! first time they are needed.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::window::Ui;

pub struct HistoryList {
    pub root: gtk::Box,
    pub search: gtk::SearchEntry,
    list: gtk::ListBox,
    /// The history index behind each list row; `None` for a day heading.
    rows: RefCell<Vec<Option<usize>>>,
}

impl HistoryList {
    /// `on_pick` runs after a row's result has been inserted.
    pub fn new(ui: &Rc<Ui>, on_pick: impl Fn() + 'static) -> Rc<HistoryList> {
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search history"));
        search.add_css_class("history-search");
        let list = gtk::ListBox::new();
        list.add_css_class("tape");
        list.add_css_class("history");
        list.set_selection_mode(gtk::SelectionMode::None);
        let empty = gtk::Label::new(Some("Nothing here yet"));
        empty.add_css_class("history-empty");
        list.set_placeholder(Some(&empty));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        scroll.add_css_class("history-scroll");
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("history-box");
        root.append(&search);
        root.append(&scroll);
        let h = Rc::new(HistoryList { root, search, list, rows: RefCell::new(Vec::new()) });

        let (weak_ui, weak_h) = (Rc::downgrade(ui), Rc::downgrade(&h));
        h.list.connect_row_activated(move |_, row| {
            let (Some(ui), Some(h)) = (weak_ui.upgrade(), weak_h.upgrade()) else { return };
            let Some(Some(i)) = h.rows.borrow().get(row.index() as usize).copied() else { return };
            let text = {
                let s = ui.session.borrow();
                s.history.get(i).and_then(|e| s.insertable(e))
            };
            if let Some(text) = text {
                ui.insert_value(&text);
                on_pick();
            }
        });
        let (weak_ui, weak_h) = (Rc::downgrade(ui), Rc::downgrade(&h));
        h.search.connect_search_changed(move |_| {
            if let (Some(ui), Some(h)) = (weak_ui.upgrade(), weak_h.upgrade()) {
                h.fill(&ui);
            }
        });
        h.fill(ui);
        h
    }

    /// Rebuild the rows from the session's history and the search text.
    pub fn fill(&self, ui: &Ui) {
        self.list.remove_all();
        let mut rows = self.rows.borrow_mut();
        rows.clear();
        let query = self.search.text().to_lowercase();
        let s = ui.session.borrow();
        let today = glib::DateTime::now_local().ok();
        let mut last_day = None;
        for (i, e) in s.history.iter().enumerate().rev() {
            if !query.is_empty() && !e.expr.to_lowercase().contains(&query) && !e.display.to_lowercase().contains(&query) {
                continue;
            }
            let when = glib::DateTime::from_unix_local(e.time).ok();
            let day = when.as_ref().map(|d| d.ymd());
            if day != last_day || rows.is_empty() {
                last_day = day;
                let heading = gtk::Label::new(Some(&day_label(when.as_ref(), today.as_ref())));
                heading.set_xalign(0.0);
                heading.add_css_class("history-day");
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(&heading));
                row.set_activatable(false);
                row.set_selectable(false);
                row.set_focusable(false);
                self.list.append(&row);
                rows.push(None);
            }
            let row = Ui::tape_row(e);
            if let (Some(b), Some(d)) = (row.child().and_downcast::<gtk::Box>(), when.as_ref()) {
                let time = gtk::Label::new(d.format("%H:%M").ok().as_deref());
                time.add_css_class("history-time");
                b.prepend(&time);
            }
            self.list.append(&row);
            rows.push(Some(i));
        }
    }
}

/// "Today", "Yesterday", "Mon 15 Dec", or with the year when it is not this one.
fn day_label(when: Option<&glib::DateTime>, today: Option<&glib::DateTime>) -> String {
    let (Some(when), Some(today)) = (when, today) else { return "Earlier".into() };
    let yesterday = today.add_days(-1).ok();
    if when.ymd() == today.ymd() {
        return "Today".into();
    }
    if yesterday.is_some_and(|y| y.ymd() == when.ymd()) {
        return "Yesterday".into();
    }
    let format = if when.year() == today.year() { "%a %e %b" } else { "%a %e %b %Y" };
    when.format(format).map(|s| s.to_string()).unwrap_or_else(|_| "Earlier".into())
}
