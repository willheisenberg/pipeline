//! Parsing of links handed to Pipeline from outside, e.g. by the
//! "YT → Pipeline" browser extension via the `pipeline://` URL scheme.
//!
//! Accepted forms:
//! - `pipeline://https://www.youtube.com/watch?v=<id>` (what the extension sends)
//! - `pipeline:https://youtu.be/<id>`
//! - plain YouTube links passed on the command line, e.g. `https://youtu.be/<id>`

use pcore::VideoId;
use url::Url;

const SCHEME_PREFIXES: [&str; 2] = ["pipeline://", "pipeline:"];

/// Extract a YouTube [VideoId] from a link handed to Pipeline.
pub fn video_id_from_link(link: &str) -> Option<VideoId> {
    let mut inner = link.trim();
    for prefix in SCHEME_PREFIXES {
        if let Some(rest) = inner.strip_prefix(prefix) {
            inner = rest;
            break;
        }
    }

    // The inner scheme may arrive mangled: Flatpak's file forwarding turns
    // `pipeline://https://host/...` into `pipeline://https//host/...`, and
    // some environments collapse `https://` to `https:/`. As only YouTube
    // links are accepted, drop whatever is left of the inner scheme and
    // parse the rest as `https://host/...`.
    let mut rest = inner;
    for scheme in ["https", "http"] {
        if let Some(r) = rest.strip_prefix(scheme) {
            if r.starts_with(':') || r.starts_with('/') {
                rest = r.trim_start_matches(':');
                break;
            }
        }
    }
    let normalized = format!("https://{}", rest.trim_start_matches('/'));

    youtube_video_id(&normalized).map(youtube_video_id_to_core)
}

fn youtube_video_id_to_core(id: String) -> VideoId {
    VideoId {
        id,
        platform: std::borrow::Cow::Borrowed("youtube"),
    }
}

fn youtube_video_id(link: &str) -> Option<String> {
    let url = Url::parse(link).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    let host = host.strip_prefix("music.").unwrap_or(host);

    let mut segments = url.path_segments()?.filter(|s| !s.is_empty());

    let id = match host {
        "youtu.be" => segments.next()?.to_owned(),
        "youtube.com" | "youtube-nocookie.com" => match segments.next()? {
            "watch" => url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())?,
            "shorts" | "embed" | "live" | "v" => segments.next()?.to_owned(),
            _ => return None,
        },
        _ => return None,
    };

    is_valid_video_id(&id).then_some(id)
}

/// YouTube video IDs are 11 characters of `[A-Za-z0-9_-]`.
fn is_valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(link: &str) -> Option<String> {
        video_id_from_link(link).map(|v| v.id)
    }

    #[test]
    fn extension_scheme() {
        assert_eq!(
            id("pipeline://https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            id("pipeline://https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s&list=PL123"),
            Some("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            id("pipeline:https://youtu.be/dQw4w9WgXcQ?si=abc"),
            Some("dQw4w9WgXcQ".into())
        );
    }

    #[test]
    fn collapsed_and_missing_inner_scheme() {
        assert_eq!(
            id("pipeline://https:/www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            id("pipeline://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
    }

    #[test]
    fn flatpak_file_forwarding() {
        // What actually arrives in the Flatpak after `xdg-open pipeline://https://...`.
        assert_eq!(
            id("pipeline://https//www.youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
        assert_eq!(
            id("pipeline://http//youtu.be/dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".into())
        );
    }

    #[test]
    fn path_forms() {
        for link in [
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ",
        ] {
            assert_eq!(id(link), Some("dQw4w9WgXcQ".into()), "{link}");
        }
    }

    #[test]
    fn platform_is_youtube() {
        let v = video_id_from_link("https://youtu.be/dQw4w9WgXcQ").unwrap();
        assert_eq!(v.platform, "youtube");
    }

    #[test]
    fn rejects_non_videos() {
        for link in [
            "pipeline://https://www.youtube.com/",
            "pipeline://https://www.youtube.com/@somechannel",
            "pipeline://https://www.youtube.com/watch",
            "pipeline://https://www.youtube.com/watch?v=short",
            "pipeline://https://example.com/watch?v=dQw4w9WgXcQ",
            "pipeline://https://youtu.be/",
            "not a url",
            "",
        ] {
            assert_eq!(id(link), None, "{link}");
        }
    }
}
