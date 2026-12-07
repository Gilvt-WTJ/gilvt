//! Reordering tabs by dragging them along the tab bar: dropped on a tab, the dragged tab takes that tab's place
//! (the tabs between shift over); dropped past the last tab, it goes to the end. The active tab stays active.

use gpui::{div, prelude::*, px, Context, Window};

use super::{Tab, Workspace};
use crate::theme::{hsla, mix};

/// What a tab drags: its index when the drag started, and its title for the chip under the pointer.
#[derive(Clone)]
pub struct DraggedTab {
    pub index: usize,
    pub title: String,
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::terminal_view::TerminalView::palette(window, cx);
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(hsla(p.ansi[4]))
            .bg(hsla(mix(p.background, p.foreground, 0.1)))
            .text_color(hsla(p.foreground))
            .text_size(px(12.))
            .whitespace_nowrap()
            .shadow_lg()
            .child(self.title.clone())
    }
}

/// Moves tab `from` to index `to` (clamped to the last index); returns the active index afterwards, following
/// the tab that was active. Out-of-range `from` changes nothing.
pub(super) fn move_tab(tabs: &mut Vec<Tab>, active: usize, from: usize, to: usize) -> usize {
    if from >= tabs.len() {
        return active;
    }
    let to = to.min(tabs.len() - 1);
    if from == to {
        return active;
    }
    let active_id = tabs.get(active).map(|t| t.id);
    let tab = tabs.remove(from);
    tabs.insert(to, tab);
    active_id.and_then(|id| tabs.iter().position(|t| t.id == id)).unwrap_or(active)
}

impl Workspace {
    pub(super) fn drop_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.active = move_tab(&mut self.tabs, self.active, from, to);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::move_tab;
    use crate::pane_tree::PaneTree;
    use crate::workspace::Tab;

    fn tabs(n: u64) -> Vec<Tab> {
        (1..=n).map(|p| Tab::new(PaneTree::new(p), p)).collect()
    }

    fn order(tabs: &[Tab]) -> Vec<u64> {
        tabs.iter().map(|t| t.focused).collect()
    }

    #[test]
    fn third_to_first() {
        let mut t = tabs(4);
        let active = move_tab(&mut t, 0, 2, 0);
        assert_eq!(order(&t), [3, 1, 2, 4]);
        assert_eq!(active, 1, "the active tab (pane 1) followed its tab");
    }

    #[test]
    fn first_to_third_and_past_the_end() {
        let mut t = tabs(4);
        let active = move_tab(&mut t, 0, 0, 2);
        assert_eq!(order(&t), [2, 3, 1, 4]);
        assert_eq!(active, 2, "the dragged tab was active and stays active");
        let active = move_tab(&mut t, active, 0, usize::MAX);
        assert_eq!(order(&t), [3, 1, 4, 2]);
        assert_eq!(active, 1);
    }

    #[test]
    fn same_place_or_bad_index_changes_nothing() {
        let mut t = tabs(3);
        assert_eq!(move_tab(&mut t, 1, 1, 1), 1);
        assert_eq!(move_tab(&mut t, 1, 5, 0), 1);
        assert_eq!(order(&t), [1, 2, 3]);
    }
}
