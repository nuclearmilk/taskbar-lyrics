/// Normalize track title / artist strings for resilient matching across sources.
pub fn normalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        // Convert fullwidth ASCII to halfwidth.
        let c = match ch {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            '\u{3000}' => ' ',
            _ => ch,
        };
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

/// Strip parenthetical version tags like `(Live)`, `（伴奏）`, `[Explicit]`.
pub fn strip_brackets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut depth: i32 = 0;
    for ch in input.chars() {
        match ch {
            '(' | '（' | '[' | '【' => depth += 1,
            ')' | '）' | ']' | '】' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// Clean browser video titles like `"Artist - Song Title"` when the prefix matches the artist.
pub fn prepare_query_title(title: &str, artist: &str, is_known_player: bool) -> String {
    let t = title.trim();
    if is_known_player {
        return t.to_string();
    }
    if let Some(pos) = t.find(" - ") {
        let prefix = normalize(&t[..pos]);
        if !prefix.is_empty() && prefix == normalize(artist) {
            let tail = t[pos + 3..].trim();
            if !tail.is_empty() {
                return tail.to_string();
            }
        }
    }
    t.to_string()
}

/// Score a lyric search candidate against the playing track.
/// Exact title + artist = 6.0; exact title + matching duration = 5.5+.
pub fn score_candidate(
    query_title: &str,
    query_artist: &str,
    query_duration_ms: u64,
    cand_title: &str,
    cand_artist: &str,
    cand_duration_ms: u64,
) -> (f64, bool) {
    let qt = normalize(query_title);
    let ct = normalize(cand_title);
    let qt_bare = normalize(&strip_brackets(query_title));
    let ct_bare = normalize(&strip_brackets(cand_title));

    let (title_score, title_matched) = if !qt.is_empty() && qt == ct {
        (4.0, true)
    } else if !qt_bare.is_empty() && qt_bare == ct_bare {
        (3.5, true)
    } else if !qt_bare.is_empty() && (ct.contains(&qt_bare) || qt.contains(&ct_bare)) {
        (2.2, true)
    } else {
        (0.0, false)
    };

    let qa = normalize(query_artist);
    let ca = normalize(cand_artist);
    let artist_score = if qa.is_empty() || ca.is_empty() {
        0.5
    } else if qa == ca {
        2.0
    } else if ca.contains(&qa) || qa.contains(&ca) {
        1.5
    } else {
        0.0
    };

    let dur_score = if query_duration_ms > 0 && cand_duration_ms > 0 {
        let diff_ms = query_duration_ms.abs_diff(cand_duration_ms);
        if diff_ms <= 2_000 {
            1.8
        } else if diff_ms <= 5_000 {
            1.0
        } else if diff_ms <= 12_000 {
            0.2
        } else {
            -1.5
        }
    } else {
        0.0
    };

    (title_score + artist_score + dur_score, title_matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_exact_match_highest() {
        let (s1, m1) = score_candidate("晴天", "周杰伦", 269_000, "晴天", "周杰伦", 269_500);
        let (s2, _) = score_candidate("晴天", "周杰伦", 269_000, "晴天 (Live)", "翻唱", 240_000);
        assert!(m1);
        assert!(s1 > 7.0);
        assert!(s1 > s2 + 3.0);
    }

    #[test]
    fn strips_browser_artist_prefix() {
        assert_eq!(
            prepare_query_title("YOASOBI - Idol", "YOASOBI", false),
            "Idol"
        );
        assert_eq!(
            prepare_query_title("YOASOBI - Idol", "YOASOBI", true),
            "YOASOBI - Idol"
        );
    }
}
