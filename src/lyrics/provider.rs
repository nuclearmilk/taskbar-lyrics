use crate::config::AppConfig;
use crate::lyrics::matcher::{prepare_query_title, score_candidate};
use crate::lyrics::parser::{attach_translation, parse_lrc, parse_yrc};
use crate::lyrics::LyricDocument;
use crate::media::MediaSnapshot;
use serde::Deserialize;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::Duration;
use tracing::{debug, info};

#[derive(Clone)]
pub struct LyricsProvider {
    client: reqwest::Client,
    cache_dir: PathBuf,
}

impl LyricsProvider {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .user_agent("TaskbarLyrics/0.1 (Windows)")
            .build()
            .unwrap_or_default();
        let cache_dir = AppConfig::cache_dir();
        let _ = fs::create_dir_all(&cache_dir);
        Self { client, cache_dir }
    }

    fn cache_path(&self, track_key: &str) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        track_key.hash(&mut hasher);
        self.cache_dir.join(format!("{:016x}.json", hasher.finish()))
    }

    pub fn load_cached(&self, track_key: &str) -> Option<LyricDocument> {
        let raw = fs::read_to_string(self.cache_path(track_key)).ok()?;
        serde_json::from_str(&raw).ok()
    }

    fn save_cache(&self, track_key: &str, doc: &LyricDocument) {
        let _ = fs::create_dir_all(&self.cache_dir);
        if let Ok(json) = serde_json::to_string(doc) {
            let _ = fs::write(self.cache_path(track_key), json);
        }
    }

    pub fn clear_cached(&self, track_key: &str) {
        let _ = fs::remove_file(self.cache_path(track_key));
    }

    /// Fetch lyrics for the given snapshot:
    /// 1. Disk cache (unless `force_refresh`)
    /// 2. Folia direct NetEase song ID fast-path (exact YRC + translation!)
    /// 3. NetEase Cloud Music search + lyric v1
    /// 4. LRCLIB synced lyrics fallback
    pub async fn fetch(
        &self,
        snap: &MediaSnapshot,
        lookup_other_players: bool,
        force_refresh: bool,
    ) -> Option<LyricDocument> {
        let is_known = snap.origin.is_known_music_player();
        if !is_known && !lookup_other_players {
            return None;
        }

        let key = snap.track_key();
        if !force_refresh {
            if let Some(cached) = self.load_cached(&key) {
                debug!(title = %snap.title, source = %cached.source_name, "Loaded lyrics from cache");
                return Some(cached);
            }
        }

        // Fast path: Folia Stage API provides exact NetEase song ID.
        if let Some(hint) = &snap.provider_hint {
            if hint.provider.eq_ignore_ascii_case("netease") {
                if let Ok(song_id) = hint.track_id.parse::<u64>() {
                    if let Some(doc) = self.fetch_netease_by_id(song_id).await {
                        info!(title = %snap.title, song_id, "Fetched exact NetEase lyrics via Folia ID");
                        self.save_cache(&key, &doc);
                        return Some(doc);
                    }
                }
            }
        }

        let query_title = prepare_query_title(&snap.title, &snap.artist, is_known);
        let min_score = if is_known { 3.5 } else { 5.2 };

        // Primary online source: NetEase Cloud Music (supports word-by-word YRC + translation).
        if let Some(doc) = self
            .search_netease(&query_title, &snap.artist, snap.duration_ms, min_score, is_known)
            .await
        {
            info!(title = %snap.title, source = %doc.source_name, "Fetched lyrics from NetEase");
            self.save_cache(&key, &doc);
            return Some(doc);
        }

        // Secondary online source: LRCLIB (excellent global/English/Japanese synced catalog).
        if let Some(doc) = self
            .search_lrclib(&query_title, &snap.artist, &snap.album, snap.duration_ms, min_score, is_known)
            .await
        {
            info!(title = %snap.title, source = %doc.source_name, "Fetched lyrics from LRCLIB");
            self.save_cache(&key, &doc);
            return Some(doc);
        }

        None
    }

    async fn fetch_netease_by_id(&self, song_id: u64) -> Option<LyricDocument> {
        let url = format!(
            "https://music.163.com/api/song/lyric/v1?id={song_id}&lv=1&kv=1&tv=-1&yv=1&ytv=1"
        );
        let resp = self
            .client
            .get(&url)
            .header("Referer", "https://music.163.com/")
            .send()
            .await
            .ok()?;
        let data: NeteaseLyricResp = resp.json().await.ok()?;

        // Prefer word-by-word YRC, then standard LRC.
        let mut doc = data
            .yrc
            .as_ref()
            .and_then(|b| b.lyric.as_deref())
            .and_then(|raw| parse_yrc(raw, "NetEase YRC"))
            .or_else(|| {
                data.lrc
                    .as_ref()
                    .and_then(|b| b.lyric.as_deref())
                    .and_then(|raw| parse_lrc(raw, "NetEase LRC"))
            })?;

        let trans = data
            .ytlrc
            .as_ref()
            .and_then(|b| b.lyric.as_deref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                data.tlyric
                    .as_ref()
                    .and_then(|b| b.lyric.as_deref())
                    .filter(|s| !s.trim().is_empty())
            });
        if let Some(t) = trans {
            attach_translation(&mut doc, t);
        }

        Some(doc)
    }

    async fn search_netease(
        &self,
        title: &str,
        artist: &str,
        duration_ms: u64,
        min_score: f64,
        is_known: bool,
    ) -> Option<LyricDocument> {
        let keyword = if artist.trim().is_empty() {
            title.to_string()
        } else {
            format!("{} {}", title, artist)
        };
        let url = format!(
            "https://music.163.com/api/search/get/web?s={}&type=1&limit=8&offset=0",
            urlencoding::encode(&keyword)
        );
        let resp = self
            .client
            .get(&url)
            .header("Referer", "https://music.163.com/")
            .send()
            .await
            .ok()?;
        let data: NeteaseSearchResp = resp.json().await.ok()?;
        let songs = data.result?.songs?;

        let mut ranked: Vec<(f64, u64)> = songs
            .into_iter()
            .filter_map(|s| {
                let artists = s
                    .artists
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.name)
                    .collect::<Vec<_>>()
                    .join(" ");
                let (score, title_ok) =
                    score_candidate(title, artist, duration_ms, &s.name, &artists, s.duration.unwrap_or(0));
                if score >= min_score && (is_known || title_ok) {
                    Some((score, s.id))
                } else {
                    None
                }
            })
            .collect();

        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        for (_, song_id) in ranked.into_iter().take(3) {
            if let Some(doc) = self.fetch_netease_by_id(song_id).await {
                return Some(doc);
            }
        }
        None
    }

    async fn search_lrclib(
        &self,
        title: &str,
        artist: &str,
        album: &str,
        duration_ms: u64,
        min_score: f64,
        is_known: bool,
    ) -> Option<LyricDocument> {
        // 1. Exact GET when we have title + artist
        if !artist.trim().is_empty() {
            let mut url = format!(
                "https://lrclib.net/api/get?track_name={}&artist_name={}",
                urlencoding::encode(title),
                urlencoding::encode(artist)
            );
            if !album.trim().is_empty() {
                url.push_str(&format!("&album_name={}", urlencoding::encode(album)));
            }
            if duration_ms > 0 {
                url.push_str(&format!("&duration={}", (duration_ms as f64 / 1000.0).round() as u64));
            }
            if let Ok(resp) = self.client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(item) = resp.json::<LrclibItem>().await {
                        if let Some(synced) = item.synced_lyrics.as_deref() {
                            if let Some(doc) = parse_lrc(synced, "LRCLIB") {
                                return Some(doc);
                            }
                        }
                    }
                }
            }
        }

        // 2. Search fallback
        let q = if artist.trim().is_empty() {
            title.to_string()
        } else {
            format!("{} {}", title, artist)
        };
        let url = format!("https://lrclib.net/api/search?q={}", urlencoding::encode(&q));
        let resp = self.client.get(&url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let items: Vec<LrclibItem> = resp.json().await.ok()?;
        let mut best: Option<(f64, String)> = None;

        for item in items {
            let Some(synced) = item.synced_lyrics else {
                continue;
            };
            let cand_dur = item.duration.map(|d| (d * 1000.0).round() as u64).unwrap_or(0);
            let (score, title_ok) = score_candidate(
                title,
                artist,
                duration_ms,
                item.track_name.as_deref().unwrap_or(""),
                item.artist_name.as_deref().unwrap_or(""),
                cand_dur,
            );
            if score >= min_score && (is_known || title_ok) {
                if best.as_ref().map_or(true, |(bs, _)| score > *bs) {
                    best = Some((score, synced));
                }
            }
        }

        best.and_then(|(_, synced)| parse_lrc(&synced, "LRCLIB"))
    }
}

#[derive(Deserialize)]
struct NeteaseLyricBranch {
    lyric: Option<String>,
}

#[derive(Deserialize)]
struct NeteaseLyricResp {
    lrc: Option<NeteaseLyricBranch>,
    yrc: Option<NeteaseLyricBranch>,
    tlyric: Option<NeteaseLyricBranch>,
    ytlrc: Option<NeteaseLyricBranch>,
}

#[derive(Deserialize)]
struct NeteaseSearchResp {
    result: Option<NeteaseSearchResult>,
}

#[derive(Deserialize)]
struct NeteaseSearchResult {
    songs: Option<Vec<NeteaseSong>>,
}

#[derive(Deserialize)]
struct NeteaseSong {
    id: u64,
    name: String,
    duration: Option<u64>,
    artists: Option<Vec<NeteaseArtist>>,
}

#[derive(Deserialize)]
struct NeteaseArtist {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibItem {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
}
