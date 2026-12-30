//! Tokens used on this computer, read from the session files that each agent keeps itself.
use super::*;
use chrono::NaiveDate;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    io::{BufRead, BufReader, Seek, SeekFrom},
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
type Days = BTreeMap<NaiveDate, Models>;

pub const DEVIN: &str = "Devin";

/// How far a session file was read.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Mark {
    at: u64,
    model: String,
    /// Codex and aicore write running totals: input with cache, output, cache.
    totals: [u64; 3],
}

/// What was read so far. It is kept, so deleted sessions still count.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Ledger {
    row: i64,
    /// Devin copies replies when it forks or compacts a session. Each one counts once.
    seen: HashSet<u64>,
    days: Days,
    /// The other agents, by name.
    others: BTreeMap<String, Days>,
    files: BTreeMap<String, Mark>,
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

    fn all(self) -> BTreeMap<String, Days> {
        let mut all = self.others;
        all.insert(DEVIN.into(), self.days);
        all.retain(|_, days| !days.is_empty());
        all
    }

    fn book(&mut self, agent: &str, day: NaiveDate, model: &str, count: Count) {
        // Gateways put their own name before the model.
        let model = model.rsplit('/').next().unwrap_or(model).to_owned();
        let days = self.others.entry(agent.into()).or_default();
        days.entry(day).or_default().entry(model).or_default().add(&count);
    }

    /// Reads the complete lines that were added to a session file.
    fn read_lines(&mut self, file: &Path, mut line: impl FnMut(&mut Self, &mut Mark, &str)) {
        let key = file.to_string_lossy().into_owned();
        let mut mark = self.files.get(&key).cloned().unwrap_or_default();
        let Ok(size) = fs::metadata(file).map(|meta| meta.len()) else { return };
        if size == mark.at {
            return;
        }
        if size < mark.at {
            mark.at = 0;
        }
        let Ok(mut open) = fs::File::open(file) else { return };
        if open.seek(SeekFrom::Start(mark.at)).is_err() {
            return;
        }
        let mut reader = BufReader::new(open);
        let mut raw = Vec::new();
        while reader.read_until(b'\n', &mut raw).is_ok_and(|n| n > 0) && raw.ends_with(b"\n") {
            mark.at += raw.len() as u64;
            line(self, &mut mark, &String::from_utf8_lossy(&raw));
            raw.clear();
        }
        self.files.insert(key, mark);
    }

    fn read_claude(&mut self, file: &Path) {
        self.read_lines(file, |ledger, _, line| {
            if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
                return;
            }
            let Ok(row) = serde_json::from_str::<Value>(line) else { return };
            let message = &row["message"];
            let (Some(id), Some(model)) = (message["id"].as_str(), message["model"].as_str()) else { return };
            let Some(day) = row["timestamp"].as_str().and_then(local_day) else { return };
            // One reply takes several lines, and a resumed session repeats old ones.
            if row["type"] != "assistant" || model.starts_with('<') || !ledger.seen.insert(id_hash(id)) {
                return;
            }
            let used = |name: &str| message["usage"][name].as_u64().unwrap_or(0);
            let count = Count {
                replies: 1,
                input: used("input_tokens") + used("cache_creation_input_tokens"),
                output: used("output_tokens"),
                cached: used("cache_read_input_tokens"),
            };
            ledger.book("Claude Code", day, model, count);
        });
    }

    fn read_codex(&mut self, file: &Path) {
        self.read_lines(file, |ledger, mark, line| {
            if !line.contains("\"token_count\"") && !line.contains("\"turn_context\"") {
                return;
            }
            let Ok(row) = serde_json::from_str::<Value>(line) else { return };
            let body = &row["payload"];
            if row["type"] == "turn_context" {
                if let Some(model) = body["model"].as_str() {
                    mark.model = model.to_owned();
                }
                return;
            }
            let total = &body["info"]["total_token_usage"];
            if body["type"] != "token_count" || !total.is_object() {
                return;
            }
            let used = |name: &str| total[name].as_u64().unwrap_or(0);
            let now = [used("input_tokens"), used("output_tokens"), used("cached_input_tokens")];
            let Some(count) = grown(&mut mark.totals, now) else { return };
            let at = row["timestamp"].as_str().unwrap_or_default();
            // A forked session starts with a copy of the old one.
            if let Some(day) = local_day(at)
                && ledger.seen.insert(id_hash(&format!("codex {at} {now:?}")))
            {
                let model = if mark.model.is_empty() { "Unknown model" } else { &mark.model };
                ledger.book("Codex", day, model, count);
            }
        });
    }

    /// Sessions with the user's own model. The whole file is written again after each turn.
    fn read_aicore(&mut self, file: &Path) {
        #[derive(Deserialize)]
        struct Saved {
            updated: i64,
            model: String,
            usage: aicore::message::Usage,
        }
        let key = file.to_string_lossy().into_owned();
        let mut mark = self.files.get(&key).cloned().unwrap_or_default();
        let Ok(changed) = fs::metadata(file).and_then(|meta| meta.modified()) else { return };
        let at = changed.duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64);
        if at == mark.at {
            return;
        }
        let Ok(saved) = serde_json::from_reader::<_, Saved>(BufReader::new(match fs::File::open(file) {
            Ok(open) => open,
            Err(_) => return,
        })) else {
            return;
        };
        mark.at = at;
        let now = [saved.usage.input_tokens, saved.usage.output_tokens, 0];
        if let Some(count) = grown(&mut mark.totals, now)
            && let Some(time) = chrono::DateTime::from_timestamp(saved.updated, 0)
        {
            self.book("aicore", time.with_timezone(&chrono::Local).date_naive(), &saved.model, count);
        }
        self.files.insert(key, mark);
    }

    fn read_others(&mut self) {
        let mut files = Vec::new();
        session_files(&import::home_of("CLAUDE_CONFIG_DIR", ".claude").join("projects"), 4, "jsonl", &mut files);
        files.drain(..).for_each(|file| self.read_claude(&file));
        let codex = import::home_of("CODEX_HOME", ".codex");
        session_files(&codex.join("archived_sessions"), 0, "jsonl", &mut files);
        session_files(&codex.join("sessions"), 4, "jsonl", &mut files);
        files.drain(..).for_each(|file| self.read_codex(&file));
        session_files(&aicore::store::sessions_dir(), 0, "json", &mut files);
        files.drain(..).for_each(|file| self.read_aicore(&file));
    }
}

fn local_day(time: &str) -> Option<NaiveDate> {
    Some(cloud::parse_time(time)?.with_timezone(&chrono::Local).date_naive())
}

/// What was used since the last running total. A total that went down started again.
fn grown(last: &mut [u64; 3], now: [u64; 3]) -> Option<Count> {
    let base = if now[0] < last[0] || now[1] < last[1] { [0; 3] } else { *last };
    *last = now;
    let [input, output, cached] = std::array::from_fn(|i| now[i].saturating_sub(base[i]));
    (input + output > 0).then(|| Count { replies: 1, input: input.saturating_sub(cached), output, cached })
}

fn session_files(dir: &Path, depth: usize, end: &str, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                session_files(&path, depth - 1, end, out);
            }
        } else if path.extension().is_some_and(|found| found == end) {
            out.push(path);
        }
    }
}

#[derive(Default)]
pub struct Tokens {
    agents: BTreeMap<String, Days>,
    rx: Option<Receiver<Option<BTreeMap<String, Days>>>>,
    read_at: Option<Instant>,
    pub failed: bool,
}

impl Tokens {
    pub fn loading(&self) -> bool {
        self.rx.is_some() && self.is_empty()
    }

    /// Without an account, what Devin used stays out of the numbers.
    fn shown(&self) -> impl Iterator<Item = (&String, &Days)> {
        let guest = guest::on();
        self.agents.iter().filter(move |(name, _)| !guest || name.as_str() != DEVIN)
    }

    pub fn is_empty(&self) -> bool {
        self.shown().next().is_none()
    }

    /// The agents that used any tokens.
    pub fn agents(&self) -> impl Iterator<Item = &str> {
        self.shown().map(|(name, _)| name.as_str())
    }

    /// Takes a finished count, and starts the next one when the last is a minute old.
    pub fn refresh(&mut self, ctx: &Context) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(agents) => {
                    self.failed = agents.is_none();
                    self.agents = agents.unwrap_or_else(|| std::mem::take(&mut self.agents));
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
            let (row, files) = (ledger.row, ledger.files.clone());
            let database = platform::config_dir().join("devin/cli/sessions.db");
            let read = ledger.read(&database).is_ok();
            ledger.read_others();
            if (ledger.row != row || ledger.files != files)
                && let Ok(raw) = serde_json::to_vec(&ledger)
            {
                let _ = fs::write(&file, raw);
            }
            let agents = ledger.all();
            let _ = tx.send((read || !agents.is_empty()).then_some(agents));
            ctx.request_repaint();
        });
    }

    /// Tokens by model, for some days or for all.
    pub fn models(&self, days: Option<Range<NaiveDate>>) -> BTreeMap<String, Count> {
        self.models_of(None, days)
    }

    /// The same for one agent.
    pub fn models_of(&self, agent: Option<&str>, days: Option<Range<NaiveDate>>) -> BTreeMap<String, Count> {
        let mut sum = Models::new();
        let chosen = self.shown().filter(|(name, _)| agent.is_none_or(|agent| agent == name.as_str()));
        for (day, models) in chosen.flat_map(|(_, days)| days) {
            if days.as_ref().is_none_or(|days| days.contains(day)) {
                for (model, count) in models {
                    sum.entry(model.clone()).or_default().add(count);
                }
            }
        }
        sum
    }

    /// Tokens of each day in a range, also of days without any.
    pub fn daily(&self, agent: Option<&str>, days: Range<NaiveDate>) -> Vec<(NaiveDate, Count)> {
        let day = |day: NaiveDate| (day, sum(&self.models_of(agent, Some(day..day + chrono::Days::new(1)))));
        days.start.iter_days().take_while(|at| *at < days.end).map(day).collect()
    }

    pub fn since(&self) -> Option<NaiveDate> {
        self.shown().filter_map(|(_, days)| days.keys().next().copied()).min()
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
    use serde_json::json;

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

        let tokens = Tokens { agents: ledger.all(), ..Default::default() };
        let all = sum(&tokens.models(None));
        assert_eq!((all.replies, all.input, all.output, all.cached, all.total()), (3, 30, 15, 300, 345));
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let month = tokens.models(Some(day(12, 1)..day(12, 31)));
        assert_eq!(sum(&month).replies, 2);
        let days = tokens.daily(None, day(12, 1)..day(12, 4));
        assert_eq!(days.iter().map(|(_, count)| count.replies).collect::<Vec<_>>(), [0, 1, 1]);
        assert!(tokens.daily(Some("Codex"), day(12, 1)..day(12, 4)).iter().all(|(_, count)| count.total() == 0));
        let rows = ranked(&tokens.models(None), |id| id[..7].to_owned());
        assert_eq!((rows.len(), rows[0].1.replies), (1, 3));
    }

    #[test]
    fn other_agents_count_every_token_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = Ledger::default();
        let claude = dir.path().join("claude.jsonl");
        let reply = |id: &str| {
            json!({"type": "assistant", "timestamp": "2026-12-02T12:00:00Z", "message": {
                "id": id, "model": "claude-opus-5-6", "usage": {"input_tokens": 4, "cache_creation_input_tokens": 6,
                "cache_read_input_tokens": 100, "output_tokens": 5}}})
        };
        // At first the last line is still being written.
        for end in ["", "\n"] {
            fs::write(&claude, format!("{}\n{}\n{}{end}", reply("a"), reply("a"), reply("b"))).unwrap();
            ledger.read_claude(&claude);
        }

        let total = |second: u32, input: u64, cached: u64, output: u64| {
            json!({"timestamp": format!("2026-12-03T12:00:{second:02}Z"), "type": "event_msg", "payload": {
                "type": "token_count", "info": {"total_token_usage": {"input_tokens": input, "cached_input_tokens": cached,
                "output_tokens": output}}}})
        };
        let start = json!({"type": "turn_context", "payload": {"model": "openai/gpt-6-3-astra"}});
        // The second total only repeats the first.
        let body = format!("{start}\n{}\n{}\n{}\n", total(1, 100, 0, 10), total(2, 100, 0, 10), total(3, 250, 90, 30));
        for name in ["one.jsonl", "fork.jsonl"] {
            fs::write(dir.path().join(name), &body).unwrap();
            ledger.read_codex(&dir.path().join(name));
        }

        let own = dir.path().join("own.json");
        fs::write(&own, json!({"id": "s", "updated": 1_796_300_000, "model": "m", "usage": {"input_tokens": 7, "output_tokens": 3}}).to_string()).unwrap();
        ledger.read_aicore(&own);
        ledger.read_aicore(&own);

        let tokens = Tokens { agents: ledger.all(), ..Default::default() };
        assert_eq!(tokens.agents().collect::<Vec<_>>(), ["Claude Code", "Codex", "aicore"]);
        let of = |agent, model| tokens.models_of(Some(agent), None)[model];
        assert_eq!(of("Claude Code", "claude-opus-5-6"), Count { replies: 2, input: 20, output: 10, cached: 200 });
        assert_eq!(of("Codex", "gpt-6-3-astra"), Count { replies: 2, input: 160, output: 30, cached: 90 });
        assert_eq!(of("aicore", "m").total(), 10);
        assert_eq!(sum(&tokens.models(None)).total(), 230 + 280 + 10);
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
        ledger.read_others();
        let tokens = Tokens { agents: ledger.all(), ..Default::default() };
        println!("LIVE {:?} {:?}", start.elapsed(), sum(&tokens.models(None)));
        for agent in tokens.agents() {
            println!("LIVE {agent}: {:?}", sum(&tokens.models_of(Some(agent), None)));
        }
        for (name, count) in ranked(&tokens.models(None), plain_name).into_iter().take(6) {
            println!("LIVE {name}: {}", short_number(count.total()));
        }
    }
}
