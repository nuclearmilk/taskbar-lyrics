use crate::lyrics::{LyricDocument, LyricLine, LyricWord};

/// Parse NetEase YRC word-by-word lyrics:
/// `[lineStart,lineDuration](wordStart,wordDuration,0)word...`
pub fn parse_yrc(raw: &str, source_name: &str) -> Option<LyricDocument> {
    let mut lines = Vec::new();

    for raw_line in raw.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('{') {
            continue;
        }
        if !line.starts_with('[') {
            continue;
        }
        let Some(close_bracket) = line.find(']') else {
            continue;
        };
        let header = &line[1..close_bracket];
        let mut parts = header.split(',');
        let (Some(start_s), Some(dur_s)) = (parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(start_ms), Ok(dur_ms)) = (start_s.trim().parse::<u64>(), dur_s.trim().parse::<u64>())
        else {
            continue;
        };

        let body = &line[close_bracket + 1..];
        let mut words = Vec::new();
        let mut full_text = String::new();
        let mut rest = body;

        while let Some(open_paren) = rest.find('(') {
            let after_open = &rest[open_paren + 1..];
            let Some(close_paren) = after_open.find(')') else {
                break;
            };
            let meta = &after_open[..close_paren];
            let mut mparts = meta.split(',');
            let w_start = mparts.next().and_then(|s| s.trim().parse::<u64>().ok());
            let w_dur = mparts.next().and_then(|s| s.trim().parse::<u64>().ok());

            let after_close = &after_open[close_paren + 1..];
            let next_open = after_close.find('(').unwrap_or(after_close.len());
            let word_text = &after_close[..next_open];

            if let (Some(ws), Some(wd)) = (w_start, w_dur) {
                if !word_text.is_empty() {
                    full_text.push_str(word_text);
                    words.push(LyricWord {
                        start_ms: ws,
                        duration_ms: wd,
                        text: word_text.to_string(),
                    });
                }
            }
            rest = &after_close[next_open..];
        }

        let trimmed_text = full_text.trim();
        if trimmed_text.is_empty() {
            continue;
        }

        lines.push(LyricLine {
            start_ms,
            end_ms: start_ms.saturating_add(dur_ms.max(1)),
            text: full_text,
            words,
            translation: None,
        });
    }

    if lines.is_empty() {
        return None;
    }

    lines.sort_by_key(|l| l.start_ms);
    finalize_end_times(&mut lines);

    Some(LyricDocument {
        source_name: source_name.to_string(),
        lines,
        is_synced: true,
    })
}

/// Parse standard LRC (`[mm:ss.xx]text`) and Enhanced LRC (`[mm:ss.xx]<mm:ss.xx>word`).
pub fn parse_lrc(raw: &str, source_name: &str) -> Option<LyricDocument> {
    let mut lines = Vec::new();

    for raw_line in raw.trim_start_matches('\u{feff}').lines() {
        let mut cursor = raw_line.trim();
        if cursor.is_empty() {
            continue;
        }
        let mut timestamps = Vec::new();

        while cursor.starts_with('[') {
            let Some(end) = cursor.find(']') else {
                break;
            };
            let tag = &cursor[1..end];
            if let Some(ms) = parse_timestamp_ms(tag) {
                timestamps.push(ms);
                cursor = &cursor[end + 1..];
            } else {
                // Metadata tag like [ar:...] [ti:...] [offset:...]
                break;
            }
        }

        if timestamps.is_empty() {
            continue;
        }

        let content = cursor.trim();
        if content.is_empty() {
            continue;
        }

        // Check for Enhanced LRC inline word timestamps `<mm:ss.xx>`.
        let (clean_text, words) = parse_enhanced_words(content);
        if clean_text.trim().is_empty() {
            continue;
        }

        for ts in timestamps {
            lines.push(LyricLine {
                start_ms: ts,
                end_ms: 0,
                text: clean_text.clone(),
                words: words.clone(),
                translation: None,
            });
        }
    }

    if lines.is_empty() {
        return None;
    }

    lines.sort_by_key(|l| l.start_ms);
    finalize_end_times(&mut lines);

    Some(LyricDocument {
        source_name: source_name.to_string(),
        lines,
        is_synced: true,
    })
}

/// Attach a translation LRC (`tlyric` / `ytlrc`) onto an existing main LyricDocument.
pub fn attach_translation(doc: &mut LyricDocument, trans_lrc: &str) {
    let Some(trans_doc) = parse_lrc(trans_lrc, "translation") else {
        return;
    };
    if trans_doc.lines.is_empty() {
        return;
    }

    for line in &mut doc.lines {
        let mut best: Option<(u64, &str)> = None;
        for tline in &trans_doc.lines {
            let diff = line.start_ms.abs_diff(tline.start_ms);
            if diff <= 450 {
                if best.map_or(true, |(best_diff, _)| diff < best_diff) {
                    best = Some((diff, tline.text.as_str()));
                }
            }
        }
        if let Some((_, text)) = best {
            let t = text.trim();
            if !t.is_empty() && t != line.text.trim() {
                line.translation = Some(t.to_string());
            }
        }
    }
}

fn finalize_end_times(lines: &mut [LyricLine]) {
    let len = lines.len();
    for i in 0..len {
        let next_start = if i + 1 < len {
            Some(lines[i + 1].start_ms)
        } else {
            None
        };

        if lines[i].end_ms <= lines[i].start_ms {
            lines[i].end_ms = match next_start {
                Some(ns) if ns > lines[i].start_ms => ns,
                _ => lines[i].start_ms.saturating_add(5_000),
            };
        } else if let Some(ns) = next_start {
            // Avoid end time vastly exceeding the next line start.
            if lines[i].end_ms > ns && ns > lines[i].start_ms {
                lines[i].end_ms = ns;
            }
        }

        // Fill in word durations for Enhanced LRC where duration was initially 0.
        let line_end = lines[i].end_ms;
        let wlen = lines[i].words.len();
        for wi in 0..wlen {
            if lines[i].words[wi].duration_ms == 0 {
                let w_next = if wi + 1 < wlen {
                    lines[i].words[wi + 1].start_ms
                } else {
                    line_end
                };
                lines[i].words[wi].duration_ms = w_next.saturating_sub(lines[i].words[wi].start_ms);
            }
        }
    }
}

fn parse_enhanced_words(content: &str) -> (String, Vec<LyricWord>) {
    if !content.contains('<') || !content.contains('>') {
        return (content.to_string(), Vec::new());
    }

    let mut words = Vec::new();
    let mut full = String::new();
    let mut rest = content;

    while let Some(open) = rest.find('<') {
        let prefix = &rest[..open];
        if !prefix.is_empty() && words.is_empty() {
            full.push_str(prefix);
        }
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            full.push_str(&rest[open..]);
            break;
        };
        let tag = &after_open[..close];
        if let Some(ts) = parse_timestamp_ms(tag) {
            let after_close = &after_open[close + 1..];
            let next_open = after_close.find('<').unwrap_or(after_close.len());
            let word_text = &after_close[..next_open];
            full.push_str(word_text);
            if !word_text.is_empty() {
                words.push(LyricWord {
                    start_ms: ts,
                    duration_ms: 0,
                    text: word_text.to_string(),
                });
            }
            rest = &after_close[next_open..];
        } else {
            full.push_str(&rest[open..open + 1 + close + 1]);
            rest = &after_open[close + 1..];
        }
    }

    if words.is_empty() {
        (content.to_string(), Vec::new())
    } else {
        (full, words)
    }
}

/// Parses `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, or `mm:ss` into milliseconds.
pub fn parse_timestamp_ms(tag: &str) -> Option<u64> {
    let t = tag.trim();
    let colon = t.find(':')?;
    let min: u64 = t[..colon].trim().parse().ok()?;
    let rest = &t[colon + 1..];

    let (sec_str, frac_str) = if let Some(dot) = rest.find('.').or_else(|| rest.find(':')) {
        (&rest[..dot], Some(&rest[dot + 1..]))
    } else {
        (rest, None)
    };

    let sec: u64 = sec_str.trim().parse().ok()?;
    let ms: u64 = match frac_str {
        Some(f) => {
            let digits: String = f.chars().take_while(|c| c.is_ascii_digit()).collect();
            match digits.len() {
                0 => 0,
                1 => digits.parse::<u64>().ok()? * 100,
                2 => digits.parse::<u64>().ok()? * 10,
                _ => digits[..3].parse::<u64>().ok()?,
            }
        }
        None => 0,
    };

    Some(min * 60_000 + sec * 1_000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netease_yrc_with_word_timing() {
        let raw = r#"
{"t":0,"c":[{"tx":"作词: 方文山"}]}
[10000,3000](10000,1000,0)故事(11000,1000,0)的小(12000,1000,0)黄花
[15000,2000](15000,1000,0)从出(16000,1000,0)生那年
"#;
        let doc = parse_yrc(raw, "NetEase YRC").unwrap();
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].text, "故事的小黄花");
        assert_eq!(doc.lines[0].words.len(), 3);

        // Halfway through word 2 ("的小", 11000..12000) -> 2 + 1 = 3 UTF-16 code units
        let active = doc.at(11_500).unwrap();
        assert!(active.has_word_timing);
        assert!((active.sung_utf16_pos - 3.0).abs() < 0.05);
    }

    #[test]
    fn parses_standard_lrc_and_attaches_translation() {
        let main = "[00:10.50][01:10.50]Hello world\n[00:15.00]Second line";
        let trans = "[00:10.55]你好世界\n[00:15.10]第二行";
        let mut doc = parse_lrc(main, "LRC").unwrap();
        attach_translation(&mut doc, trans);
        assert_eq!(doc.lines.len(), 3);
        assert_eq!(doc.lines[0].start_ms, 10_500);
        assert_eq!(doc.lines[0].translation.as_deref(), Some("你好世界"));
        assert_eq!(doc.lines[1].translation.as_deref(), Some("第二行"));
    }

    #[test]
    fn parses_enhanced_lrc() {
        let elrc = "[00:05.00]<00:05.00>Hi <00:06.00>there\n[00:08.00]Next";
        let doc = parse_lrc(elrc, "ELRC").unwrap();
        assert_eq!(doc.lines[0].text, "Hi there");
        assert_eq!(doc.lines[0].words.len(), 2);
        assert_eq!(doc.lines[0].words[0].duration_ms, 1000);
        assert_eq!(doc.lines[0].words[1].duration_ms, 2000);
    }
}
