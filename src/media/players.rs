/// Known dedicated music player executables and AppUserModelIds (including Folia!).
const KNOWN_EXECUTABLES: &[&str] = &[
    "folia.exe",
    "folia-major.exe",
    "cloudmusic.exe",
    "qqmusic.exe",
    "spotify.exe",
    "applemusic.exe",
    "wmplayer.exe",
    "kugou.exe",
    "kuwo.exe",
    "kwmusic.exe",
    "foobar2000.exe",
    "musicbee.exe",
    "aimp.exe",
    "tidal.exe",
    "amazon music.exe",
    "deezer.exe",
    "lx-music-desktop.exe",
    "lx music.exe",
    "yesplaymusic.exe",
    "cider.exe",
    "saltplayer.exe",
    "navidrome.exe",
    "potplayermini64.exe",
];

const KNOWN_APP_ID_PREFIXES: &[&str] = &[
    "top.izuna.foliamajor",
    "appleinc.applemusicwin_",
    "microsoft.zunemusic_",
    "spotifyab.spotifymusic_",
    "amazonmobilellc.amazonmusic_",
    "deezer.62021768415af_",
];

pub fn is_folia_app_id(app_id: &str) -> bool {
    let lower = app_id.trim().to_ascii_lowercase();
    lower.contains("foliamajor") || lower.ends_with("folia.exe") || lower.contains("folia-mod")
}

pub fn is_music_player(app_id: &str) -> bool {
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if KNOWN_APP_ID_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    let file_name = lower
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(&lower);
    KNOWN_EXECUTABLES.contains(&file_name)
}

pub fn friendly_name(app_id: &str) -> String {
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return "未知播放器".to_string();
    }
    if is_folia_app_id(trimmed) {
        return "Folia".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("cloudmusic") {
        return "网易云音乐".to_string();
    }
    if lower.contains("qqmusic") {
        return "QQ 音乐".to_string();
    }
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("applemusic") {
        return "Apple Music".to_string();
    }
    if lower.contains("lx-music") || lower.contains("lx music") {
        return "洛雪音乐".to_string();
    }
    if lower.contains("foobar2000") {
        return "foobar2000".to_string();
    }
    if lower.contains("musicbee") {
        return "MusicBee".to_string();
    }
    if lower.contains("msedge") {
        return "Edge".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    let tail = trimmed
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(trimmed);
    tail.strip_suffix(".exe")
        .or_else(|| tail.strip_suffix(".EXE"))
        .unwrap_or(tail)
        .to_string()
}

/// Candidate metadata used to pick the best active SMTC session.
#[derive(Debug, Clone)]
pub struct SessionCandidate {
    pub index: usize,
    pub app_id: String,
    pub is_current: bool,
    pub is_playing: bool,
    pub has_timeline: bool,
}

/// Choose the best SMTC session:
/// 1. Explicit user preference if open
/// 2. Currently playing session (preferring Folia, then Windows "current", then any playing)
/// 3. If the chosen session lacks timeline (e.g. NetEase alongside InfLink-rs), swap to a sibling
///    session with the same `app_id` that reports a timeline!
pub fn pick_session(candidates: &[SessionCandidate], preference: &str) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }

    let pref = preference.trim();
    let explicit = if !pref.is_empty()
        && !pref.eq_ignore_ascii_case("auto")
        && !pref.eq_ignore_ascii_case("smtc")
        && !pref.eq_ignore_ascii_case("folia")
    {
        candidates
            .iter()
            .find(|c| c.app_id.eq_ignore_ascii_case(pref) && c.is_playing)
            .or_else(|| candidates.iter().find(|c| c.app_id.eq_ignore_ascii_case(pref)))
    } else if pref.eq_ignore_ascii_case("folia") {
        candidates.iter().find(|c| is_folia_app_id(&c.app_id))
    } else {
        None
    };

    let chosen = explicit
        .or_else(|| candidates.iter().find(|c| is_folia_app_id(&c.app_id) && c.is_playing))
        .or_else(|| candidates.iter().find(|c| c.is_current && c.is_playing))
        .or_else(|| candidates.iter().find(|c| c.is_playing && is_music_player(&c.app_id)))
        .or_else(|| candidates.iter().find(|c| c.is_playing))
        .or_else(|| candidates.iter().find(|c| is_folia_app_id(&c.app_id)))
        .or_else(|| candidates.iter().find(|c| c.is_current))
        .or_else(|| candidates.first())?;

    if chosen.has_timeline {
        return Some(chosen.index);
    }

    // Sibling session with timeline (e.g., NetEase + InfLink-rs opens two sessions with same app_id).
    let siblings: Vec<&SessionCandidate> = candidates
        .iter()
        .filter(|c| c.index != chosen.index && c.app_id.eq_ignore_ascii_case(&chosen.app_id) && c.has_timeline)
        .collect();

    if chosen.is_playing {
        if let Some(s) = siblings.iter().find(|s| s.is_playing) {
            return Some(s.index);
        }
    } else if let Some(s) = siblings
        .iter()
        .find(|s| s.is_playing)
        .or_else(|| siblings.first())
    {
        return Some(s.index);
    }

    Some(chosen.index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_folia_as_music_player() {
        assert!(is_music_player("top.izuna.foliamajor"));
        assert!(is_music_player("C:\\Program Files\\Folia\\Folia.exe"));
        assert_eq!(friendly_name("top.izuna.foliamajor"), "Folia");
    }

    #[test]
    fn prefers_timeline_sibling_for_netease() {
        let list = vec![
            SessionCandidate {
                index: 0,
                app_id: "cloudmusic.exe".into(),
                is_current: true,
                is_playing: true,
                has_timeline: false,
            },
            SessionCandidate {
                index: 1,
                app_id: "cloudmusic.exe".into(),
                is_current: false,
                is_playing: true,
                has_timeline: true,
            },
        ];
        assert_eq!(pick_session(&list, "auto"), Some(1));
    }

    #[test]
    fn prioritizes_playing_folia() {
        let list = vec![
            SessionCandidate {
                index: 0,
                app_id: "MSEdge".into(),
                is_current: true,
                is_playing: true,
                has_timeline: true,
            },
            SessionCandidate {
                index: 1,
                app_id: "top.izuna.foliamajor".into(),
                is_current: false,
                is_playing: true,
                has_timeline: true,
            },
        ];
        assert_eq!(pick_session(&list, "auto"), Some(1));
    }
}
