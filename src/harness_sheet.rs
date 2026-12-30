//! Local planning sheet. Numbers are estimates supplied by the user, not billing telemetry.
use super::*;
use rust_xlsxwriter::{Format, Formula, Workbook, XlsxError};
use serde::{Deserialize, Serialize};
use sessions::leaders::{self, JobAction, Leader, State};

const LIMIT: usize = 500;
const PAGE: usize = 16;
const HEADERS: [&str; 6] = ["Task", "Leader", "Tokens", "USD / 1M", "Est. USD", "Source"];

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TaskRow {
    task: String,
    leader: String,
    tokens: String,
    rate: String,
}

#[derive(Default)]
pub(crate) struct Sheet {
    live: bool,
    selection: Option<(String, String)>,
    attention: bool,
    paste: Option<String>,
    message: String,
    undo: Option<Vec<TaskRow>>,
    page: usize,
    sort: Option<(usize, bool)>,
}

impl TaskRow {
    fn numbers(&self) -> Result<(u64, Option<f64>), &'static str> {
        let tokens = if self.tokens.trim().is_empty() {
            0
        } else {
            self.tokens
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n <= 999_999_999_999_999)
                .ok_or("Tokens must be a non-negative integer with at most 15 digits.")?
        };
        let rate = if self.rate.trim().is_empty() {
            None
        } else {
            Some(
                self.rate
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0. && (tokens as f64 * v).is_finite())
                    .ok_or("Use a non-negative USD rate, e.g. 2.50.")?,
            )
        };
        Ok((tokens, rate))
    }

    fn assignee<'a>(&self, leaders: &'a [Leader]) -> Option<&'a Leader> {
        leaders.iter().find(|leader| leader.id == self.leader)
    }

    fn estimate(&self) -> Option<f64> {
        let (count, rate) = self.numbers().ok()?;
        if self.tokens.trim().is_empty() {
            return None;
        }
        Some(count as f64 * rate? / 1_000_000.)
    }
}

pub(crate) fn parse_rows(text: &str, leaders: &[Leader], room: usize) -> Result<Vec<TaskRow>, String> {
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cells: Vec<_> = line.split('\t').map(str::trim).collect();
        if i == 0 && cells.starts_with(&HEADERS[..2]) {
            continue;
        }
        if line.starts_with('"') && !line.ends_with('"') && !line.contains("\"\t") {
            return Err("Paste single-line tasks only.".into());
        }
        if rows.len() >= room {
            return Err(format!("The sheet holds up to {LIMIT} rows."));
        }
        if cells.len() > 4 || cells[0].is_empty() || cells[0].chars().count() > 32767 {
            return Err(format!("Row {}: paste task, leader, tokens and rate only.", i + 1));
        }
        let mut row = TaskRow {
            task: cells[0].into(),
            ..Default::default()
        };
        if let Some(name) = cells.get(1).filter(|v| !v.is_empty()) {
            row.leader = leaders
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("Row {}: unknown leader {name}.", i + 1))?
                .id
                .clone();
        }
        row.tokens = cells.get(2).copied().unwrap_or_default().into();
        row.rate = cells.get(3).copied().unwrap_or_default().into();
        row.numbers().map_err(|e| format!("Row {}: {e}", i + 1))?;
        rows.push(row);
    }
    if rows.is_empty() {
        return Err("Paste at least one task.".into());
    }
    Ok(rows)
}

fn workbook(rows: &[TaskRow], leaders: &[Leader]) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_formula_result_default("");
    sheet.set_name("Tasks")?.set_freeze_panes(1, 1)?;
    let base = Format::new().set_font_name("Arial");
    let head = base
        .clone()
        .set_bold()
        .set_background_color("#176D5B")
        .set_font_color("#FFFFFF");
    let number = base.clone().set_num_format("#,##0");
    let money = base.clone().set_num_format("$0.0000");
    for (i, label) in HEADERS.iter().enumerate() {
        sheet.set_column_width(i as u16, [58, 22, 18, 16, 18, 24][i])?;
        sheet.write_string_with_format(0, i as u16, *label, &head)?;
    }
    let mut total = 0.;
    let mut tokens = 0u64;
    for (i, row) in rows.iter().enumerate() {
        let n = i as u32 + 1;
        let r = n + 1;
        let (count, rate) = row.numbers().map_err(|e| XlsxError::ParameterError(e.into()))?;
        let cost = row.estimate();
        tokens += count;
        total += cost.unwrap_or_default();
        // Text stays literal even if a task begins with '='.
        sheet.write_string_with_format(n, 0, &row.task, &base)?;
        if let Some(leader) = row.assignee(leaders) {
            sheet.write_string_with_format(n, 1, &leader.name, &base)?;
            sheet.write_string_with_format(
                n,
                5,
                if leader.source.is_empty() {
                    "Devin"
                } else {
                    &leader.source
                },
                &base,
            )?;
        } else if !row.leader.is_empty() {
            sheet.write_string_with_format(n, 1, "Missing leader", &base)?;
        }
        if !row.tokens.trim().is_empty() {
            sheet.write_number_with_format(n, 2, count as f64, &number)?;
        }
        if let Some(rate) = rate {
            sheet.write_number_with_format(n, 3, rate, &money)?;
        }
        let formula = Formula::new(format!("=IF(COUNT(C{r}:D{r})=2,C{r}*D{r}/1000000,\"\")"))
            .set_result(cost.map(|value| value.to_string()).unwrap_or_default());
        sheet.write_formula_with_format(n, 4, formula, &money)?;
    }
    let end = rows.len() as u32 + 1;
    sheet.autofilter(0, 0, end - 1, 5)?;
    sheet.write_string_with_format(end, 0, "Total (priced rows only for USD)", &head)?;
    for (column, letter, value, style) in [
        (2, "C", tokens.to_string(), &number),
        (4, "E", total.to_string(), &money),
    ] {
        let sum = Formula::new(format!("=SUM({letter}2:{letter}{end})")).set_result(value);
        sheet.write_formula_with_format(end, column, sum, style)?;
    }
    sheet.write_string_with_format(
        end + 2,
        0,
        "Revin plan: edit tokens and USD per million in C:D. Estimates only.",
        &base,
    )?;
    sheet.write_string_with_format(
        end + 3,
        0,
        "Source is a snapshot. Blank rates are excluded from estimates.",
        &base,
    )?;
    book.save_to_buffer()
}

impl App {
    pub(crate) fn open_live_job(&mut self, leader: String, id: String) {
        let sheet = &mut self.desktop.sheet;
        sheet.selection = Some((leader, id));
        sheet.live = true;
        sheet.attention = false;
        self.open_settings(account::SettingsTab::Harness);
        settings_ui::open_part(&self.ctx, account::SettingsTab::Harness, "Task sheet");
    }

    fn live_jobs(&mut self, ui: &mut Ui) {
        let mut action = None;
        let sheet = &mut self.desktop.sheet;
        let desks = &self.desktop.desks;
        let mut jobs = Vec::new();
        for leader in &self.prefs.leaders {
            if let Some(crew) = desks.crew(&leader.id) {
                for job in crew.jobs.iter().rev() {
                    if !sheet.attention || job.needs_attention() {
                        jobs.push((leader, job));
                    }
                }
            }
        }
        if jobs.is_empty() {
            ui.label(if sheet.attention {
                "No tasks need attention."
            } else {
                "Tasks appear here when a leader delegates work."
            });
            return;
        }
        let selected = |leader: &Leader, job: &leaders::Job| (leader.id.clone(), leaders::job_id(job).to_owned());
        let width = ui.available_width().max(670.);
        ScrollArea::both().id_salt("live_jobs").max_height(276.).show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            let widths = [width - 473., 118., 154., 133., 68.];
            for index in 0..=jobs.len() {
                let (row, resp) = ui.allocate_exact_size(vec2(width, 38.), Sense::click());
                let mut labels = ["Task", "Leader", "Agent / model", "Status", "Retries"];
                let mut ink = theme::sub();
                let retries;
                let active = if index > 0 {
                    let (leader, job) = jobs[index - 1];
                    let key = selected(leader, job);
                    if resp.clicked() {
                        sheet.selection = Some(key.clone());
                    }
                    retries = job.retries().to_string();
                    labels = [job.title(), &leader.name, job.model(), job.progress(), &retries];
                    ink = if job.stalled() {
                        theme::amber()
                    } else {
                        leaders_page::state_ink(job.state())
                    };
                    sheet.selection.as_ref() == Some(&key)
                } else {
                    false
                };
                let p = ui.painter();
                if active || index == 0 {
                    p.rect_filled(
                        row,
                        5,
                        if active {
                            theme::primary().gamma_multiply(0.13)
                        } else {
                            theme::tint(12)
                        },
                    );
                }
                let mut x = row.left() + 9.;
                for (column, name) in labels.iter().enumerate() {
                    let tint = if index == 0 {
                        theme::sub()
                    } else if column == 3 {
                        ink
                    } else {
                        theme::fg()
                    };
                    centered_label(ui, pos2(x, row.center().y), name, semi(12.), tint, widths[column] - 16.);
                    x += widths[column];
                }
                p.hline(row.x_range(), row.bottom(), Stroke::new(1., theme::border_subtle()));
            }
        });
        let Some(&(leader, job)) = jobs
            .iter()
            .find(|(leader, job)| sheet.selection.as_ref() == Some(&selected(leader, job)))
        else {
            ui.small("Select a task to see its report, checks and recovery history.");
            return;
        };
        ui.add_space(10.);
        ui.label(RichText::new(job.title()).font(semi(14.)));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Session").clicked() {
                action = Some(JobAction::Session);
            }
            if !job.in_cloud() && ui.button("Folder").clicked() {
                action = Some(JobAction::Folder);
            }
            if job.state() == State::Review {
                if !job.in_cloud() && ui.button("Recheck").clicked() {
                    action = Some(JobAction::Check);
                }
                let label = if job.isolated() || job.in_cloud() {
                    "Confirm integrated"
                } else {
                    "Accept result"
                };
                if ui.add_enabled(job.can_accept(), Button::new(label)).clicked() {
                    action = Some(JobAction::Accept);
                }
            }
            if matches!(
                job.state(),
                State::Review | State::Paused | State::Failed | State::Stopped
            ) {
                let label = if job.state() == State::Review {
                    "Request revision"
                } else {
                    "Resume"
                };
                if ui
                    .button(label)
                    .on_hover_text("Requeue on the original source. This can use quota.")
                    .clicked()
                {
                    action = Some(JobAction::Resume);
                }
            }
            if matches!(job.state(), State::Waiting | State::Starting | State::Working) && ui.button("Stop").clicked() {
                action = Some(JobAction::Stop);
            }
        });
        if job.state() == State::Review {
            ui.small(if job.isolated() || job.in_cloud() {
                "Review and integrate the changes yourself before confirming. Revin does not merge them."
            } else {
                "Check the report and test results before accepting. A clean diff is not a passing build."
            });
        }
        ScrollArea::vertical()
            .max_height(200.)
            .id_salt(("job_history", &leader.id, leaders::job_id(job)))
            .show(ui, |ui| {
                ui.label(job.detail());
            });
        if let Some(action) = action {
            let (leader, id) = selected(leader, job);
            self.job_action(&leader, &id, action);
        }
    }

    pub(super) fn task_sheet(&mut self, ui: &mut Ui) {
        let sheet = &mut self.desktop.sheet;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut sheet.live, false, "Plan");
            ui.selectable_value(&mut sheet.live, true, "Live jobs");
            if sheet.live { ui.checkbox(&mut sheet.attention, "Needs attention"); }
        });
        ui.add_space(6.);
        if sheet.live { return self.live_jobs(ui); }
        let rows = &mut self.prefs.desktop.task_rows;
        let sheet = &mut self.desktop.sheet;
        let leaders = &self.prefs.leaders;
        let mut changed = false;
        let mut draft = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(rows.len() < LIMIT, Button::new("+ Task")).clicked() {
                sheet.undo = Some(rows.clone());
                sheet.page = rows.len() / PAGE;
                rows.push(TaskRow::default());
                changed = true;
            }
            if ui.button("Paste from Excel").clicked() {
                sheet.paste.get_or_insert_default();
            }
            if ui.add_enabled(!rows.is_empty(), Button::new("Export .xlsx")).clicked() {
                let result = workbook(rows, leaders);
                match result {
                    Err(error) => sheet.message = error.to_string(),
                    Ok(bytes) => {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Excel workbook", &["xlsx"])
                            .set_file_name("Revin tasks.xlsx")
                            .save_file()
                        {
                            sheet.message = match fs::write(&path, bytes) {
                                Ok(()) => format!("Exported {}", path.display()),
                                Err(error) => error.to_string(),
                            };
                        }
                    }
                }
            }
            if sheet.undo.is_some() && ui.button("Undo row change").clicked() {
                *rows = sheet.undo.take().unwrap();
                changed = true;
            }
        });
        ui.label(
            RichText::new(
                "Est. USD = tokens x rate / 1,000,000. Planning only, not live quota. Draft never sends a message.",
            )
            .color(theme::sub()),
        );
        if let Some(text) = &mut sheet.paste {
            ui.add(
                TextEdit::multiline(text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .hint_text("Paste columns A-D: Task, Leader, Tokens, USD / 1M. Only Task is required."),
            );
            let mut close = false;
            ui.horizontal(|ui| {
                if ui.button("Append rows").clicked() {
                    match parse_rows(text, leaders, LIMIT.saturating_sub(rows.len())) {
                        Ok(add) => {
                            sheet.undo = Some(rows.clone());
                            sheet.page = rows.len() / PAGE;
                            rows.extend(add);
                            changed = true;
                            close = true;
                        }
                        Err(error) => sheet.message = error,
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                    sheet.message.clear();
                }
            });
            if close {
                sheet.paste = None;
            }
        }
        if !sheet.message.is_empty() {
            ui.label(&sheet.message);
        }
        let pages = rows.len().max(1).div_ceil(PAGE);
        sheet.page = sheet.page.min(pages - 1);
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui.add_enabled(sheet.page > 0, Button::new("Previous")).clicked() {
                    sheet.page -= 1;
                }
                ui.label(format!("Page {} of {pages}", sheet.page + 1));
                if ui.add_enabled(sheet.page + 1 < pages, Button::new("Next")).clicked() {
                    sheet.page += 1;
                }
            });
        }
        ui.add_space(8.);
        let mut remove = None;
        let mut sort = None;
        let width = ui.available_width().max(756.);
        ScrollArea::both()
            .max_height((ui.clip_rect().height() - 140.).max(200.))
            .id_salt("sheet_grid")
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                let widths = [36., width - 548., 138., 98., 88., 96., 92.];
                let first = sheet.page * PAGE;
                for i in std::iter::once(0).chain(first + 1..=(first + PAGE).min(rows.len())) {
                    let (r, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
                    let cell = |j: usize| rect(r.min + vec2(widths[..j].iter().sum(), 0.), widths[j], 40.);
                    if i % 2 == 0 {
                        ui.painter().rect_filled(r, 0, theme::tint(if i == 0 { 18 } else { 6 }));
                    }
                    for j in 0..7 {
                        ui.painter()
                            .vline(cell(j).right(), r.y_range(), Stroke::new(1., theme::border_subtle()));
                    }
                    ui.painter()
                        .hline(r.x_range(), r.bottom(), Stroke::new(1., theme::border()));
                    if i == 0 {
                        for (j, title) in [
                            "#",
                            "A   Task",
                            "B   Leader",
                            "C   Tokens",
                            "D   $ / 1M",
                            "E   Est. $",
                            "",
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let selected = sheet.sort.filter(|(col, _)| *col == j);
                            if (1..=5).contains(&j) {
                                let resp = hit(ui, cell(j), title).on_hover_text("Sort rows by this column");
                                ui.painter()
                                    .rect_filled(cell(j), 0, motion::hover_fill(ui.ctx(), &resp, 12));
                                if resp.clicked() {
                                    sort = Some((j, selected.is_some_and(|(_, desc)| !desc)));
                                }
                                if let Some((_, desc)) = selected {
                                    art::chevron(
                                        ui.painter(),
                                        cell(j).right_center() - vec2(10., 0.),
                                        if desc { Vec2::Y } else { -Vec2::Y },
                                        theme::primary(),
                                    );
                                }
                            }
                            centered_label(
                                ui,
                                cell(j).left_center() + vec2(8., 0.),
                                title,
                                semi(12.),
                                theme::fg2(),
                                widths[j] - 14.,
                            );
                        }
                        continue;
                    }
                    let row = &mut rows[i - 1];
                    ui.push_id(("task_row", i), |ui| {
                        ui.painter().text(
                            cell(0).center(),
                            Align2::CENTER_CENTER,
                            i.to_string(),
                            FontId::monospace(12.),
                            theme::sub(),
                        );
                        for (j, value) in [(1, &mut row.task), (3, &mut row.tokens), (4, &mut row.rate)] {
                            let editor = TextEdit::singleline(value)
                                .id_salt(j)
                                .frame(Frame::NONE)
                                .desired_width(widths[j] - 12.);
                            let response = ui.place(cell(j).shrink2(vec2(6., 4.)), editor);
                            focus_outline(ui.painter(), cell(j), 3, &response);
                            if response.changed() {
                                sheet.undo = None;
                                changed = true;
                            }
                        }
                        let assigned = row.assignee(leaders);
                        let name = assigned.map_or(if row.leader.is_empty() { "Unassigned" } else { "Missing" }, |l| {
                            l.name.as_str()
                        });
                        let picker = ui.place(cell(2).shrink2(vec2(4., 5.)), Button::new(short(name, 15)).frame(false));
                        motion::menu(&picker, 230., |ui| {
                            for (id, title) in std::iter::once(("", "Unassigned"))
                                .chain(leaders.iter().map(|l| (l.id.as_str(), l.name.as_str())))
                            {
                                if ui.selectable_label(row.leader == id, title).clicked() {
                                    row.leader = id.into();
                                    sheet.undo = None;
                                    changed = true;
                                    ui.close();
                                }
                            }
                        });
                        let (value, ink) = match row.numbers() {
                            Ok(_) => {
                                if let Some(cost) = row.estimate() {
                                    (format!("{cost:.4}"), theme::primary())
                                } else {
                                    ("-".into(), theme::sub())
                                }
                            }
                            Err(reason) => {
                                ui.interact(cell(5), ui.scope_id().with("error"), Sense::hover())
                                    .on_hover_text(reason);
                                ("#VALUE!".into(), theme::red())
                            }
                        };
                        centered_label(
                            ui,
                            cell(5).left_center() + vec2(7., 0.),
                            &value,
                            FontId::monospace(12.),
                            ink,
                            widths[5] - 12.,
                        );
                        let action = cell(6).left_center();
                        if ui
                            .place(rect(action + vec2(4., -15.), 54., 30.), Button::new("Draft"))
                            .clicked()
                        {
                            draft = Some(row.clone());
                        }
                        if ui
                            .place(rect(action + vec2(61., -15.), 28., 30.), Button::new("x").frame(false))
                            .on_hover_text("Remove row")
                            .clicked()
                        {
                            remove = Some(i - 1);
                        }
                    });
                }
            });
        if let Some((column, descending)) = sort {
            sheet.undo = Some(rows.clone());
            rows.sort_by(|a, b| {
                let cmp = match column {
                    1 => a.task.cmp(&b.task),
                    2 => a
                        .assignee(leaders)
                        .map(|l| &l.name)
                        .cmp(&b.assignee(leaders).map(|l| &l.name)),
                    3 => a.numbers().ok().map(|n| n.0).cmp(&b.numbers().ok().map(|n| n.0)),
                    4 => a
                        .numbers()
                        .ok()
                        .and_then(|n| n.1)
                        .partial_cmp(&b.numbers().ok().and_then(|n| n.1))
                        .unwrap_or(std::cmp::Ordering::Equal),
                    _ => a
                        .estimate()
                        .partial_cmp(&b.estimate())
                        .unwrap_or(std::cmp::Ordering::Equal),
                };
                if descending { cmp.reverse() } else { cmp }
            });
            sheet.sort = sort;
            sheet.page = 0;
            changed = true;
        } else if let Some(i) = remove {
            sheet.undo = Some(rows.clone());
            rows.remove(i);
            changed = true;
        }
        let (mut tokens, mut total, mut priced, mut invalid) = (0u64, 0., 0, 0);
        for row in rows.iter() {
            match row.numbers() {
                Ok((count, _)) => {
                    tokens += count;
                    if let Some(cost) = row.estimate() {
                        total += cost;
                        priced += 1;
                    }
                }
                Err(_) => invalid += 1,
            }
        }
        if rows.is_empty() {
            ui.label("Add a task or paste a range from Excel to start planning.");
        } else if invalid > 0 {
            ui.label(
                RichText::new(format!(
                    "{invalid} invalid rows. Fix #VALUE! cells to calculate totals."
                ))
                .color(theme::red()),
            );
        } else {
            ui.label(
                RichText::new(format!(
                    "{} tasks     {tokens} tokens     ${total:.4} estimated     {priced} priced",
                    rows.len()
                ))
                .font(FontId::monospace(13.)),
            );
        }
        if changed {
            if sort.is_none() {
                sheet.sort = None;
            }
            sheet.message.clear();
            self.save_prefs();
        }
        if let Some(row) = draft {
            if row.task.trim().is_empty() {
                self.desktop.sheet.message = "Enter a task first.".into();
                return;
            }
            if row.leader.is_empty() {
                self.open_new();
                self.goto_view(View::Sessions);
            } else if let Some(leader) = row.assignee(&self.prefs.leaders) {
                let office = leader.office.clone();
                let name = leader.name.clone();
                self.open_leader(&row.leader, false);
                if !self.chatting || self.folder != office || self.view != View::Sessions {
                    self.desktop.sheet.message =
                        format!("Could not open {name}. Check the leader's source and sign-in.");
                    return;
                }
            } else {
                self.desktop.sheet.message = "Choose another leader. This one was removed.".into();
                return;
            }
            if !self.draft.is_empty() {
                self.draft.push('\n');
            }
            self.draft.push_str(&row.task);
            self.focus_prompt = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_paste_resolves_names_and_rejects_partial_imports() {
        let leaders = [Leader {
            id: "lead-a".into(),
            name: "Ada".into(),
            ..Default::default()
        }];
        let rows = parse_rows(
            "Task\tLeader\tTokens\tUSD / 1M\r\nReview\tada\t25000\t2.5\r\nTest",
            &leaders,
            2,
        )
        .unwrap();
        assert_eq!(rows[0].leader, "lead-a");
        assert_eq!(rows[0].numbers(), Ok((25000, Some(2.5))));
        assert_eq!(rows[1].numbers(), Ok((0, None)));
        for input in [
            "OK\nWrong\tMissing",
            "OK\nBad\tAda\t-5",
            "OK\nBad\tAda\t10\tNaN",
            "OK\nBad\tAda\t1\t2\t3",
        ] {
            assert!(parse_rows(input, &leaders, 2).is_err());
        }
        assert!(parse_rows("One\nTwo", &leaders, 1).is_err());
    }

    #[test]
    #[ignore = "writes a workbook for independent formula and cached-value checks"]
    fn sheet_export_preview() {
        let rows = parse_rows(
            "=literal\t\t25000\t2.5\nCheck totals\t\t2000\t10\nUnpriced\t\t800",
            &[],
            LIMIT,
        )
        .unwrap();
        let path = PathBuf::from(std::env::var_os("CHAT_OUT").unwrap()).join("tasks.xlsx");
        fs::write(path, workbook(&rows, &[]).unwrap()).unwrap();
    }
}
