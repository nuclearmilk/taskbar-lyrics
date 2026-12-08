pub mod matcher;
pub mod parser;
pub mod provider;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    #[serde(default)]
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricDocument {
    pub source_name: String,
    pub lines: Vec<LyricLine>,
    pub is_synced: bool,
}

/// Active line slice computed for the current playback timestamp.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ActiveLyric {
    pub line_index: usize,
    pub text: String,
    pub translation: Option<String>,
    /// Overall line progress in `0.0..=1.0`.
    pub line_progress: f32,
    /// Exact fractional UTF-16 code-unit position for smooth karaoke sweep (word-level when YRC/ELRC is present).
    pub sung_utf16_pos: f32,
    pub has_word_timing: bool,
}

impl LyricDocument {
    /// Locate the active line and karaoke progress at `position_ms`.
    pub fn at(&self, position_ms: u64) -> Option<ActiveLyric> {
        if self.lines.is_empty() {
            return None;
        }
        if !self.is_synced {
            let line = &self.lines[0];
            return Some(ActiveLyric {
                line_index: 0,
                text: line.text.clone(),
                translation: line.translation.clone(),
                line_progress: 1.0,
                sung_utf16_pos: line.text.encode_utf16().count() as f32,
                has_word_timing: false,
            });
        }

        // Binary search for the last line with start_ms <= position_ms.
        let idx = self.lines.partition_point(|l| l.start_ms <= position_ms);
        if idx == 0 {
            return None;
        }
        let line_idx = idx - 1;
        let line = &self.lines[line_idx];

        let line_dur = line.end_ms.saturating_sub(line.start_ms).max(1) as f32;
        let line_progress =
            ((position_ms.saturating_sub(line.start_ms)) as f32 / line_dur).clamp(0.0, 1.0);

        let (sung_utf16_pos, has_word_timing) = if !line.words.is_empty() {
            let mut utf16_acc = 0.0f32;
            for w in &line.words {
                let w_utf16 = w.text.encode_utf16().count() as f32;
                let w_end = w.start_ms.saturating_add(w.duration_ms);
                if position_ms >= w_end {
                    utf16_acc += w_utf16;
                } else if position_ms > w.start_ms {
                    let frac = if w.duration_ms > 0 {
                        ((position_ms - w.start_ms) as f32 / w.duration_ms as f32).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    utf16_acc += w_utf16 * frac;
                    break;
                } else {
                    break;
                }
            }
            (utf16_acc, true)
        } else {
            let total_utf16 = line.text.encode_utf16().count() as f32;
            (total_utf16 * line_progress, false)
        };

        Some(ActiveLyric {
            line_index: line_idx,
            text: line.text.clone(),
            translation: line.translation.clone(),
            line_progress,
            sung_utf16_pos,
            has_word_timing,
        })
    }
}
