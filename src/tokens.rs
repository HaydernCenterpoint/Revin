//! Tokens used by Devin sessions on this computer, read from Devin's own session database.
use super::*;
use chrono::NaiveDate;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const FRESH: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Count {
    pub replies: u64,
    /// New input, which includes what was written to the cache.
    pub input: u64,
    pub output: u64,
    /// Input read back from the cache.
    pub cached: u64,
}

impl Count {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cached
    }

    fn add(&mut self, other: &Self) {
        self.replies += other.replies;
        self.input += other.input;
        self.output += other.output;
        self.cached += other.cached;
    }
}

type Models = BTreeMap<String, Count>;

/// What was read so far. It is kept, so deleted sessions still count.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Ledger {
    row: i64,
    /// Devin copies replies when it forks or compacts a session. Each one counts once.
    seen: HashSet<u64>,
    days: BTreeMap<NaiveDate, Models>,
}

#[derive(Deserialize)]
struct Reply {
    message_id: String,
    metadata: Metadata,
}

#[derive(Deserialize)]
struct Metadata {
    created_at: String,
    generation_model: Option<String>,
    metrics: Option<Metrics>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metrics {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_creation_tokens: Option<u64>,
}

fn id_hash(id: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(id.as_bytes());
    u64::from_le_bytes(hash[..8].try_into().unwrap())
}

impl Ledger {
    fn count(&mut self, message: &str) {
        let Ok(reply) = serde_json::from_str::<Reply>(message) else {
            return;
        };
        let (Some(model), Some(used)) = (reply.metadata.generation_model, reply.metadata.metrics) else {
            return;
        };
        let Some(time) = cloud::parse_time(&reply.metadata.created_at) else {
            return;
        };
        if !self.seen.insert(id_hash(&reply.message_id)) {
            return;
        }
        let day = time.with_timezone(&chrono::Local).date_naive();
        let models = self.days.entry(day).or_default();
        models.entry(model).or_default().add(&Count {
            replies: 1,
            input: used.input_tokens.unwrap_or(0) + used.cache_creation_tokens.unwrap_or(0),
            output: used.output_tokens.unwrap_or(0),
            cached: used.cache_read_tokens.unwrap_or(0),
        });
    }

    /// Adds the messages that are new since the last time.
    fn read(&mut self, database: &Path) -> rusqlite::Result<()> {
        let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::from_secs(2))?;
        let last: i64 = db.query_row("SELECT coalesce(max(row_id), 0) FROM message_nodes", [], |r| r.get(0))?;
        if last < self.row {
            // Devin started a new database.
            self.row = 0;
        }
        let mut query = db.prepare(
            "SELECT chat_message FROM message_nodes WHERE row_id > ?1 AND row_id <= ?2 AND instr(chat_message, '\"generation_model\"')",
        )?;
        let mut rows = query.query([self.row, last])?;
        while let Some(row) = rows.next()? {
            if let Ok(message) = row.get_ref(0)?.as_str() {
                self.count(message);
            }
        }
        self.row = last;
        Ok(())
    }
}

#[derive(Default)]
pub struct Tokens {
    days: BTreeMap<NaiveDate, Models>,
    rx: Option<Receiver<Option<BTreeMap<NaiveDate, Models>>>>,
    read_at: Option<Instant>,
    pub failed: bool,
}

impl Tokens {
    pub fn loading(&self) -> bool {
        self.rx.is_some() && self.days.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    /// Takes a finished count, and starts the next one when the last is a minute old.
    pub fn refresh(&mut self, ctx: &Context) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(days) => {
                    self.failed = days.is_none();
                    self.days = days.unwrap_or_else(|| std::mem::take(&mut self.days));
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return;
        }
        if self.read_at.is_some_and(|at| at.elapsed() < FRESH) {
            return;
        }
        self.read_at = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let file = platform::app_dir().join("tokens.json");
            let saved = fs::read(&file).ok();
            let mut ledger: Ledger = saved
                .and_then(|raw| serde_json::from_slice(&raw).ok())
                .unwrap_or_default();
            let row = ledger.row;
            let database = platform::config_dir().join("devin/cli/sessions.db");
            let read = ledger.read(&database).is_ok();
            if ledger.row != row
                && let Ok(raw) = serde_json::to_vec(&ledger)
            {
                let _ = fs::write(&file, raw);
            }
            let _ = tx.send((read || !ledger.days.is_empty()).then_some(ledger.days));
            ctx.request_repaint();
        });
    }

    /// Tokens by model, for some days or for all.
    pub fn models(&self, days: Option<Range<NaiveDate>>) -> BTreeMap<String, Count> {
        let mut sum = Models::new();
        for (day, models) in &self.days {
            if days.as_ref().is_none_or(|days| days.contains(day)) {
                for (model, count) in models {
                    sum.entry(model.clone()).or_default().add(count);
                }
            }
        }
        sum
    }

    pub fn since(&self) -> Option<NaiveDate> {
        self.days.keys().next().copied()
    }
}

pub fn sum(models: &BTreeMap<String, Count>) -> Count {
    let mut all = Count::default();
    models.values().for_each(|count| all.add(count));
    all
}

/// Groups by a new name, most tokens first.
pub fn ranked(models: &BTreeMap<String, Count>, name: impl Fn(&str) -> String) -> Vec<(String, Count)> {
    let mut named = Models::new();
    for (id, count) in models {
        named.entry(name(id)).or_default().add(count);
    }
    let mut rows: Vec<_> = named.into_iter().collect();
    rows.sort_by_key(|(_, count)| std::cmp::Reverse(count.total()));
    rows
}

/// 1234567 reads as "1.23M".
pub fn short_number(n: u64) -> String {
    let (value, unit) = match n {
        0..=999 => return n.to_string(),
        1_000..=999_949 => (n as f64 / 1e3, "K"),
        999_950..=999_994_999 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "B"),
    };
    let digits = if value >= 100. { 0 } else if value >= 10. { 1 } else { 2 };
    format!("{value:.digits$}{unit}")
}

/// A name for a model that the catalog no longer lists.
pub fn plain_name(id: &str) -> String {
    let mut out = String::new();
    let mut before = "";
    let digits = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
    for word in id.split('-').filter(|word| !word.is_empty()) {
        out.push_str(match before {
            "" => "",
            _ if before.ends_with(|c: char| c.is_ascii_digit()) && digits(word) => ".",
            "gpt" | "swe" | "glm" => "-",
            _ => " ",
        });
        match word {
            "gpt" | "swe" | "glm" => out.push_str(&word.to_uppercase()),
            "xhigh" => out.push_str("XHigh"),
            _ => {
                let mut letters = word.chars();
                out.extend(letters.next().map(|c| c.to_ascii_uppercase()));
                out.push_str(letters.as_str());
            }
        }
        before = word;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, model: &str, at: &str) -> String {
        format!(
            r#"{{"message_id":"{id}","role":"assistant","content":"x","metadata":{{"created_at":"{at}","generation_model":"{model}",
            "metrics":{{"input_tokens":10,"output_tokens":5,"cache_read_tokens":100,"cache_creation_tokens":null}}}}}}"#
        )
    }

    #[test]
    fn copied_replies_count_once_and_deleted_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sessions.db");
        let db = Connection::open(&file).unwrap();
        db.execute_batch("CREATE TABLE message_nodes (row_id INTEGER PRIMARY KEY AUTOINCREMENT, chat_message TEXT NOT NULL)")
            .unwrap();
        let add = |text: &str| db.execute("INSERT INTO message_nodes (chat_message) VALUES (?1)", [text]).unwrap();
        add(&message("a", "swe-2-1-high", "2026-12-02T12:00:00Z"));
        add(&message("a", "swe-2-1-high", "2026-12-02T12:00:00Z"));
        add(&message("b", "swe-2-1-low", "2026-11-02T12:00:00Z"));
        add(r#"{"role":"user","content":"\"generation_model\""}"#);
        let mut ledger = Ledger::default();
        ledger.read(&file).unwrap();
        db.execute("DELETE FROM message_nodes WHERE row_id < 4", []).unwrap();
        add(&message("c", "swe-2-1-high", "2026-12-03T12:00:00Z"));
        ledger.read(&file).unwrap();
        ledger.read(&file).unwrap();

        let tokens = Tokens { days: ledger.days, ..Default::default() };
        let all = sum(&tokens.models(None));
        assert_eq!((all.replies, all.input, all.output, all.cached, all.total()), (3, 30, 15, 300, 345));
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let month = tokens.models(Some(day(12, 1)..day(12, 31)));
        assert_eq!(sum(&month).replies, 2);
        let rows = ranked(&tokens.models(None), |id| id[..7].to_owned());
        assert_eq!((rows.len(), rows[0].1.replies), (1, 3));
    }

    #[test]
    fn numbers_and_names_are_short() {
        let numbers = [(12, "12"), (1_500, "1.50K"), (999_990, "1.00M"), (412_300_000, "412M"), (1_240_000_000, "1.24B")];
        for (n, text) in numbers {
            assert_eq!(short_number(n), text);
        }
        for (id, name) in [
            ("gpt-6-3-astra-xhigh", "GPT-6.3 Astra XHigh"),
            ("claude-opus-5-6-low", "Claude Opus 5.6 Low"),
            ("swe-2-flash-max", "SWE-2 Flash Max"),
            ("kimi-k3-1-pro", "Kimi K3.1 Pro"),
        ] {
            assert_eq!(plain_name(id), name);
        }
    }

    #[test]
    #[ignore = "reads this computer's Devin sessions"]
    fn live_tokens() {
        let start = Instant::now();
        let mut ledger = Ledger::default();
        ledger.read(&platform::config_dir().join("devin/cli/sessions.db")).unwrap();
        let tokens = Tokens { days: ledger.days, ..Default::default() };
        println!("LIVE {:?} {:?}", start.elapsed(), sum(&tokens.models(None)));
        for (name, count) in ranked(&tokens.models(None), plain_name).into_iter().take(6) {
            println!("LIVE {name}: {}", short_number(count.total()));
        }
    }
}
