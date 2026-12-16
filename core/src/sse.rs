//! Minimal Server-Sent Events reader (WHATWG event-stream subset).

use crate::error::Result;
use std::io::BufRead;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
}

/// Calls `f` for each dispatched event. `f` returns `Ok(false)` to stop early.
pub fn for_each_event<R: BufRead>(mut reader: R, mut f: impl FnMut(SseEvent) -> Result<bool>) -> Result<()> {
    let mut event = String::new();
    let mut data = String::new();
    let mut has_data = false;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        let eof = n == 0;
        let l = line.trim_end_matches(['\n', '\r']);
        if eof || l.is_empty() {
            if has_data {
                let ev = SseEvent { event: std::mem::take(&mut event), data: std::mem::take(&mut data) };
                has_data = false;
                if !f(ev)? {
                    return Ok(());
                }
            } else {
                event.clear();
            }
            if eof {
                return Ok(());
            }
            continue;
        }
        if l.starts_with(':') {
            continue;
        }
        let (field, value) = match l.find(':') {
            Some(i) => {
                let v = &l[i + 1..];
                (&l[..i], v.strip_prefix(' ').unwrap_or(v))
            }
            None => (l, ""),
        };
        match field {
            "event" => event = value.to_string(),
            "data" => {
                if has_data {
                    data.push('\n');
                }
                data.push_str(value);
                has_data = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_and_multiline_data() {
        let raw = ": ping\r\nevent: a\r\ndata: 1\r\ndata: 2\r\n\r\ndata: {\"x\":1}\n\ndata: tail";
        let mut got = vec![];
        for_each_event(raw.as_bytes(), |e| {
            got.push(e);
            Ok(true)
        })
        .unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], SseEvent { event: "a".into(), data: "1\n2".into() });
        assert_eq!(got[1].event, "");
        assert_eq!(got[1].data, "{\"x\":1}");
        assert_eq!(got[2].data, "tail");
    }

    #[test]
    fn stops_early() {
        let raw = "data: 1\n\ndata: 2\n\n";
        let mut n = 0;
        for_each_event(raw.as_bytes(), |_| {
            n += 1;
            Ok(false)
        })
        .unwrap();
        assert_eq!(n, 1);
    }
}
