use super::Request;
use chrono::{Datelike, Days, Local, NaiveDate};
use eframe::egui::Context;
use serde_json::Value;
use std::collections::BTreeMap;

pub struct Cycle {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub weekly: Vec<(NaiveDate, f64)>,
    pub average: Option<f64>,
    pub spend: Vec<(NaiveDate, f64)>,
    pub total: f64,
    pub has_previous: bool,
}

fn series(rows: &Value, date: &str, amount: &str) -> Option<BTreeMap<NaiveDate, f64>> {
    rows.as_array()?
        .iter()
        .map(|row| Some((row[date].as_str()?.parse().ok()?, row[amount].as_f64()?)))
        .collect()
}

impl Cycle {
    fn parse(data: &Value, today: NaiveDate) -> Option<Self> {
        if !data["is_quota_plan"].as_bool()? {
            return None;
        }
        let first: NaiveDate = data["first_day"].as_str()?.parse().ok()?;
        let last: NaiveDate = data["last_day"].as_str()?.parse().ok()?;
        if !(0..=366).contains(&(last - first).num_days()) {
            return None;
        }
        let quota = series(&data["weekly_quota"], "week_start", "percent_used")?;
        let charges = series(&data["on_demand"], "date", "dollars")?;
        let mut weekly = Vec::new();
        let mut spend = Vec::new();
        // Quota weeks start on Sunday, including the partial first week of a cycle.
        if data["has_quota_allocation"].as_bool().unwrap_or(false) || !quota.is_empty() {
            let offset = first.weekday().num_days_from_sunday();
            let sunday = first.checked_sub_days(Days::new(offset.into()))?;
            for date in sunday.iter_days().step_by(7).take_while(|day| *day <= last) {
                weekly.push((date, quota.get(&date).copied().unwrap_or_default()));
            }
        }
        let elapsed = weekly.partition_point(|(date, _)| *date <= today);
        let average = (elapsed > 0).then(|| {
            weekly[..elapsed]
                .iter()
                .map(|(_, amount)| amount)
                .sum::<f64>()
                / elapsed as f64
        });
        if !charges.is_empty() {
            for date in first.iter_days().take_while(|day| *day <= last.min(today)) {
                spend.push((date, charges.get(&date).copied().unwrap_or_default()));
            }
        }
        Some(Self {
            first,
            last,
            weekly,
            average,
            spend,
            total: data["on_demand_total_dollars"].as_f64()?,
            has_previous: data["previous_cycle_available"].as_bool().unwrap_or(false),
        })
    }
}

impl Request<Option<Cycle>> {
    fn load_cycle(&mut self, ctx: &Context, org: &str, cycle: &str) {
        if matches!(self, Self::Idle) {
            let path = format!("/personal-analytics/quota-consumption?cycle={cycle}");
            let org = org.to_owned();
            self.start(ctx, move || {
                let data = super::api_json("GET", &path, &org, None).ok()?;
                if data["is_quota_plan"] == false {
                    return Some(None);
                }
                Cycle::parse(&data, Local::now().date_naive()).map(Some)
            });
        }
        self.poll();
    }
}

/// Loaded only from My Analytics. Replacing the account snapshot drops pending replies.
#[derive(Default)]
pub struct History {
    current: Request<Option<Cycle>>,
    previous: Request<Option<Cycle>>,
    pub show_previous: bool,
}

impl History {
    pub fn poll(&mut self, ctx: &Context, org: &str) {
        self.current.load_cycle(ctx, org, "current");
        if self.show_previous && self.has_previous() {
            self.previous.load_cycle(ctx, org, "previous");
        }
    }

    pub fn has_previous(&self) -> bool {
        matches!(&self.current, Request::Ready(Some(data)) if data.has_previous)
    }

    pub fn selected(&self) -> Option<&Cycle> {
        match if self.show_previous {
            &self.previous
        } else {
            &self.current
        } {
            Request::Ready(data) => data.as_ref(),
            _ => None,
        }
    }

    pub fn failed(&self) -> bool {
        if self.show_previous {
            matches!(self.previous, Request::Unavailable | Request::Ready(None))
        } else {
            matches!(self.current, Request::Unavailable)
        }
    }

    pub fn loading(&self) -> bool {
        matches!(self.current, Request::Loading(_))
    }

    pub fn retry(&mut self) {
        if self.show_previous {
            self.previous = Request::Idle;
        } else {
            self.current = Request::Idle;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn weeks_include_partial_and_empty_weeks_but_average_excludes_future_weeks() {
        let mut data = json!({
            "is_quota_plan": true, "previous_cycle_available": true,
            "first_day": "2026-12-01", "last_day": "2026-12-31",
            "weekly_quota": [{"week_start":"2026-11-29","percent_used":75.0}],
            "on_demand": [{"date":"2026-12-02","dollars":1.75}],
            "on_demand_total_dollars":1.75
        });
        let today = "2026-12-18".parse().unwrap();
        let cycle = Cycle::parse(&data, today).unwrap();
        assert_eq!(cycle.average, Some(25.));
        assert_eq!(cycle.weekly.len(), 5);
        assert_eq!(cycle.spend.len(), 18);
        assert_eq!(cycle.spend[0].1, 0.);
        assert_eq!(cycle.spend[1].1, 1.75);
        assert!(cycle.has_previous);
        data["on_demand"] = json!([]);
        assert!(Cycle::parse(&data, today).unwrap().spend.is_empty());
        data["last_day"] = json!("2026-01-01");
        assert!(Cycle::parse(&data, today).is_none());
    }
}
