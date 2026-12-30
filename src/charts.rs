//! Charts in messages, from a fenced `chart` block with JSON in the shape of Chart.js.
use super::*;
use serde_json::Value;

/// More series than this cannot be told apart by color.
const SERIES: usize = 8;
const HEIGHT: f32 = 240.;
const MOST_POINTS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bar,
    /// Bars that grow to the right, for long names.
    Rows,
    Line,
    Area,
    Pie,
    Scatter,
}

#[derive(Debug, PartialEq)]
struct Series {
    name: String,
    /// The second value is the place on the x axis, for scatter charts.
    values: Vec<Option<f64>>,
    xs: Vec<f64>,
    line: bool,
}

#[derive(Debug, PartialEq)]
pub struct Chart {
    kind: Kind,
    pub title: String,
    labels: Vec<String>,
    series: Vec<Series>,
    stacked: bool,
    unit: String,
}

/// The same order everywhere, so a series keeps its color. Checked for color blindness.
pub fn colors() -> [Color32; SERIES] {
    let list: [u32; SERIES] = if theme::is_light() {
        [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647]
    } else {
        [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263]
    };
    list.map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8))
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        Value::Array(lines) => lines.iter().map(text).collect::<Vec<_>>().join(" "),
        other => other.to_string(),
    }
}

fn number(value: &Value) -> Option<f64> {
    let value = value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())?;
    value.is_finite().then_some(value)
}

pub fn is_chart(language: &str) -> bool {
    matches!(language.to_ascii_lowercase().as_str(), "chart" | "chartjs" | "chart.js" | "chart-json")
}

/// `None` when it is not a chart that can be drawn. The JSON is shown then.
pub fn parse(source: &str) -> Option<Chart> {
    let root: Value = serde_json::from_str(source).ok()?;
    let options = &root["options"];
    let mut kind = match root["type"].as_str()?.to_ascii_lowercase().as_str() {
        "bar" | "column" => Kind::Bar,
        "horizontalbar" | "barh" => Kind::Rows,
        "line" => Kind::Line,
        "area" => Kind::Area,
        "pie" | "doughnut" | "donut" => Kind::Pie,
        "scatter" => Kind::Scatter,
        _ => return None,
    };
    if kind == Kind::Bar && options["indexAxis"] == "y" {
        kind = Kind::Rows;
    }
    let data = &root["data"];
    let list = |value: &Value| value.as_array().map(|all| all.iter().map(text).collect::<Vec<_>>());
    let mut labels = list(&data["labels"]).or_else(|| list(&root["labels"])).unwrap_or_default();
    let sets = [&data["datasets"], &data["series"], &root["datasets"], &root["series"]].into_iter().find_map(Value::as_array);
    let mut series = Vec::new();
    let scatter = kind == Kind::Scatter;
    let read = |name: String, points: &[Value], line: bool, labels: &mut Vec<String>| {
        let mut set = Series { name, values: Vec::new(), xs: Vec::new(), line };
        for (i, point) in points.iter().take(MOST_POINTS).enumerate() {
            let y = if point.is_object() {
                number(&point["y"]).or_else(|| number(&point["value"]))
            } else {
                number(point)
            };
            let x = &point["x"];
            set.xs.push(number(x).unwrap_or(i as f64));
            let name = [&point["label"], &point["name"], x].into_iter().map(text).find(|name| !name.is_empty());
            if labels.len() == i && !scatter {
                labels.push(name.unwrap_or_else(|| (i + 1).to_string()));
            }
            set.values.push(y);
        }
        set
    };
    if let Some(sets) = sets {
        for set in sets {
            let points = set["data"].as_array().or_else(|| set["values"].as_array())?;
            let name = [&set["label"], &set["name"]].into_iter().map(text).find(|name| !name.is_empty()).unwrap_or_default();
            if kind == Kind::Line && set["fill"].as_bool() == Some(true) && sets.len() == 1 {
                kind = Kind::Area;
            }
            series.push(read(name, points, set["type"] == "line", &mut labels));
        }
    } else {
        series.push(read(String::new(), data.as_array()?, false, &mut labels));
    }
    if series.len() > SERIES || !series.iter().any(|set| set.values.iter().any(Option::is_some)) {
        return None;
    }
    if kind == Kind::Pie {
        series.truncate(1);
        let values = &mut series[0].values;
        if values.iter().flatten().any(|v| *v < 0.) || values.iter().flatten().sum::<f64>() <= 0. {
            return None;
        }
        if values.len() > SERIES {
            // The small ones share a slice.
            let mut order: Vec<usize> = (0..values.len()).collect();
            order.sort_by(|a, b| values[*b].unwrap_or(0.).total_cmp(&values[*a].unwrap_or(0.)));
            let rest = order.split_off(SERIES - 1).into_iter().filter_map(|i| values[i]).sum::<f64>();
            order.sort_unstable();
            labels = order.iter().map(|i| labels.get(*i).cloned().unwrap_or_default()).chain(["Other".into()]).collect();
            *values = order.iter().map(|i| values[*i]).chain([Some(rest)]).collect();
        }
    }
    let title = [&root["title"], &options["title"]["text"], &options["plugins"]["title"]["text"]]
        .into_iter()
        .find(|title| title.is_string() || title.is_array())
        .map(text)
        .unwrap_or_default();
    let scales = &options["scales"];
    let stacked = [&root["stacked"], &options["stacked"], &scales["y"]["stacked"], &scales["x"]["stacked"]]
        .into_iter()
        .any(|on| on == true);
    let unit = text(&root["unit"]);
    Some(Chart { kind, title, labels, series, stacked: stacked && kind != Kind::Scatter && kind != Kind::Line, unit })
}

/// Round steps that cover the values, starting at zero unless `loose`.
fn ticks(low: f64, high: f64, loose: bool) -> Vec<f64> {
    let (mut low, mut high) = if loose { (low, high) } else { (low.min(0.), high.max(0.)) };
    if high - low < 1e-12 {
        let room = if low == 0. { 1. } else { low.abs() * 0.5 };
        (low, high) = (low - if loose { room } else { 0. }, high + room);
    }
    let raw = (high - low) / 4.;
    let size = 10_f64.powf(raw.log10().floor());
    let step = [1., 2., 2.5, 5., 10.].into_iter().map(|k| k * size).find(|step| *step >= raw * 0.999).unwrap_or(raw);
    let (first, last) = ((low / step + 1e-9).floor() as i64, (high / step - 1e-9).ceil() as i64);
    (first..=last).map(|i| i as f64 * step).collect()
}

fn shown(value: f64) -> String {
    let size = value.abs();
    let (value, unit) = match size {
        s if s >= 1e9 => (value / 1e9, "B"),
        s if s >= 1e6 => (value / 1e6, "M"),
        s if s >= 1e5 => (value / 1e3, "K"),
        _ => (value, ""),
    };
    let digits = if value.abs() >= 100. || value == value.trunc() { 0 } else if value.abs() >= 1. { 2 } else { 4 };
    let number = format!("{value:.digits$}");
    let number = if number.contains('.') { number.trim_end_matches('0').trim_end_matches('.') } else { &number };
    let number = if number == "-0" { "0" } else { number };
    let (sign, body) = number.split_at(usize::from(number.starts_with('-')));
    let whole = body.split('.').next().unwrap_or(body);
    let mut out = sign.to_owned();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + &body[whole.len()..] + unit
}

impl Chart {
    fn with_unit(&self, value: f64) -> String {
        match self.unit.as_str() {
            "" => shown(value),
            "$" | "€" | "£" | "¥" => format!("{}{}", self.unit, shown(value)),
            "%" => format!("{}%", shown(value)),
            unit => format!("{} {unit}", shown(value)),
        }
    }

    fn count(&self) -> usize {
        self.series.iter().map(|set| set.values.len()).max().unwrap_or(0)
    }

    /// Lowest and highest point, with stacks added up.
    fn range(&self) -> (f64, f64) {
        let mut range = (f64::MAX, f64::MIN);
        let mut add = |value: f64| range = (range.0.min(value), range.1.max(value));
        if self.stacked {
            for i in 0..self.count() {
                let all = || self.series.iter().filter(|set| !set.line).filter_map(|set| *set.values.get(i)?);
                add(all().filter(|v| *v < 0.).sum());
                add(all().filter(|v| *v > 0.).sum());
            }
            self.series.iter().filter(|set| set.line).flat_map(|set| set.values.iter().flatten()).for_each(|v| add(*v));
        } else {
            self.series.iter().flat_map(|set| set.values.iter().flatten()).for_each(|v| add(*v));
        }
        range
    }

    pub fn show(&self, ui: &mut Ui) {
        let id = ui.next_auto_id().with("chart");
        // It grows once, when it first shows up.
        let start = ui.input(|i| i.time);
        let start = ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || start));
        let grown = motion::progress(ui.ctx(), ui.input(|i| i.time) - start, 0.55);
        self.legend(ui);
        match self.kind {
            Kind::Pie => self.pie(ui, grown),
            Kind::Rows => self.rows(ui, grown),
            _ => self.plot(ui, grown),
        }
    }

    fn legend(&self, ui: &mut Ui) {
        // The unit is said once, above the numbers it belongs to.
        let unit = if self.kind == Kind::Pie || self.unit == "%" { "" } else { self.unit.as_str() };
        if self.kind == Kind::Pie || self.series.len() < 2 && unit.is_empty() {
            return;
        }
        let font = FontId::proportional(12.);
        let room = ui.available_width();
        let mut at = Vec2::ZERO;
        let mut spots = Vec::new();
        let named = if self.series.len() < 2 { &[] } else { self.series.as_slice() };
        for set in named {
            let wide = (text_width(ui, &set.name, font.clone()) + 32.).min(room);
            if at.x > 0. && at.x + wide > room {
                at = vec2(0., at.y + 20.);
            }
            spots.push(at);
            at.x += wide;
        }
        let (area, _) = ui.allocate_exact_size(vec2(room, at.y + 20.), Sense::hover());
        for (i, (set, at)) in named.iter().zip(spots).enumerate() {
            let from = area.min + at + vec2(0., 10.);
            ui.painter().rect_filled(Rect::from_center_size(from + vec2(5., 0.), vec2(10., 10.)), 3, colors()[i]);
            centered_label(ui, from + vec2(16., 0.), &set.name, font.clone(), theme::fg2(), room - 16.);
        }
        if !unit.is_empty() && area.right() - area.left() - at.x > 90. {
            ui.painter().text(pos2(area.right() - 8., area.bottom() - 10.), Align2::RIGHT_CENTER, unit, font, theme::sub());
        }
        ui.add_space(8.);
    }

    fn plot(&self, ui: &mut Ui, grown: f32) {
        let small = FontId::proportional(11.);
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        let p = ui.painter().with_clip_rect(area.expand(2.).intersect(ui.clip_rect()));
        let (low, high) = self.range();
        let steps = ticks(low, high, matches!(self.kind, Kind::Line | Kind::Scatter));
        let names: Vec<String> = steps.iter().map(|step| if self.unit == "%" { self.with_unit(*step) } else { shown(*step) }).collect();
        let side = names.iter().map(|name| text_width(ui, name, small.clone())).fold(0., f32::max) + 10.;
        let plot = Rect::from_min_max(area.min + vec2(side, 8.), area.max - vec2(8., 24.));
        let (bottom, top) = (steps[0], steps[steps.len() - 1]);
        let y = |value: f64| plot.bottom() - ((value - bottom) / (top - bottom)) as f32 * plot.height();
        for (step, name) in steps.iter().zip(&names) {
            let at = y(*step);
            let strong = *step == 0. || step == &steps[0];
            p.hline(plot.x_range(), at, Stroke::new(1., if strong { theme::border() } else { theme::border_subtle() }));
            p.text(pos2(plot.left() - 8., at), Align2::RIGHT_CENTER, name, small.clone(), theme::sub());
        }
        let count = self.count().max(1);
        let scatter = self.kind == Kind::Scatter;
        let across = if scatter {
            let xs = self.series.iter().flat_map(|set| &set.xs);
            ticks(xs.clone().copied().fold(f64::MAX, f64::min), xs.copied().fold(f64::MIN, f64::max), true)
        } else {
            Vec::new()
        };
        let bars = self.kind == Kind::Bar;
        let slot = plot.width() / count as f32;
        let x = |i: usize, value: f64| {
            if scatter {
                let (from, to) = (across[0], across[across.len() - 1]);
                plot.left() + ((value - from) / (to - from)) as f32 * plot.width()
            } else if bars || count == 1 {
                plot.left() + slot * (i as f32 + 0.5)
            } else {
                plot.left() + plot.width() * i as f32 / (count - 1) as f32
            }
        };
        if scatter {
            for step in &across {
                p.text(pos2(x(0, *step), plot.bottom() + 13.), Align2::CENTER_CENTER, shown(*step), small.clone(), theme::sub());
            }
        } else {
            self.names_below(ui, &p, plot, area, &|i| x(i, 0.));
        }
        let hover = resp.hover_pos().filter(|at| plot.expand(6.).contains(*at));
        let near = hover.map(|at| {
            (0..count).min_by(|a, b| (x(*a, 0.) - at.x).abs().total_cmp(&(x(*b, 0.) - at.x).abs())).unwrap_or(0)
        });
        if let Some(i) = near.filter(|_| !scatter) {
            if bars {
                let band = Rect::from_x_y_ranges(x(i, 0.) - slot / 2.0..=x(i, 0.) + slot / 2., plot.y_range());
                p.rect_filled(band, 4, theme::tint(12));
            } else {
                p.vline(x(i, 0.), plot.y_range(), Stroke::new(1., theme::border()));
            }
        }
        let columns: Vec<usize> = (0..self.series.len()).filter(|s| bars && !self.series[*s].line).collect();
        if bars {
            let share = if self.stacked { 1 } else { columns.len().max(1) } as f32;
            let wide = ((slot * 0.6 - 2. * (share - 1.)) / share).clamp(1., 30.);
            for i in 0..count {
                let (mut up, mut down) = (0., 0.);
                for (nth, s) in columns.iter().enumerate() {
                    let Some(Some(value)) = self.series[*s].values.get(i).copied() else { continue };
                    let (from, left) = if self.stacked {
                        let base = if value >= 0. { &mut up } else { &mut down };
                        *base += value;
                        (*base - value, x(i, 0.) - wide / 2.)
                    } else {
                        let all = share * wide + 2. * (share - 1.);
                        (0., x(i, 0.) - all / 2. + nth as f32 * (wide + 2.))
                    };
                    let zero = y(0_f64.clamp(bottom, top));
                    let grow = |at: f32| zero + (at - zero) * grown;
                    let (a, b) = (grow(y(from)), grow(y(from + value)));
                    let gap = if self.stacked && from != 0. { 2. } else { 0. };
                    let bar = Rect::from_x_y_ranges(left..=left + wide, a.min(b)..=(a.max(b) - gap).max(a.min(b)));
                    let round = (wide / 3.).min(4.) as u8;
                    let corners = match (self.stacked, value >= 0.) {
                        (true, _) => CornerRadius::ZERO,
                        (_, true) => CornerRadius { nw: round, ne: round, sw: 0, se: 0 },
                        _ => CornerRadius { nw: 0, ne: 0, sw: round, se: round },
                    };
                    p.rect_filled(bar, corners, colors()[*s]);
                }
            }
        }
        // Lines draw themselves from left to right.
        let edge = plot.left() + plot.width() * grown + 1.;
        let drawn = p.with_clip_rect(Rect::from_min_max(area.min, pos2(edge + 5., area.bottom())).intersect(ui.clip_rect()));
        for (s, set) in self.series.iter().enumerate() {
            let ink = colors()[s];
            if scatter {
                for (i, value) in set.values.iter().enumerate() {
                    if let Some(value) = value {
                        let at = pos2(x(i, set.xs[i]), y(*value));
                        drawn.circle_filled(at, 4., ink.gamma_multiply(0.85));
                    }
                }
                continue;
            }
            if bars && !set.line {
                continue;
            }
            // A missing value leaves a gap.
            for part in set.values.iter().enumerate().collect::<Vec<_>>().split(|(_, value)| value.is_none()) {
                let points: Vec<Pos2> = part.iter().filter_map(|(i, value)| Some(pos2(x(*i, 0.), y((**value)?)))).collect();
                let (Some(first), Some(last)) = (points.first(), points.last()) else { continue };
                if self.kind == Kind::Area {
                    let zero = y(0_f64.clamp(bottom, top));
                    let mut shape = points.clone();
                    shape.extend([pos2(last.x, zero), pos2(first.x, zero)]);
                    drawn.add(Shape::Path(epaint::PathShape::convex_polygon(shape, ink.gamma_multiply(0.16), Stroke::NONE)));
                }
                if points.len() == 1 {
                    drawn.circle_filled(*first, 4., ink);
                } else {
                    drawn.add(Shape::line(points.clone(), Stroke::new(2., ink)));
                }
                if points.len() <= 12 {
                    for at in &points {
                        drawn.circle_filled(*at, 5., diagrams::ground());
                        drawn.circle_filled(*at, 3.5, ink);
                    }
                }
            }
        }
        if scatter {
            let Some(at) = hover else { return };
            let points = self.series.iter().enumerate().flat_map(|(s, set)| {
                set.values.iter().enumerate().filter_map(move |(i, value)| Some((s, set.xs[i], (*value)?)))
            });
            let spot = |point: &(usize, f64, f64)| pos2(x(0, point.1), y(point.2));
            let near = points.min_by(|a, b| spot(a).distance(at).total_cmp(&spot(b).distance(at)));
            if let Some(point) = near.filter(|point| spot(point).distance(at) < 24.) {
                p.circle_stroke(spot(&point), 6., Stroke::new(1.5, theme::fg()));
                let line = format!("{}, {}", shown(point.1), self.with_unit(point.2));
                self.tip(ui, &p, area, spot(&point), &self.series[point.0].name, &[(colors()[point.0], String::new(), line)]);
            }
        } else if let (Some(i), Some(at)) = (near, hover) {
            let rows: Vec<_> = self
                .series
                .iter()
                .enumerate()
                .filter_map(|(s, set)| Some((colors()[s], set.name.clone(), self.with_unit((*set.values.get(i)?)?))))
                .collect();
            if !bars {
                for (s, set) in self.series.iter().enumerate() {
                    if let Some(Some(value)) = set.values.get(i) {
                        p.circle_filled(pos2(x(i, 0.), y(*value)), 5.5, diagrams::ground());
                        p.circle_filled(pos2(x(i, 0.), y(*value)), 4., colors()[s]);
                    }
                }
            }
            self.tip(ui, &p, area, pos2(x(i, 0.), at.y), self.labels.get(i).map_or("", String::as_str), &rows);
        }
    }

    /// As many names under the axis as fit.
    fn names_below(&self, ui: &Ui, p: &Painter, plot: Rect, area: Rect, x: &dyn Fn(usize) -> f32) {
        let font = FontId::proportional(11.);
        let count = self.count();
        let widest = self.labels.iter().take(count).map(|name| text_width(ui, name, font.clone())).fold(0., f32::max);
        let every = ((widest.min(110.) + 10.) * count as f32 / plot.width()).ceil().max(1.) as usize;
        for (i, name) in self.labels.iter().take(count).enumerate().step_by(every) {
            let wide = text_width(ui, name, font.clone());
            let limit = 110_f32.max(plot.width() / count as f32 - 8.);
            let name = if wide > limit { short(name, (name.chars().count() as f32 * limit / wide) as usize) } else { name.clone() };
            let half = wide.min(limit) / 2.;
            let at = x(i).clamp(area.left() + half, (area.right() - half).max(area.left() + half));
            p.text(pos2(at, plot.bottom() + 13.), Align2::CENTER_CENTER, name, font.clone(), theme::sub());
        }
    }

    fn rows(&self, ui: &mut Ui, grown: f32) {
        let font = FontId::proportional(12.);
        let sets = if self.stacked { 1 } else { self.series.len() };
        let thick = if sets > 1 { 10. } else { 16. };
        let tall = sets as f32 * (thick + 2.) + 10.;
        let count = self.count().min(60);
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall * count as f32), Sense::hover());
        let p = ui.painter().clone();
        let widest = self.labels.iter().map(|name| text_width(ui, name, font.clone())).fold(0., f32::max);
        let side = (widest + 12.).min(area.width() * 0.4);
        let (low, high) = self.range();
        let (low, high) = (low.min(0.), high.max(0.));
        let numbers = 64.;
        let room = (area.width() - side - numbers).max(20.);
        let x = |value: f64| area.left() + side + ((value - low) / (high - low).max(1e-12)) as f32 * room;
        for i in 0..count {
            let row = rect(area.min + vec2(0., i as f32 * tall), area.width(), tall);
            let on = resp.hover_pos().is_some_and(|at| row.contains(at));
            if on {
                p.rect_filled(row, 4, theme::tint(12));
            }
            let name = self.labels.get(i).map_or("", String::as_str);
            centered_label(ui, row.left_center(), name, font.clone(), theme::fg2(), side - 10.);
            let mut top = row.top() + 5.;
            let mut from = 0.;
            for (s, set) in self.series.iter().enumerate() {
                let Some(Some(value)) = set.values.get(i).copied() else { continue };
                let (a, b) = (x(from), x(from) + (x(from + value) - x(from)) * grown);
                let bar = Rect::from_x_y_ranges(a.min(b)..=a.max(b) - if self.stacked { 2. } else { 0. }, top..=top + thick);
                p.rect_filled(bar, if self.stacked { 0 } else { 3 }, colors()[s]);
                if self.stacked {
                    from += value;
                } else {
                    p.text(pos2(bar.right() + 6., bar.center().y), Align2::LEFT_CENTER, self.with_unit(value), FontId::proportional(11.), theme::sub());
                    top += thick + 2.;
                }
            }
            if self.stacked && on && let Some(at) = resp.hover_pos() {
                let rows: Vec<_> = self.series.iter().enumerate()
                    .filter_map(|(s, set)| Some((colors()[s], set.name.clone(), self.with_unit((*set.values.get(i)?)?))))
                    .collect();
                self.tip(ui, &p, area, at, name, &rows);
            }
        }
    }

    fn pie(&self, ui: &mut Ui, grown: f32) {
        let values = &self.series[0].values;
        let total: f64 = values.iter().flatten().sum();
        let side = 190_f32.min(ui.available_width() * 0.5);
        let line = 27.;
        let tall = (values.len() as f32 * line).max(side) + 8.;
        let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
        let p = ui.painter().clone();
        let center = pos2(area.left() + side / 2. + 4., area.center().y);
        let list = pos2(center.x + side / 2. + 32., area.center().y - values.len() as f32 * line / 2.);
        // Names and numbers stay close enough to read as one line.
        let edge = area.right().min(list.x + 270.);
        let (outer, inner) = (side / 2. - 4., side / 2. * 0.56);
        let turn = std::f32::consts::TAU;
        let hover = resp.hover_pos();
        let angle = hover.filter(|at| (inner..=outer + 4.).contains(&at.distance(center))).map(|at| {
            let d = at - center;
            (d.y.atan2(d.x) + turn / 4.).rem_euclid(turn) / turn
        });
        let mut from = 0_f32;
        let mut chosen = None;
        for (i, value) in values.iter().enumerate() {
            let part = (value.unwrap_or(0.) / total) as f32;
            let row = rect(list + vec2(-8., i as f32 * line), edge - list.x + 8., line);
            let on = angle.is_some_and(|at| at >= from && at < from + part) || hover.is_some_and(|at| row.contains(at));
            if on {
                chosen = Some(i);
                p.rect_filled(row, 5, theme::tint(14));
            }
            let reach = outer + if on { 3. } else { 0. };
            let (a, b) = (from * grown * turn, (from + part) * grown * turn);
            if part > 0. {
                let steps = ((b - a) / 0.05).ceil().max(1.) as usize;
                let spot = |radius: f32, k: usize| center + Vec2::angled(a + (b - a) * k as f32 / steps as f32 - turn / 4.) * radius;
                let mut ring: Vec<Pos2> = (0..=steps).map(|k| spot(reach, k)).collect();
                ring.extend((0..=steps).rev().map(|k| spot(inner, k)));
                p.add(Shape::Path(epaint::PathShape::convex_polygon(ring, colors()[i], Stroke::NONE)));
                if values.len() > 1 {
                    // A gap between neighbors.
                    p.line_segment([spot(inner, 0), spot(reach, 0)], Stroke::new(2., diagrams::ground()));
                }
            }
            from += part;
            p.rect_filled(Rect::from_center_size(row.left_center() + vec2(13., 0.), vec2(10., 10.)), 3, colors()[i]);
            let share = format!("{}%", shown((part * 1000.).round() as f64 / 10.));
            p.text(row.right_center() - vec2(8., 0.), Align2::RIGHT_CENTER, share, FontId::proportional(12.), theme::sub());
            let amount = self.with_unit(value.unwrap_or(0.));
            let number = p.text(row.right_center() - vec2(60., 0.), Align2::RIGHT_CENTER, amount, semi(12.5), theme::fg());
            let name = self.labels.get(i).map_or("", String::as_str);
            centered_label(ui, row.left_center() + vec2(25., 0.), name, FontId::proportional(12.5), theme::fg2(), number.left() - row.left() - 33.);
        }
        let (big, below) = match chosen {
            Some(i) => (self.with_unit(values[i].unwrap_or(0.)), self.labels.get(i).cloned().unwrap_or_default()),
            None => (self.with_unit(total), "Total".into()),
        };
        p.text(center - vec2(0., 7.), Align2::CENTER_CENTER, big, semi(17.), theme::fg());
        p.text(center + vec2(0., 11.), Align2::CENTER_CENTER, short(&below, 14), FontId::proportional(11.), theme::sub());
    }

    fn tip(&self, ui: &Ui, p: &Painter, area: Rect, at: Pos2, title: &str, rows: &[(Color32, String, String)]) {
        let font = FontId::proportional(12.);
        let title = short(title, 40);
        let wide = rows
            .iter()
            .map(|(_, name, value)| text_width(ui, name, font.clone()) + text_width(ui, value, semi(12.)) + 34.)
            .fold(text_width(ui, &title, semi(12.)), f32::max)
            + 20.;
        let head = if title.is_empty() { 0. } else { 19. };
        let size = vec2(wide, rows.len() as f32 * 18. + head + 12.);
        let left = if at.x + 14. + size.x > area.right() { at.x - 14. - size.x } else { at.x + 14. };
        let left = left.max(area.left());
        let top = (at.y - size.y / 2.).clamp(area.top(), (area.bottom() - size.y).max(area.top()));
        let card = Rect::from_min_size(pos2(left, top), size);
        p.rect_filled(card, 7, theme::solid_bg());
        p.rect_stroke(card, 7, Stroke::new(1., theme::border()), StrokeKind::Inside);
        if head > 0. {
            p.text(card.min + vec2(10., 15.), Align2::LEFT_CENTER, title, semi(12.), theme::fg());
        }
        for (i, (ink, name, value)) in rows.iter().enumerate() {
            let y = card.top() + head + 15. + i as f32 * 18.;
            p.rect_filled(Rect::from_center_size(pos2(card.left() + 14., y), vec2(8., 8.)), 2, *ink);
            p.text(pos2(card.left() + 24., y), Align2::LEFT_CENTER, name, font.clone(), theme::fg2());
            p.text(pos2(card.right() - 10., y), Align2::RIGHT_CENTER, value, semi(12.), theme::fg());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_that_models_write_are_understood() {
        let chart = parse(r#"{"type":"bar","data":{"labels":["T1","T2"],"datasets":[{"label":"A","data":[1,null]},{"type":"line","label":"B","data":["3",4]}]},"options":{"plugins":{"title":{"text":"Doanh thu"}},"scales":{"y":{"stacked":true}}}}"#).unwrap();
        assert_eq!((chart.kind, chart.title.as_str(), chart.stacked), (Kind::Bar, "Doanh thu", true));
        assert_eq!(chart.series[0].values, [Some(1.), None]);
        assert!(chart.series[1].line);
        let simple = parse(r#"{"type":"pie","title":"Token","data":[{"label":"Opus","value":3},{"name":"Haiku","value":1}]}"#).unwrap();
        assert_eq!(simple.labels, ["Opus", "Haiku"]);
        let own = parse(r#"{"type":"line","labels":["a"],"series":[{"name":"x","data":[1]}]}"#).unwrap();
        assert_eq!(own.series[0].name, "x");
        assert_eq!(parse(r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":2,"y":5}]}]}}"#).unwrap().series[0].xs, [2.]);
        for bad in ["", "{", "[]", r#"{"type":"radar","data":[1]}"#, r#"{"type":"bar"}"#, r#"{"type":"bar","data":[]}"#, r#"{"type":"pie","data":[-1,2]}"#] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn many_slices_fold_into_other() {
        let data: Vec<String> = (1..=12).map(|i| format!(r#"{{"label":"n{i}","value":{i}}}"#)).collect();
        let chart = parse(&format!(r#"{{"type":"doughnut","data":[{}]}}"#, data.join(","))).unwrap();
        assert_eq!(chart.labels.len(), SERIES);
        assert_eq!(chart.labels.last().unwrap(), "Other");
        assert_eq!(chart.series[0].values.iter().flatten().sum::<f64>(), 78.);
    }

    #[test]
    fn axes_have_round_steps() {
        assert_eq!(ticks(3., 90., false), [0., 25., 50., 75., 100.]);
        assert_eq!(ticks(-5., 5., false), [-5., -2.5, 0., 2.5, 5.]);
        assert_eq!(ticks(0., 0., false).first(), Some(&0.));
        assert!(ticks(7., 7., true).len() > 1);
        assert_eq!(["1,234", "0.5", "-2.5", "1.2M", "0"], [1234., 0.5, -2.5, 1.2e6, -0.].map(shown));
    }

    #[test]
    fn every_kind_draws_in_narrow_and_wide_places() {
        let ctx = Context::default();
        ctx.set_fonts(crate::font_definitions());
        for kind in ["bar", "horizontalBar", "line", "area", "pie", "scatter"] {
            let chart = parse(&format!(r#"{{"type":"{kind}","labels":["a","b","c"],"series":[{{"name":"x","data":[1,null,3]}},{{"name":"y","data":[0,2,4]}}]}}"#)).unwrap();
            for width in [90., 700.] {
                for step in 0..3 {
                    let input = RawInput {
                        time: Some(1. + step as f64),
                        events: vec![Event::PointerMoved(pos2(width * 0.6, 120.))],
                        ..Default::default()
                    };
                    let mut scene = ctx.run_ui(input, |ui| {
                        ui.set_width(width);
                        chart.show(ui);
                    });
                    scene.textures_delta.clear();
                    assert!(!scene.shapes.is_empty());
                }
            }
        }
    }
}
