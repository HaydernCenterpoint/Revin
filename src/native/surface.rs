use super::{Command, Content, Frame, Menu, Output, Row, SendTarget, Status, View};
use gpui_kit::component::{Disableable, RopeExt};
use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, Selectable, Sizable, StyledExt, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
        tab::{Tab, TabBar},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{sync::Arc, time::Duration};

fn model_logo(label: &str) -> Option<Arc<gpui_kit::Image>> {
    let bytes = crate::model_picker::logo_bytes("", label)?;
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<&'static [u8], Arc<gpui_kit::Image>>> = Default::default();
    }
    Some(CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry(bytes)
            .or_insert_with(|| Arc::new(gpui_kit::Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
            .clone()
    }))
}

impl Surface {
    fn project(&self, group: &super::Project, cx: &App) -> AnyElement {
        let id = group.id;
        let open = !group.collapsed;
        let output = self.output.clone();
        let scroll = output.clone();
        let icon = if group.pinned {
            IconName::StarFill
        } else if open {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        let label = format!("{} · {} sessions", group.name, group.count);
        let ink = if open || group.selected {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground
        };
        let row = h_flex()
            .w_full()
            .gap_2()
            .text_sm()
            .text_color(ink)
            .child(Icon::new(icon).small())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(group.name.clone()),
            )
            .when(group.collapsed && (group.running || group.unread), |el| {
                el.child(div().size_2().rounded_full().bg(if group.running {
                    cx.theme().success
                } else {
                    cx.theme().primary
                }))
            })
            .child(div().text_xs().child(group.count.to_string()));
        div()
            .size_full()
            .bg(cx.theme().sidebar)
            .on_scroll(move |event, _, _| {
                scroll.send(Command::ScrollProjects(
                    event.delta.pixel_delta(px(24.)).y.as_f32(),
                ))
            })
            .child(
                Button::new(("project", id.value()))
                    .ghost()
                    .small()
                    .size_full()
                    .selected(group.selected && group.collapsed)
                    .aria_expanded(open)
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(row)
                    .on_click(move |_, _, _| output.send(Command::ToggleProject(id, open))),
            )
            .into_any_element()
    }

    fn sessions(
        &self,
        list: bool,
        rows: Arc<Vec<Row>>,
        width: f32,
        zoom: f32,
        cx: &App,
    ) -> AnyElement {
        let mut groups: Vec<_> = Status::ALL
            .into_iter()
            .filter_map(|status| {
                let indices: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.status == status)
                    .map(|(i, _)| i)
                    .collect();
                (!indices.is_empty()).then_some((status, indices))
            })
            .collect();
        if list {
            let order: Vec<_> = groups.into_iter().flat_map(|(_, group)| group).collect();
            let output = self.output.clone();
            return uniform_list("session-list", order.len(), move |range, _, cx| {
                range
                    .map(|ix| {
                        let row = &rows[order[ix]];
                        h_flex()
                            .w_full()
                            .h_12()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .w_32()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(row.status.label()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(session_button(row, &output, true, cx)),
                            )
                    })
                    .collect()
            })
            .size_full()
            .into_any_element();
        }
        // A lone session beside a long queue should consume one row, not an entire column.
        let mut page = v_flex().size_full().gap_2();
        if groups.len() == 2
            && groups.iter().any(|(_, ids)| ids.len() >= 6)
            && let Some(ix) = groups.iter().position(|(_, ids)| ids.len() == 1)
        {
            let (status, ids) = groups.remove(ix);
            let out = self.output.clone();
            let shortcut = Button::new("single-status")
                .ghost()
                .small()
                .label(format!("{}  1", status.label()))
                .icon(match status {
                    Status::Done => IconName::CircleCheck,
                    Status::Running => IconName::LoaderCircle,
                    Status::Review => IconName::BookOpen,
                    Status::Draft => IconName::FileText,
                    Status::Recent => IconName::Calendar,
                })
                .tooltip(format!("Show only {}", status.label()))
                .on_click(move |_, _, _| out.send(Command::Filter(status)));
            page = page.child(
                h_flex()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded_lg()
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex_shrink_0()
                    .child(shortcut)
                    .child(div().flex_1().min_w_0().child(session_button(
                        &rows[ids[0]],
                        &self.output,
                        true,
                        cx,
                    ))),
            );
        }
        let counts: Vec<_> = groups.iter().map(|(_, ids)| ids.len()).collect();
        let widths = crate::board::column_widths(width, &counts);
        let mut board = h_flex()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .w_full()
            .id("session-board")
            .gap(px(16. * zoom))
            .overflow_x_scroll();
        for ((status, indices), width) in groups.into_iter().zip(widths) {
            let n = indices.len();
            let per_row = ((width / 315.).floor() as usize).clamp(1, 4).min(n);
            let output = self.output.clone();
            let ink = match status {
                Status::Done => cx.theme().success,
                Status::Running => cx.theme().primary,
                Status::Review => cx.theme().warning,
                _ => cx.theme().muted_foreground,
            };
            let group_id = status as usize;
            let header = h_flex()
                .h_9()
                .gap_2()
                .mb_2()
                .px_1()
                .flex_shrink_0()
                .child(div().size_2().rounded_full().bg(ink))
                .child(div().text_sm().font_semibold().child(status.label()))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(n.to_string()),
                )
                .child(div().flex_1())
                .child(
                    Button::new(("isolate", group_id))
                        .ghost()
                        .small()
                        .icon(IconName::Search)
                        .tooltip(format!("Show only {} in List", status.label()))
                        .accessibility_label(format!("Filter to {}", status.label()))
                        .on_click(move |_, _, _| output.send(Command::Filter(status))),
                );
            let output = self.output.clone();
            let cards = rows.clone();
            let grid = uniform_list(
                ("cards", group_id),
                n.div_ceil(per_row),
                move |range, _, cx| {
                    range
                        .map(|ix| {
                            let mut line = h_flex().w_full().gap_2().pb_2().items_stretch();
                            for col in 0..per_row {
                                let mut cell = div().flex_1().min_w_0();
                                if let Some(&index) = indices.get(ix * per_row + col) {
                                    cell = cell.child(session_button(
                                        &cards[index],
                                        &output,
                                        false,
                                        cx,
                                    ));
                                }
                                line = line.child(cell);
                            }
                            line
                        })
                        .collect()
                },
            )
            .flex_1()
            .min_h_0()
            .w_full();
            board = board.child(
                v_flex()
                    .w(px(width * zoom))
                    .flex_shrink_0()
                    .h_full()
                    .child(header)
                    .child(grid),
            );
        }
        page.child(board)
            .with_animation(
                "board-enter",
                Animation::new(Duration::from_millis(170)),
                |el, t| el.opacity(0.7 + 0.3 * t),
            )
            .into_any_element()
    }
}

fn session_button(row: &Row, output: &Output, compact: bool, cx: &App) -> impl IntoElement {
    let output = output.clone();
    let id = row.id.clone();
    let title = row.title.clone();
    let t = cx.theme();
    let icon = match id {
        crate::Selection::Remote(_) => IconName::SquareTerminal,
        crate::Selection::Aicore(_) => IconName::Bot,
        crate::Selection::Cloud(_) => IconName::Globe,
        crate::Selection::Draft(_) => IconName::FileText,
    };
    let info = [row.space.as_str(), row.source, row.detail.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let caption = h_flex()
        .min_w_0()
        .gap_1()
        .text_size(rems(0.82))
        .text_color(t.muted_foreground)
        .child(Icon::new(icon).xsmall())
        .child(div().flex_1().truncate().child(info.clone()))
        .when_some(row.pr.clone(), |el, pr| {
            el.child(div().text_color(t.primary).child(format!("PR {pr}")))
        });
    let heading = h_flex()
        .gap_1()
        .min_w_0()
        .text_size(rems(0.92))
        .font_medium()
        .when(row.unread, |el| {
            el.child(div().size_2().rounded_full().bg(t.primary))
        })
        .when(row.pinned, |el| {
            el.child(Icon::new(IconName::StarFill).xsmall().text_color(t.warning))
        })
        .child(div().flex_1().min_w_0().truncate().child(title.clone()));
    Button::new(SharedString::from(format!("session-{id:?}")))
        .ghost()
        .w_full()
        .when(compact, |button| button.h_10().px_2())
        .when(!compact, |button| {
            button
                .h_16()
                .px_3()
                .rounded_lg()
                .bg(t.secondary)
                .border_1()
                .border_color(t.border)
        })
        .selected(row.selected)
        .accessibility_label(format!("{title}, {info}"))
        .tooltip(format!("{title} · {info}"))
        .child(
            v_flex()
                .w_full()
                .min_w_0()
                .when(!compact, |el| el.gap_1())
                .child(heading)
                .child(caption),
        )
        .on_click(move |_, _, _| output.send(Command::Open(id.clone(), title.clone())))
}

pub(super) struct Surface {
    pub(super) runtime: super::window::Runtime,
    pub(super) output: Output,
    pub(super) frame: Option<Frame>,
    pub(super) editor: Entity<TextareaState>,
    tab: Option<u64>,
    revision: u64,
    submit: bool,
    _input: Subscription,
}

impl Surface {
    pub(super) fn new(
        runtime: super::window::Runtime,
        output: Output,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true));
        let subscription =
            cx.subscribe_in(&editor, window, |this: &mut Self, state, event, _, cx| {
                let Some(tab) = this.tab else { return };
                let command = match event {
                    InputEvent::Change => {
                        this.revision += 1;
                        Command::Edit(tab, this.revision, state.read(cx).value().to_string())
                    }
                    InputEvent::Focus => Command::Focus(tab, true),
                    InputEvent::Blur => Command::Focus(tab, false),
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } if this.submit => Command::Enter(tab),
                    _ => return,
                };
                this.output.send(command);
            });
        Self {
            runtime,
            output,
            frame: None,
            editor,
            tab: None,
            revision: 0,
            submit: true,
            _input: subscription,
        }
    }

    pub(super) fn apply(&mut self, frame: Frame, window: &mut Window, cx: &mut Context<Self>) {
        if self.frame.as_ref().is_some_and(|prev| {
            (prev.theme, prev.zoom, prev.contrast) != (frame.theme, frame.zoom, frame.contrast)
        }) {
            let theme = frame.theme;
            let zoom = frame.zoom;
            let contrast = frame.contrast;
            window.on_next_frame(move |_, cx| {
                apply_theme_values(theme, zoom, contrast, cx);
            });
        }
        let mut active = false;
        for region in &frame.regions {
            if let Content::Prompt {
                tab,
                value,
                hint,
                submit,
                revision,
                ..
            } = &region.content
            {
                active = true;
                let changed_tab = self.tab != Some(*tab);
                if changed_tab {
                    self.revision = *revision;
                }
                self.tab = Some(*tab);
                self.submit = *submit;
                self.editor.update(cx, |editor, cx| {
                    // Acknowledgements from the host must never replace a newer keystroke.
                    if *revision >= self.revision
                        && (changed_tab || editor.value().as_ref() != value.as_str())
                    {
                        editor.set_value(value.clone(), window, cx);
                        if frame.focus {
                            let end = editor.text().offset_to_position(value.len());
                            editor.set_cursor_position(end, window, cx);
                        }
                    }
                    if editor.presentation().placeholder().as_ref() != hint.as_str() {
                        editor.set_placeholder(hint.clone(), window, cx);
                    }
                    editor.set_submit_on_enter(*submit, cx);
                    if frame.focus {
                        editor.focus(window, cx);
                    }
                });
            }
        }
        if !active && !frame.regions.is_empty() {
            self.tab = None;
        }
        self.frame = Some(frame);
    }

    fn navigation(
        &self,
        active: View,
        desktop: bool,
        alerts: bool,
        theme_id: crate::theme::ThemeId,
        bounds: crate::ui::Rect,
    ) -> AnyElement {
        let mut items = vec![
            (
                "home",
                "Home",
                IconName::LayoutDashboard,
                Command::Home,
                active == View::Sessions,
            ),
            (
                "bots",
                "Bots",
                IconName::Bot,
                Command::Bots,
                active == View::Bots,
            ),
        ];
        if desktop {
            items.push((
                "search",
                "Search",
                IconName::Search,
                Command::Palette,
                false,
            ));
            items.push((
                "security",
                "Security",
                IconName::CircleCheck,
                Command::Security,
                active == View::Security,
            ));
        } else {
            items.push((
                "sessions",
                "Sessions",
                IconName::PanelLeft,
                Command::Board,
                active == View::Board,
            ));
            items.push((
                "review",
                "Review",
                IconName::BookOpen,
                Command::Review,
                active == View::Review,
            ));
            items.push((
                "automation",
                "Automations",
                IconName::Calendar,
                Command::Automations,
                active == View::Settings,
            ));
        }
        items.push((
            "inbox",
            if desktop { "Notifications" } else { "Inbox" },
            IconName::Bell,
            Command::Inbox,
            false,
        ));
        let height = bounds.height() / items.len() as f32;
        let compact = bounds.width() < 160.;
        let gap = if height < 31. { 0.08 } else { 0.38 };
        let menu = SidebarMenu::new()
            .gap(rems(gap))
            .children(
                items
                    .into_iter()
                    .map(|(id, label, icon, action, selected)| {
                        let output = self.output.clone();
                        SidebarMenuItem::new(label)
                            .id(id)
                            .icon(icon)
                            .active(selected)
                            .when(id == "inbox" && alerts, |item| {
                                item.suffix(|_, cx| {
                                    div().size_2().rounded_full().bg(cx.theme().primary)
                                })
                            })
                            .on_click(move |_, _, _| output.send(action.clone()))
                    }),
            );
        let bg = color32_to_hsla(if desktop {
            crate::theme::window_bar_for(theme_id)
        } else {
            theme_id.palette().chrome
        });
        Sidebar::new("navigation")
            .w_full()
            .h_full()
            .bg(bg)
            .border_r_0()
            .collapsed(compact)
            .child(menu)
            .into_any_element()
    }

    fn home(&self, draft: bool, target: SendTarget, width: f32, cx: &App) -> AnyElement {
        let narrow = width < 422.;
        let dark = cx.theme().is_dark() || crate::theme::classic_horizon();
        let controls = [
            ("Cloud", IconName::Globe, SendTarget::Cloud, "Run in Devin Cloud"),
            ("Local", IconName::SquareTerminal, SendTarget::Local, "Run on this machine"),
        ];
        let (track_bg, track_border, active_bg, active_border, hover_bg): (Hsla, Hsla, Hsla, Hsla, Hsla) = if dark {
            (
                rgba(0x12161ee0).into(),
                rgba(0xffffff24).into(),
                rgba(0x283244f2).into(),
                rgba(0x5b9aff73).into(),
                rgba(0xffffff14).into(),
            )
        } else {
            (
                cx.theme().secondary,
                cx.theme().border,
                cx.theme().background,
                cx.theme().border,
                rgba(0x0000000d).into(),
            )
        };
        let selector = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .p_0p5()
            .rounded_lg()
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .children(controls.iter().enumerate().map(|(ix, (label, icon, item_target, tip))| {
                let active = target == *item_target;
                let out = self.output.clone();
                let next_target = *item_target;
                let icon_color = if active {
                    cx.theme().primary
                } else {
                    cx.theme().muted_foreground
                };
                let text_color = if active {
                    if dark { Hsla::from(rgba(0xf8fafcff)) } else { cx.theme().foreground }
                } else {
                    cx.theme().muted_foreground
                };
                let content = h_flex()
                    .items_center()
                    .gap_1p5()
                    .child(Icon::new(icon.clone()).xsmall().text_color(icon_color))
                    .when(!narrow, |el| {
                        el.child(div().text_xs().font_medium().text_color(text_color).child(*label))
                    });
                Button::new(("home-target", ix))
                    .ghost()
                    .xsmall()
                    .h_7()
                    .px_2p5()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { active_border } else { transparent_black() })
                    .bg(if active { active_bg } else { transparent_black() })
                    .when(!active, |btn| btn.hover(move |style| style.bg(hover_bg)))
                    .accessibility_label(*label)
                    .tooltip(*tip)
                    .child(content)
                    .on_click(move |_, _, _| out.send(Command::Target(next_target)))
            }));
        h_flex()
            .size_full()
            .justify_between()
            .gap_2()
            .when(!crate::theme::classic_horizon(), |el| el.bg(cx.theme().background))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xl()
                    .font_semibold()
                    .child(if draft { "Draft" } else { "New session" }),
            )
            .child(h_flex().flex_shrink_0().child(selector))
            .into_any_element()
    }

    fn recent(&self, total: usize, rows: &[Row], cx: &App) -> AnyElement {
        let output = self.output.clone();
        let head = h_flex()
            .justify_between()
            .px_2()
            .h_8()
            .child(div().font_semibold().child("Recent sessions"))
            .child(
                Button::new("recent-all")
                    .ghost()
                    .xsmall()
                    .label(format!("View all ({total})"))
                    .on_click(move |_, _, _| output.send(Command::AllSessions)),
            );
        v_flex()
            .size_full()
            .bg(cx.theme().secondary)
            .text_sm()
            .child(head)
            .children(
                rows.iter()
                    .map(|row| session_button(row, &self.output, true, cx)),
            )
            .into_any_element()
    }

    fn menu_button(
        &self,
        popup: crate::ui::Id,
        kind: Menu,
        label: &str,
        width: f32,
        cx: &App,
    ) -> AnyElement {
        let output = self.output.clone();
        let icon = match kind {
            Menu::Add => IconName::Plus,
            Menu::Slash => IconName::SquareTerminal,
            Menu::Mode => IconName::Settings2,
            Menu::Folder => IconName::Folder,
            Menu::Model => IconName::Cpu,
            Menu::Agent | Menu::SendOptions => IconName::ChevronDown,
        };
        let show_label =
            width > 56. && !matches!(kind, Menu::Add | Menu::Slash | Menu::SendOptions);
        let model_img = if kind == Menu::Model {
            model_logo(label)
        } else {
            None
        };
        let text = label.to_owned();
        let name = match kind {
            Menu::Mode => format!("Permission mode · {label}"),
            Menu::Model => format!("Choose model · {label}"),
            Menu::Agent => format!("Choose agent · {label}"),
            _ => text.clone(),
        };
        let bg = if kind == Menu::Agent {
            cx.theme().background
        } else {
            cx.theme().secondary
        };
        let button = Button::new(("composer-menu", popup.value()))
            .ghost()
            .small()
            .compact()
            .size_full()
            .accessibility_label(name.clone())
            .tooltip(name)
            .when(kind == Menu::Agent, |button| button.bg(cx.theme().muted))
            .when_some(model_img.clone(), |button, image| {
                button.child(img(image).size_4().flex_shrink_0())
            })
            .when(model_img.is_none() && (!show_label || kind != Menu::Agent), |button| {
                button.icon(icon)
            })
            .when(show_label, |button| {
                button.child(div().min_w_0().truncate().child(text))
            })
            .when(show_label && kind == Menu::Agent, |button| {
                button.child(Icon::new(IconName::ChevronDown).xsmall())
            })
            .on_click(move |_, _, _| output.send(Command::Menu(popup)));
        div().size_full().bg(bg).child(button).into_any_element()
    }

}

impl Surface {
    pub(super) fn slots(&self, mut root: Div, cx: &App) -> Div {
        let Some(frame) = &self.frame else {
            return root;
        };
        for region in &frame.regions {
            let r = region.rect;
            // The outer rectangles are measured by the host in logical points. Use rem within them.
            let mut slot = div()
                .absolute()
                .left(px(r.left() * frame.zoom))
                .top(px(r.top() * frame.zoom))
                .w(px(r.width() * frame.zoom))
                .h(px(r.height() * frame.zoom))
                .overflow_hidden();
            let content = match &region.content {
                Content::Layout(list) => {
                    let output = self.output.clone();
                    h_flex()
                        .size_full()
                        .bg(cx.theme().background)
                        .child(
                            TabBar::new("layout")
                                .segmented()
                                .small()
                                .selected_index(usize::from(*list))
                                .child(
                                    Tab::new()
                                        .prefix(Icon::new(IconName::LayoutDashboard).xsmall())
                                        .label("Board"),
                                )
                                .child(
                                    Tab::new()
                                        .prefix(Icon::new(IconName::FileText).xsmall())
                                        .label("List"),
                                )
                                .on_click(move |ix, _, _| output.send(Command::Layout(*ix == 1))),
                        )
                        .into_any_element()
                }
                Content::Project(group) => self.project(group, cx),
                Content::Menu { popup, kind, label } => {
                    self.menu_button(*popup, *kind, label, r.width(), cx)
                }
                Content::Send {
                    tab,
                    id,
                    stop,
                    enabled,
                } => {
                    let output = self.output.clone();
                    let command = Command::Send(*tab, *id, *stop);
                    let tip = if *stop { "Stop" } else { "Send" };
                    div()
                        .size_full()
                        .bg(cx.theme().secondary)
                        .child(
                            Button::new(("send", id.value()))
                                .primary()
                                .small()
                                .size_full()
                                .rounded_full()
                                .icon(if *stop {
                                    IconName::Square
                                } else {
                                    IconName::ArrowUp
                                })
                                .disabled(!enabled)
                                .tooltip(tip)
                                .accessibility_label(tip)
                                .on_click(move |_, _, _| output.send(command.clone())),
                        )
                        .into_any_element()
                }
                Content::Navigation {
                    active,
                    desktop,
                    alerts,
                } => self.navigation(*active, *desktop, *alerts, frame.theme, r),
                Content::Home { draft, target } => self.home(*draft, *target, r.width(), cx),
                Content::Prompt { bot, .. } => div()
                    .size_full()
                    .bg(if *bot {
                        cx.theme().popover
                    } else {
                        cx.theme().secondary
                    })
                    .child(
                        Textarea::new(&self.editor)
                            .appearance(false)
                            .bordered(false)
                            .h(relative(1.))
                            .w_full()
                            .aria_label(if *bot { "Message bot" } else { "Message Devin" }),
                    )
                    .into_any_element(),
                Content::Sessions { list, rows } => {
                    self.sessions(*list, rows.clone(), r.width(), frame.zoom, cx)
                }
                Content::Recent { total, rows } => self.recent(*total, rows, cx),
            };
            if matches!(
                region.content,
                Content::Home { .. } | Content::Recent { .. }
            ) {
                let output = self.output.clone();
                slot = slot.on_scroll(move |event, _, _| {
                    output.send(Command::Scroll(event.delta.pixel_delta(px(24.)).y.as_f32()))
                });
            }
            let clip = region.clip;
            slot = slot
                .left(px((r.left() - clip.left()) * frame.zoom))
                .top(px((r.top() - clip.top()) * frame.zoom));
            root = root.child(
                div()
                    .absolute()
                    .left(px(clip.left() * frame.zoom))
                    .top(px(clip.top() * frame.zoom))
                    .w(px(clip.width() * frame.zoom))
                    .h(px(clip.height() * frame.zoom))
                    .overflow_hidden()
                    .child(slot.child(content)),
            );
        }
        root
    }
}

fn color32_to_hsla(c: crate::ui::Color32) -> Hsla {
    Hsla::from(Rgba {
        r: c.r() as f32 / 255.,
        g: c.g() as f32 / 255.,
        b: c.b() as f32 / 255.,
        a: 1.,
    })
}

pub(super) fn apply_theme_values(
    theme_id: crate::theme::ThemeId,
    zoom: f32,
    contrast: bool,
    cx: &mut App,
) {
    let p = theme_id.palette();
    Theme::change(
        if p.light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    let color = color32_to_hsla;
    Theme::update(cx, |theme| {
        theme.font_size = px(15. * zoom);
        let t = &mut theme.colors;
        t.background = color(p.bg);
        t.foreground = color(if contrast { crate::theme::fg() } else { p.fg });
        t.secondary = color(p.surface);
        t.secondary_foreground = t.foreground;
        t.muted = color(p.surface_alt);
        t.muted_foreground = color(if contrast { p.fg } else { p.sub });
        t.popover = color(crate::theme::desktop_card());
        t.popover_foreground = t.foreground;
        t.primary = color(p.primary);
        t.primary_hover = color(p.accent);
        t.primary_active = t.primary;
        t.primary_foreground = color(p.on_primary);
        t.tab_bar_segmented = t.muted;
        t.tab_active = t.secondary;
        t.tab_active_foreground = t.foreground;
        t.tab_foreground = t.muted_foreground;
        t.ring = t.primary;
        t.border = t.foreground.opacity(if contrast { 0.60 } else { 0.12 });
        t.sidebar = color(p.chrome);
        t.sidebar_foreground = t.foreground;
        t.sidebar_border = t.border;
        t.sidebar_accent = if theme_id == crate::theme::ThemeId::DesktopDark {
            t.foreground.opacity(0.10)
        } else {
            t.primary.opacity(if p.light { 0.12 } else { 0.20 })
        };
        t.sidebar_accent_foreground = t.foreground;
        t.list_hover = t.foreground.opacity(0.06);
        t.list_active = t.sidebar_accent;
    });
}
