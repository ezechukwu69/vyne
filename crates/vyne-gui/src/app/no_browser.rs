//! Where the window has no web view (Linux): no page is made, so a `browser` element
//! shows its address. The names are `browser.rs`'s, for the code that uses them.

use std::collections::BTreeMap;

use futures::channel::mpsc::UnboundedSender;
use gpui::{App, Div, Window};
use vyne_protocol::{Element, Surface};

pub(super) struct Posted {
    pub surface: u64,
    pub element: u64,
    pub event: &'static str,
    pub value: String,
}

pub(super) struct Pages;

pub(super) fn window_showing(_: &Element, _: u64) -> Option<u64> {
    None
}

impl Pages {
    pub(super) fn new(_: UnboundedSender<Posted>) -> Self {
        Self
    }

    pub(super) fn view(&self, _: u64, _: u64) -> Option<Div> {
        None
    }

    pub(super) fn give_back_keyboard(&self, _: u64, _: u64) {}

    pub(super) fn sync(&mut self, _: &BTreeMap<u64, Surface>, _: &mut Window, _: &mut App) {}
}
