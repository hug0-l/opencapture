//! CapturePush package-deploy model: S3 key composition, HLS/MPD manifest
//! parsing, incremental playlist prefix publishing and queue/retry state.
//!
//! Key differences from the streaming service push path:
//! * Capture key = target path (one leading `/` stripped) + relative path joined
//!   with `\` then converted to `/`; a non-blank Mimir asset name is prefixed onto
//!   the target first.
//! * Manifests are never gated on `#EXT-X-ENDLIST`; HLS media playlists are
//!   tail-parsed incrementally and only the prefix ending at the pushed segment's
//!   line is uploaded (monotonic per playlist).
//! * MPD `SegmentTemplate` expands `$Number$`; publishing stops after two misses
//!   and holds one file lag.
//! * A first dispatch gets up to 3 local tries; later rounds get 1. Failed files
//!   retry up to 3 outer attempts and are then abandoned, except master playlists
//!   which retry forever.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushFileState {
    Idle = 1,
    Pushing = 2,
    Pushed = 3,
    Failed = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushEntry {
    pub rel_path: String,
    pub state: PushFileState,
    pub attempts: u32,
    pub is_master: bool,
    pub bytes_uploaded: usize,
}

/// Compose a CapturePush S3 object key.
pub fn compose_capture_key(target_path: &str, rel_path: &str, mimir_asset_name: Option<&str>) -> String {
    let target = target_path.strip_prefix('/').unwrap_or(target_path);
    let asset = mimir_asset_name.map(str::trim).filter(|s| !s.is_empty());
    let joined = match asset {
        Some(asset) if target.is_empty() => format!("{asset}\\{rel_path}"),
        Some(asset) => format!(
            "{}\\{}\\{rel_path}",
            target.trim_end_matches(['\\', '/']),
            asset.trim_matches(['\\', '/'])
        ),
        None if target.is_empty() => rel_path.to_string(),
        None => format!(
            "{}\\{rel_path}",
            target.trim_end_matches(['\\', '/'])
        ),
    };
    joined.replace('\\', "/")
}

/// Compose a MediaFramework (streaming service) S3 key: `s3Path + "/" + fileName`.
pub fn compose_live_s3_key(s3_path: &str, file_name: &str) -> String {
    format!("{}/{}", s3_path.trim_end_matches('/'), file_name.trim_start_matches('/'))
}

/// Byte offset just past the line containing `segment_line` in a playlist.
/// Searches a tail window starting at 2048 bytes and doubling to the full file.
pub fn find_segment_bytes_to_push(playlist: &[u8], segment_line: &str) -> Option<usize> {
    let needle = segment_line.trim().as_bytes();
    if needle.is_empty() {
        return None;
    }
    let len = playlist.len();
    let mut window = 2048usize;
    loop {
        let start = len.saturating_sub(window);
        let mut i = start;
        while i < len {
            // Find start of a line at or after `i`.
            let line_start = if i == 0 || playlist[i - 1] == b'\n' { i } else {
                match playlist[i..].iter().position(|b| *b == b'\n') {
                    Some(off) => i + off + 1,
                    None => break,
                }
            };
            if line_start >= len {
                break;
            }
            let line_end = playlist[line_start..]
                .iter()
                .position(|b| *b == b'\n')
                .map(|off| line_start + off)
                .unwrap_or(len);
            let content_end = if line_end > line_start && playlist[line_end - 1] == b'\r' {
                line_end - 1
            } else {
                line_end
            };
            let line = &playlist[line_start..content_end];
            if line == needle {
                return Some(if line_end < len { line_end + 1 } else { line_end });
            }
            if line_end >= len {
                break;
            }
            i = line_end + 1;
        }
        if window >= len {
            return None;
        }
        window = window.saturating_mul(2).min(len.max(1));
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MasterPlaylist {
    pub variant_uris: Vec<String>,
    pub media_uris: Vec<String>,
    pub is_master: bool,
}

/// Parse master-playlist directives: `#EXT-X-STREAM-INF` next non-comment line and
/// `#EXT-X-MEDIA` `URI="..."` attributes.
pub fn parse_master_playlist(text: &str) -> MasterPlaylist {
    let mut out = MasterPlaylist::default();
    let lines: Vec<&str> = text.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.starts_with("#EXT-X-STREAM-INF") {
            out.is_master = true;
            for next in lines.iter().skip(i + 1) {
                let cand = next.trim();
                if cand.is_empty() || cand.starts_with('#') {
                    continue;
                }
                out.variant_uris.push(cand.to_string());
                break;
            }
        } else if line.starts_with("#EXT-X-MEDIA") {
            if let Some(uri) = extract_attribute(line, "URI") {
                out.is_master = true;
                out.media_uris.push(uri);
            }
        }
    }
    out
}

fn extract_attribute(line: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = line.find(&pat)? + pat.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Incremental media-playlist parser. Feed the growing file bytes; returns newly
/// completed segment URIs (`#EXTINF` followed by the next non-comment line).
#[derive(Debug, Clone, Default)]
pub struct MediaPlaylistParser {
    offset: usize,
    pending_extinf: bool,
}

impl MediaPlaylistParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        if self.offset >= bytes.len() {
            return out;
        }
        let slice = &bytes[self.offset..];
        let Some(last_nl) = slice.iter().rposition(|b| *b == b'\n') else {
            return out;
        };
        let complete = &slice[..=last_nl];
        let text = String::from_utf8_lossy(complete);
        for raw in text.lines() {
            let line = raw.trim();
            if line.starts_with("#EXTINF") {
                self.pending_extinf = true;
            } else if line.is_empty() || line.starts_with('#') {
                // Other tags do not clear a pending #EXTINF.
            } else if self.pending_extinf {
                out.push(line.to_string());
                self.pending_extinf = false;
            }
        }
        self.offset += complete.len();
        out
    }
}

/// Expand MPD `SegmentTemplate` `$Number$` (and `$Number%0Nd$`) for the given
/// `$RepresentationID$`.
pub fn expand_mpd_template(template: &str, rep_id: &str, number: u64) -> String {
    let base = template.replace("$RepresentationID$", rep_id);
    let mut out = String::new();
    let mut rest = base.as_str();
    while let Some(pos) = rest.find("$Number") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "$Number".len()..];
        if let Some(mod_rest) = after.strip_prefix('%') {
            if let Some(end) = mod_rest.find('$') {
                let fmt = &mod_rest[..end];
                let width: usize = fmt
                    .strip_prefix('0')
                    .and_then(|s| s.strip_suffix('d'))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                out.push_str(&format!("{number:0width$}", width = width));
                if let Some(fmtpos) = mod_rest.find("d$") {
                    rest = &mod_rest[fmtpos + 2..];
                } else {
                    rest = &mod_rest[end + 1..];
                }
                continue;
            }
        }
        if let Some(tail) = after.strip_prefix('$') {
            out.push_str(&number.to_string());
            rest = tail;
        } else {
            out.push('$');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Parse `Media` and `Initialization` attributes from an MPD SegmentTemplate.
pub fn parse_mpd_segment_template(xml: &str) -> Option<(String, String)> {
    let pos = xml.find("<SegmentTemplate")?;
    let rest = &xml[pos..];
    let end = rest.find('>')?;
    let tag = &rest[..=end];
    let media = extract_attribute(tag, "media")?;
    let init = extract_attribute(tag, "initialization").unwrap_or_default();
    Some((init, media))
}

/// Plan MPD segment numbers: require at least `lag + 1` files available, stop
/// after `max_misses` consecutive gaps.
pub fn plan_mpd_numbers(present: &[u64], max_misses: usize, lag: usize) -> Vec<u64> {
    let mut nums = present.to_vec();
    nums.sort_unstable();
    nums.dedup();
    if nums.len() <= lag {
        return Vec::new();
    }
    let limit = nums[nums.len() - 1 - lag];
    let first = nums[0];
    let mut out = Vec::new();
    let mut misses = 0usize;
    let mut n = first;
    while n <= limit {
        if nums.binary_search(&n).is_ok() {
            out.push(n);
            misses = 0;
        } else {
            misses += 1;
            if misses >= max_misses {
                break;
            }
        }
        n += 1;
    }
    out
}

/// Retry policy constants.
pub const FIRST_ROUND_LOCAL_TRIES: u32 = 3;
pub const LATER_ROUND_LOCAL_TRIES: u32 = 1;
pub const OUTER_ATTEMPT_LIMIT: u32 = 3;
pub const THROTTLED_FIRST_SLEEP_MS: (u64, u64) = (500, 1500);
pub const TRANSIENT_FIRST_SLEEP_MS: (u64, u64) = (150, 350);
pub const THROTTLED_RETRY_MS: (u64, u64) = (2000, 5000);
pub const TRANSIENT_RETRY_MS: (u64, u64) = (800, 1200);

pub fn local_tries(attempts_so_far: u32) -> u32 {
    if attempts_so_far == 0 {
        FIRST_ROUND_LOCAL_TRIES
    } else {
        LATER_ROUND_LOCAL_TRIES
    }
}

/// Master-first push queue with monotonic playlist prefix tracking and retries.
#[derive(Debug, Clone, Default)]
pub struct PushQueue {
    pub entries: Vec<PushEntry>,
    pub playlist_prefix: HashMap<String, usize>,
}

impl PushQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add files; the entry whose relative path equals `master_name` is flagged as
    /// the master playlist and sorted ahead of the others.
    pub fn add_files(&mut self, files: &[(&str, bool)]) {
        let mut rebuilt = Vec::new();
        for (path, is_master) in files {
            if let Some(existing) = self.entries.iter_mut().find(|e| e.rel_path == *path) {
                existing.is_master |= *is_master;
                continue;
            }
            rebuilt.push(PushEntry {
                rel_path: (*path).to_string(),
                state: PushFileState::Idle,
                attempts: 0,
                is_master: *is_master,
                bytes_uploaded: 0,
            });
        }
        self.entries.extend(rebuilt);
        self.entries.sort_by_key(|e| !e.is_master);
    }

    /// Next `Idle` entry index (master entries are kept at the front).
    pub fn next_ready(&self) -> Option<usize> {
        self.entries.iter().position(|e| e.state == PushFileState::Idle)
    }

    /// Mark an entry pushed. When `bytes` is supplied for a playlist prefix, the
    /// monotonic guard rejects shorter prefixes than already uploaded (returns
    /// `false` and leaves the recorded prefix unchanged).
    pub fn complete(&mut self, idx: usize, prefix_bytes: Option<usize>) -> bool {
        let path = self.entries[idx].rel_path.clone();
        if let Some(bytes) = prefix_bytes {
            let prev = self.playlist_prefix.get(&path).copied().unwrap_or(0);
            if bytes < prev {
                return false;
            }
            self.playlist_prefix.insert(path, bytes);
            self.entries[idx].bytes_uploaded = bytes;
        }
        self.entries[idx].state = PushFileState::Pushed;
        self.entries[idx].attempts += 1;
        true
    }

    /// Record a failed round. Master playlists reset to Idle and retry forever;
    /// other files become Failed after 3 outer attempts.
    pub fn fail(&mut self, idx: usize) {
        self.entries[idx].attempts += 1;
        if self.entries[idx].is_master || self.entries[idx].attempts < OUTER_ATTEMPT_LIMIT {
            self.entries[idx].state = PushFileState::Idle;
        } else {
            self.entries[idx].state = PushFileState::Failed;
        }
    }

    pub fn abandoned(&self) -> usize {
        self.entries.iter().filter(|e| e.state == PushFileState::Failed).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_key_composition_normalises_slashes_and_asset() {
        assert_eq!(compose_capture_key("/bucket/media", "seg/000.ts", None), "bucket/media/seg/000.ts");
        assert_eq!(compose_capture_key("media\\", "000.ts", None), "media/000.ts");
        assert_eq!(compose_capture_key("/bucket", "000.ts", Some("assetA")), "bucket/assetA/000.ts");
        assert_eq!(compose_capture_key("", "live.00000.jpg", None), "live.00000.jpg");
        assert_eq!(compose_capture_key("/bucket", "000.ts", Some("   ")), "bucket/000.ts");
        assert_eq!(compose_live_s3_key("out/", "/seg.ts"), "out/seg.ts");
    }

    #[test]
    fn master_and_media_playlist_parsing() {
        let master = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"en\",URI=\"audio/en.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1000\nvideo/720p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2000\n#COMMENT\nvideo/1080p.m3u8\n";
        let parsed = parse_master_playlist(master);
        assert!(parsed.is_master);
        assert_eq!(parsed.variant_uris, vec!["video/720p.m3u8", "video/1080p.m3u8"]);
        assert_eq!(parsed.media_uris, vec!["audio/en.m3u8"]);
        let media = "#EXTM3U\n#EXTINF:2.0,\nseg0.ts\n#EXTINF:2.0,\nseg1.ts\n#EXTINF:2.0,\n";
        let mut parser = MediaPlaylistParser::new();
        assert_eq!(parser.feed(media.as_bytes()), vec!["seg0.ts", "seg1.ts"]);
        assert!(parser.feed(media.as_bytes()).is_empty());
        let extended = format!("{media}seg2.ts\n");
        assert_eq!(parser.feed(extended.as_bytes()), vec!["seg2.ts"]);
    }

    #[test]
    fn prefix_byte_offsets_handle_crlf_and_large_prefixes() {
        let mut pl = String::from("#EXTM3U\n");
        for i in 0..5000 {
            pl.push_str("#EXTINF:2.0,\n");
            pl.push_str(&format!("segments/名字-{i:05}.ts\n"));
        }
        let needle = "segments/名字-04000.ts";
        let bytes = pl.as_bytes();
        let off = find_segment_bytes_to_push(bytes, needle).unwrap();
        assert_eq!(&bytes[off - needle.len() - 1..off], format!("{needle}\n").as_bytes());
        // CRLF line endings are included up to and including the \n.
        let crlf = b"#EXTM3U\r\n#EXTINF:2,\r\nseg0.ts\r\n#EXTINF:2,\r\n";
        let off = find_segment_bytes_to_push(crlf, "seg0.ts").unwrap();
        assert_eq!(&crlf[..off], b"#EXTM3U\r\n#EXTINF:2,\r\nseg0.ts\r\n");
        assert_eq!(find_segment_bytes_to_push(crlf, "missing.ts"), None);
    }

    #[test]
    fn mpd_template_expansion_and_planning() {
        let xml = r#"<MPD><SegmentTemplate timescale="1000" initialization="$RepresentationID$/init.mp4" media="$RepresentationID$/seg-$Number%05d$.m4s" /></MPD>"#;
        let (init, media) = parse_mpd_segment_template(xml).unwrap();
        assert_eq!(expand_mpd_template(&init, "v1", 7), "v1/init.mp4");
        assert_eq!(expand_mpd_template(&media, "v1", 7), "v1/seg-00007.m4s");
        assert_eq!(expand_mpd_template("seg-$Number$.m4s", "v", 42), "seg-42.m4s");
        // One-file lag: 5..=8 with 1 present (9) -> only 5..=8 are eligible.
        assert_eq!(plan_mpd_numbers(&[5, 6, 7, 8, 9], 2, 1), vec![5, 6, 7, 8]);
        // Two consecutive misses stop the plan.
        assert_eq!(plan_mpd_numbers(&[1, 2, 5, 6], 2, 0), vec![1, 2]);
        assert_eq!(plan_mpd_numbers(&[1, 2, 5, 6, 8, 9], 2, 0), vec![1, 2]);
        // Non-consecutive gaps reset the miss counter.
        assert_eq!(plan_mpd_numbers(&[1, 2, 4, 6, 7], 2, 0), vec![1, 2, 4, 6, 7]);
        assert!(plan_mpd_numbers(&[1], 2, 1).is_empty());
    }

    #[test]
    fn queue_master_first_monotonic_prefix_and_retries() {
        let mut q = PushQueue::new();
        q.add_files(&[("seg0.ts", false), ("index.m3u8", true)]);
        assert_eq!(q.entries[0].rel_path, "index.m3u8");
        let master = q.next_ready().unwrap();
        assert!(q.entries[master].is_master);
        assert!(q.complete(master, None));
        let seg = q.next_ready().unwrap();
        assert_eq!(q.entries[seg].rel_path, "seg0.ts");
        assert!(q.complete(seg, Some(100)));
        assert!(!q.complete(seg, Some(90))); // shorter prefix rejected
        assert_eq!(q.playlist_prefix["seg0.ts"], 100);
        assert!(q.complete(seg, Some(150)));
        assert_eq!(q.playlist_prefix["seg0.ts"], 150);

        // Second file fails 3 times and is abandoned; master retries forever.
        q.add_files(&[("seg1.ts", false)]);
        let idx = q.entries.iter().position(|e| e.rel_path == "seg1.ts").unwrap();
        q.fail(idx);
        assert_eq!(q.entries[idx].state, PushFileState::Idle);
        q.fail(idx);
        assert_eq!(q.entries[idx].state, PushFileState::Idle);
        q.fail(idx);
        assert_eq!(q.entries[idx].state, PushFileState::Failed);
        assert_eq!(q.abandoned(), 1);
        let m = 0;
        for _ in 0..10 {
            q.fail(m);
            assert_eq!(q.entries[m].state, PushFileState::Idle);
        }
        assert_eq!(local_tries(0), 3);
        assert_eq!(local_tries(1), 1);
        assert_eq!(THROTTLED_FIRST_SLEEP_MS, (500, 1500));
        assert_eq!(TRANSIENT_RETRY_MS, (800, 1200));
    }
}
