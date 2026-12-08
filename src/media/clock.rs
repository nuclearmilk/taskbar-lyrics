use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Smooth local playhead anchored to player timeline reports.
/// Inspired by Lyricod's MediaClock: deduplicates repeated pause-time reports and compensates
/// elapsed wall-clock time since `sampled_at_epoch_ms`.
#[derive(Debug, Clone)]
pub struct MediaClock {
    anchor_pos_ms: f64,
    anchor_instant: Instant,
    is_playing: bool,
    duration_ms: u64,
    last_timeline_key: Option<(u64, i64)>,
    paused_since: Option<Instant>,
}

impl Default for MediaClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaClock {
    pub fn new() -> Self {
        Self {
            anchor_pos_ms: 0.0,
            anchor_instant: Instant::now(),
            is_playing: false,
            duration_ms: 0,
            last_timeline_key: None,
            paused_since: None,
        }
    }

    pub fn reset(&mut self) {
        self.anchor_pos_ms = 0.0;
        self.anchor_instant = Instant::now();
        self.is_playing = false;
        self.duration_ms = 0;
        self.last_timeline_key = None;
        self.paused_since = None;
    }

    /// Apply a new report from SMTC or Folia Stage API.
    pub fn apply_report(
        &mut self,
        position_ms: u64,
        duration_ms: u64,
        sampled_at_epoch_ms: i64,
        is_playing: bool,
        has_timeline: bool,
        track_changed: bool,
        now: Instant,
    ) {
        let now_epoch_ms = current_epoch_ms();
        self.apply_report_at(
            position_ms,
            duration_ms,
            sampled_at_epoch_ms,
            is_playing,
            has_timeline,
            track_changed,
            now,
            now_epoch_ms,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_report_at(
        &mut self,
        position_ms: u64,
        duration_ms: u64,
        sampled_at_epoch_ms: i64,
        is_playing: bool,
        has_timeline: bool,
        track_changed: bool,
        now: Instant,
        now_epoch_ms: i64,
    ) {
        let current_est = if track_changed {
            0.0
        } else {
            self.position_ms_at(now) as f64
        };

        let timeline_key = if has_timeline {
            Some((position_ms, sampled_at_epoch_ms))
        } else {
            None
        };

        // Only re-anchor from the reported position if it's a fresh report (not a stale repeated
        // timestamp resent on resume) or a brand new track.
        let fresh = timeline_key.is_some() && (track_changed || timeline_key != self.last_timeline_key);
        self.last_timeline_key = timeline_key;

        let mut next_pos = current_est;
        if fresh {
            next_pos = position_ms as f64;
            if is_playing && sampled_at_epoch_ms > 0 {
                let elapsed = now_epoch_ms - sampled_at_epoch_ms;
                // Only apply reasonable positive drift compensation (0..24h).
                if (0..=86_400_000).contains(&elapsed) {
                    next_pos += elapsed as f64;
                }
            }
        }

        if duration_ms > 0 {
            next_pos = next_pos.clamp(0.0, duration_ms as f64);
        } else {
            next_pos = next_pos.max(0.0);
        }

        // Update paused_since tracker.
        if is_playing {
            self.paused_since = None;
        } else if self.is_playing || self.paused_since.is_none() || track_changed {
            self.paused_since = Some(now);
        }

        self.anchor_pos_ms = next_pos;
        self.anchor_instant = now;
        self.is_playing = is_playing;
        self.duration_ms = duration_ms;
    }

    #[allow(dead_code)]
    pub fn position_ms(&self) -> u64 {
        self.position_ms_at(Instant::now())
    }

    pub fn position_ms_at(&self, now: Instant) -> u64 {
        let mut pos = self.anchor_pos_ms;
        if self.is_playing {
            let dt = now.saturating_duration_since(self.anchor_instant);
            pos += dt.as_secs_f64() * 1000.0;
        }
        if self.duration_ms > 0 {
            pos = pos.clamp(0.0, self.duration_ms as f64);
        } else {
            pos = pos.max(0.0);
        }
        pos.round() as u64
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn paused_duration_secs(&self, now: Instant) -> u64 {
        match self.paused_since {
            Some(since) if !self.is_playing => now.saturating_duration_since(since).as_secs(),
            _ => 0,
        }
    }
}

pub fn current_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn advances_smoothly_while_playing_and_ignores_stale_resume_timestamp() {
        let mut clock = MediaClock::new();
        let t0 = Instant::now();

        // Start playing at 10s, sampled 200ms ago -> compensated to 10.2s
        clock.apply_report_at(10_000, 180_000, 1_000_000, true, true, true, t0, 1_000_200);
        assert_eq!(clock.position_ms_at(t0), 10_200);

        // 3s later -> 13.2s
        let t1 = t0 + Duration::from_secs(3);
        assert_eq!(clock.position_ms_at(t1), 13_200);

        // Pause reported at 13.2s
        clock.apply_report_at(13_200, 180_000, 1_003_200, false, true, false, t1, 1_003_200);
        let t2 = t1 + Duration::from_secs(10);
        assert_eq!(clock.position_ms_at(t2), 13_200);

        // Player resumes but resends the EXACT same stale (13200, 1_003_200) timeline!
        // Clock MUST NOT jump forward by 10s!
        clock.apply_report_at(13_200, 180_000, 1_003_200, true, true, false, t2, 1_013_200);
        assert_eq!(clock.position_ms_at(t2), 13_200);

        // 1s after resume -> 14.2s
        let t3 = t2 + Duration::from_secs(1);
        assert_eq!(clock.position_ms_at(t3), 14_200);
    }

    #[test]
    fn clamps_to_duration() {
        let mut clock = MediaClock::new();
        let t0 = Instant::now();
        clock.apply_report_at(59_000, 60_000, 1_000, true, true, true, t0, 1_000);
        assert_eq!(clock.position_ms_at(t0 + Duration::from_secs(10)), 60_000);
    }
}
