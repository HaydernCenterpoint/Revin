//! Open sessions next to each other. The active one is the full chat. The others show their
//! messages live, and a click brings the keyboard to them.
use super::*;
use snapicon::Icon;

/// Devin shows up to 8. Raising this needs nothing else.
const MOST: usize = 4;
const NARROWEST: f32 = 320.;

/// Which tabs share the screen, from left to right, and how much of it each one gets.
#[derive(Default)]
pub struct Panes {
    tabs: Vec<u64>,
    shares: Vec<f32>,
}

impl Panes {
    pub fn contains(&self, id: u64) -> bool {
        self.tabs.contains(&id)
    }

    fn even(&mut self) {
        self.shares = vec![1. / self.tabs.len().max(1) as f32; self.tabs.len()];
    }

    /// Puts `id` right of the active tab. `false` when no place is left.
    fn add(&mut self, active: u64, id: u64) -> bool {
        if !self.contains(active) {
            self.tabs = vec![active];
        }
        if !self.contains(id) {
            if self.tabs.len() >= MOST {
                return false;
            }
            let at = self.tabs.iter().position(|tab| *tab == active).unwrap_or(0);
            self.tabs.insert(at + 1, id);
            self.even();
        }
        true
    }

    pub fn remove(&mut self, id: u64) {
        self.keep(|tab| tab != id);
    }

    fn keep(&mut self, open: impl Fn(u64) -> bool) {
        let before = self.tabs.len();
        self.tabs.retain(|tab| open(*tab));
        if self.tabs.len() < 2 {
            self.tabs.clear();
        }
        if self.tabs.len() != before {
            self.even();
        }
    }

    /// The panes that fit into `width`, always with the active one.
    fn fitting(&self, active: u64, width: f32) -> std::ops::Range<usize> {
        let Some(at) = self.tabs.iter().position(|tab| *tab == active) else {
            return 0..0;
        };
        let room = ((width / NARROWEST) as usize).clamp(1, self.tabs.len());
        let start = at.saturating_sub(room - 1).min(self.tabs.len() - room);
        start..start + room
    }

    /// Moves the border after pane `i` by `by`, a share of the visible width.
    fn resize(&mut self, i: usize, by: f32, least: f32) {
        let by = by.clamp(
            (least - self.shares[i]).min(0.),
            (self.shares[i + 1] - least).max(0.),
        );
        self.shares[i] += by;
        self.shares[i + 1] -= by;
    }
}

impl App {
    pub(crate) fn beside(&self, id: u64) -> bool {
        self.desktop.panes.contains(id)
    }

    /// Shows a tab next to the active session.
    pub(crate) fn open_beside(&mut self, id: u64) {
        let active = self.chat.tab_id;
        if id == active || !self.background.iter().any(|tab| tab.chat.tab_id == id && tab.is_session()) {
            self.notice = "Only sessions can be shown side by side.".into();
        } else if !self.chatting || !matches!(self.view, View::Sessions | View::Split) {
            // Nothing is open to put it next to.
            if let Some(index) = self.background_index(Some(id)) {
                self.select_window_tab(index);
            }
        } else if self.desktop.panes.add(active, id) {
            self.goto_view(View::Sessions);
        } else {
            self.notice = format!("Up to {MOST} sessions fit side by side. Remove one first.");
        }
    }

    /// Draws the panes when the active tab is one of several. `false` when it should fill the area.
    pub(crate) fn show_panes(&mut self, ui: &mut Ui, area: Rect) -> bool {
        let active = self.chat.tab_id;
        let mut panes = std::mem::take(&mut self.desktop.panes);
        panes.keep(|id| id == active || self.background.iter().any(|tab| tab.chat.tab_id == id));
        let shown = panes.fitting(active, area.width());
        if shown.len() < 2 || !self.chatting {
            self.desktop.panes = panes;
            return false;
        }
        let total: f32 = panes.shares[shown.clone()].iter().sum();
        let mut edges = vec![area.left()];
        for i in shown.clone() {
            let left = *edges.last().unwrap();
            edges.push(left + area.width() * panes.shares[i] / total);
        }
        let mut chosen = None;
        let mut close = None;
        let pressed = ui
            .input(|i| i.pointer.primary_clicked().then_some(i.pointer.pos).flatten())
            .filter(|_| !Popup::is_any_open(ui.ctx()));
        for (slot, i) in shown.clone().enumerate() {
            let id = panes.tabs[i];
            let r = Rect::from_x_y_ranges(edges[slot]..=edges[slot + 1], area.y_range());
            let mut pane = ui.new_child(UiBuilder::new().id_salt(("pane", id)).max_rect(r));
            pane.set_clip_rect(ui.clip_rect().intersect(r));
            if id == active {
                self.conversation(&mut pane, r);
                continue;
            }
            if self.watched_session(&mut pane, r, id) {
                close = Some(id);
            } else if pressed.is_some_and(|at| r.contains(at)) {
                chosen = Some(id);
            }
        }
        for (slot, i) in shown.clone().enumerate().skip(1) {
            let x = edges[slot];
            let drag = divider(ui, &format!("pane_divider_{slot}"), x, area);
            if drag.dragged()
                && let Some(at) = drag.interact_pointer_pos()
            {
                let scale = total / area.width();
                panes.resize(i - 1, (at.x - x) * scale, NARROWEST * 0.9 * scale);
                ui.ctx().request_repaint();
                chosen = None;
            }
            if drag.double_clicked() {
                panes.even();
            }
            if drag.hovered() {
                chosen = None;
            }
            paint_divider(ui, &drag, x, area);
        }
        if let Some(id) = close {
            panes.remove(id);
        }
        self.desktop.panes = panes;
        if let Some(index) = self.background_index(chosen) {
            self.select_window_tab(index);
        }
        true
    }

    /// A session that is open but does not have the keyboard. Returns whether to take it away.
    fn watched_session(&mut self, ui: &mut Ui, area: Rect, id: u64) -> bool {
        self.backdrop(ui, area);
        let hide_thoughts = self.prefs.desktop.hide_thoughts;
        let Some(tab) = self.background.iter_mut().find(|tab| tab.chat.tab_id == id) else {
            return false;
        };
        let bar = rect(area.min, area.width(), 40.);
        let y = bar.center().y;
        let icon = if tab.chat.is_cloud() { Icon::Cloud } else { Icon::Terminal };
        snapicon::paint(ui.painter(), pos2(bar.left() + 20., y), icon, 13., theme::sub(), 0.);
        let title = pos2(bar.left() + 36., y);
        let font = FontId::proportional(13.);
        centered_label(ui, title, &tab.chat.title, font, theme::fg2(), bar.width() - 76.);
        let slot = Rect::from_center_size(pos2(bar.right() - 20., y), Vec2::splat(26.));
        let close = hit(ui, slot, "pane_close").on_hover_text("Remove from side by side");
        close.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Remove from side by side"));
        art::icon_resp(ui, slot.center(), Icon::Close, 11.5, theme::sub(), &close);

        let margin = ((area.width() - 672.) * 0.5).max(16.);
        let width = area.width() - margin * 2.;
        let reply = rect(pos2(area.left() + margin, area.bottom() - 62.), width, 46.);
        let history = Rect::from_x_y_ranges(area.x_range(), bar.bottom() + 8.0..=reply.top() - 12.);
        chat_markdown::set_folder(ui.ctx(), &tab.folder);
        tab.chat.watch(ui, history, width, hide_thoughts);

        let asks = !tab.chat.permissions.is_empty();
        let edge = if asks { theme::amber() } else { theme::border() };
        ui.painter().rect_filled(reply, 14, theme::desktop_card());
        ui.painter()
            .rect_stroke(reply, 14, Stroke::new(1., edge), StrokeKind::Inside);
        let draft = tab.draft.trim();
        let (text, ink) = if asks {
            ("Needs your answer", theme::amber())
        } else if !draft.is_empty() {
            (draft, theme::fg2())
        } else if tab.transport.is_none() && !tab.chat.asleep {
            ("Disconnected", theme::sub())
        } else {
            ("Click to reply", theme::sub())
        };
        let at = reply.left_center() + vec2(16., 0.);
        centered_label(ui, at, text, FontId::proportional(13.), ink, width - 32.);
        close.clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_open_right_of_the_active_tab_and_close_together() {
        let mut panes = Panes::default();
        assert!(panes.add(1, 2) && panes.add(1, 3) && panes.add(2, 4));
        assert_eq!(panes.tabs, [1, 3, 2, 4]);
        assert!(!panes.add(1, 5));
        assert!(panes.add(1, 4));
        panes.remove(3);
        assert_eq!((panes.tabs.as_slice(), panes.shares.len()), ([1, 2, 4].as_slice(), 3));
        // One pane alone is an ordinary chat.
        panes.keep(|id| id == 4);
        assert!(panes.tabs.is_empty() && panes.shares.is_empty());
        // Opening beside a tab outside the group starts a new group.
        assert!(panes.add(1, 2) && panes.add(9, 8));
        assert_eq!(panes.tabs, [9, 8]);
    }

    #[test]
    fn narrow_windows_keep_the_active_pane() {
        let mut panes = Panes::default();
        assert!(panes.add(1, 4) && panes.add(1, 3) && panes.add(1, 2));
        assert_eq!(panes.tabs, [1, 2, 3, 4]);
        assert_eq!(panes.fitting(3, 2000.), 0..4);
        assert_eq!(panes.fitting(1, 700.), 0..2);
        assert_eq!(panes.fitting(4, 700.), 2..4);
        assert_eq!(panes.fitting(3, 300.), 2..3);
        assert_eq!(panes.fitting(9, 2000.), 0..0);
    }

    #[test]
    fn borders_stop_before_a_pane_gets_too_small() {
        let mut panes = Panes::default();
        panes.add(1, 2);
        panes.resize(0, 0.1, 0.25);
        assert!((panes.shares[0] - 0.6).abs() < 1e-6);
        panes.resize(0, 0.9, 0.25);
        assert!((panes.shares[1] - 0.25).abs() < 1e-6);
        panes.resize(0, -5., 0.25);
        assert!((panes.shares[0] - 0.25).abs() < 1e-6);
        assert!((panes.shares.iter().sum::<f32>() - 1.).abs() < 1e-6);
    }
}
