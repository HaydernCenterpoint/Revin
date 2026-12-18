use super::*;
use cloud::notifications::{Change, Preferences, State, channels};

struct Row<'a> {
    key: &'a str,
    title: &'a str,
    description: &'a str,
    locked: bool,
    states: [State; 3],
    group: bool,
    expandable: bool,
}

impl Row<'_> {
    fn show(&self, ui: &mut Ui, prefs: &Preferences, change: &mut Option<Change>) -> bool {
        let [inbox, mobile, desktop] = self.states;
        let scope = if self.group { "group" } else { "type" };
        let id = ui.make_persistent_id((scope, self.key));
        let mut expanded = self.expandable && ui.data(|d| d.get_temp(id).unwrap_or(false));
        let stacked = ui.available_width() < 540.;
        let options = [
            (prefs.desktop_push_available, "Desktop", "desktop", desktop),
            (prefs.mobile_push_available, "Mobile", "push", mobile),
        ];
        let mut width = 38.;
        if inbox != State::Off {
            width += options.iter().filter(|opt| opt.0).count() as f32 * 84.;
        }
        if inbox == State::Mixed {
            width += 58.;
        }
        let (row, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), if stacked { 82. } else { 50. }),
            Sense::hover(),
        );
        let mut label = row;
        label.max.y = label.top() + 50.;
        if !stacked {
            label.max.x -= width;
        }
        if self.expandable {
            let response = ui
                .interact(label, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                expanded = !expanded;
                ui.data_mut(|d| d.insert_temp(id, expanded));
            }
            art::chevron(
                ui.painter(),
                label.left_center() + vec2(12., 0.),
                if expanded { Vec2::Y } else { Vec2::X },
                theme::sub(),
            );
        }
        ui.interact(label, id.with("detail"), Sense::hover())
            .on_hover_text(self.description);
        label.min.x += if self.group { 36. } else { 52. };
        settings_row(
            &mut child(ui, label, self.key),
            self.title,
            self.description,
            0.,
        );
        let mut controls = row;
        if stacked {
            controls.min.y += 50.;
        } else {
            controls.min.x = controls.right() - width;
        }
        let mut buttons = child(ui, controls, &format!("{scope}_{}_controls", self.key));
        let mut update = |channel, enabled| {
            *change = Some(Change {
                scope,
                key: self.key.into(),
                channel,
                enabled,
            });
        };
        buttons.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            ui.spacing_mut().icon_width = 16.;
            let switch = ui
                .add_enabled_ui(!self.locked, |ui| {
                    model_picker::toggle_switch(ui, self.key, self.locked || inbox == State::On)
                })
                .inner;
            if switch.on_disabled_hover_text("Always enabled").clicked() {
                update("inbox", inbox != State::On);
            }
            if inbox != State::Off {
                if inbox == State::Mixed {
                    ui.label(RichText::new("Some on").size(13.).color(theme::fg2()));
                }
                for (available, title, channel, state) in options {
                    if available {
                        let mut on = state == State::On;
                        let response = ui.scope(|ui| {
                            if on || state == State::Mixed {
                                let primary = theme::primary();
                                let widgets = &mut ui.visuals_mut().widgets;
                                for style in [
                                    &mut widgets.inactive,
                                    &mut widgets.hovered,
                                    &mut widgets.active,
                                ] {
                                    style.bg_fill = primary;
                                    style.fg_stroke.color = Color32::WHITE;
                                }
                            }
                            let text = RichText::new(title).size(13.).color(theme::fg2());
                            ui.add(
                                Checkbox::new(&mut on, text).indeterminate(state == State::Mixed),
                            )
                        });
                        if response.inner.changed() {
                            update(channel, on);
                        }
                    }
                }
            }
        });
        expanded
    }
}

impl App {
    pub(super) fn account_notifications(&mut self, ui: &mut Ui) {
        let settings = &mut self.cloud.notifications;
        let org = &self.cloud.snap.billing.org_id;
        settings.poll(ui.ctx(), org);
        if settings.failed() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Could not sync notification preferences.");
                if ui.button("Reload").clicked() {
                    settings.load(ui.ctx(), org, None);
                }
                ui.hyperlink_to(
                    "Manage in Devin",
                    format!("{DEVIN_WEB}/settings/notifications"),
                );
            });
        }
        let Some(prefs) = &settings.current else {
            if settings.pending() {
                ui.spinner();
            }
            return;
        };
        if prefs.mobile_push_available && !prefs.mobile_device_registered {
            let banner = Frame::new()
                .fill(theme::surface())
                .inner_margin(Margin::symmetric(14, 9))
                .corner_radius(18);
            banner.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
                    ui.painter().circle_stroke(icon.center(), 6., Stroke::new(1., theme::fg2()));
                    ui.painter().text(icon.center(), Align2::CENTER_CENTER, "i", semi(10.), theme::fg2());
                    let message = "Mobile push needs the Devin mobile app, signed in with notifications allowed.";
                    ui.add(Label::new(message).wrap());
                });
            });
            ui.add_space(32.);
        }
        let mut change = None;
        card_frame()
            .inner_margin(Margin::symmetric(18, 11))
            .fill(theme::desktop_card())
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if settings.pending() || settings.failed() || self.cloud.loading {
                    ui.disable();
                }
                ui.spacing_mut().item_spacing.y = 12.;
                for group in &prefs.groups {
                    let header = Row {
                        key: &group.group,
                        title: &group.name,
                        description: &group.description,
                        locked: group.locked,
                        states: channels(&group.types),
                        group: true,
                        expandable: group.types.len() > 1,
                    };
                    if header.show(ui, prefs, &mut change) {
                        for kind in &group.types {
                            Row {
                                key: &kind.type_key,
                                title: &kind.name,
                                description: &kind.description,
                                locked: kind.locked,
                                states: channels(std::slice::from_ref(kind)),
                                group: false,
                                expandable: false,
                            }
                            .show(ui, prefs, &mut change);
                        }
                    }
                }
            });
        if change.is_some() {
            settings.load(ui.ctx(), org, change);
        }
    }
}
