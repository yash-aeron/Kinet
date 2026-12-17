//! Strict YouTube link validation.
//!
//! Kinet only hands YouTube links to yt-dlp, so links coming from the URL
//! bar, the clipboard or the history database are checked by parsing the URL
//! and matching the host exactly rather than by looking for substrings.

use url::Url;

pub const MAX_URL_LEN: usize = 2048;

/// True when `text` is a well-formed `https://` link on a YouTube-owned host.
pub fn is_youtube_url(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty()
        || t.len() > MAX_URL_LEN
        || t.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Ok(url) = Url::parse(t) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if url.port().is_some_and(|port| port != 443) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let allowed = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtu.be"
        || host.ends_with(".youtu.be")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com");
    if !allowed {
        return false;
    }
    // A bare domain root has nothing to watch; require a real path or query.
    let has_path = !url.path().trim_matches('/').is_empty();
    let has_query = url.query().is_some_and(|q| !q.is_empty());
    has_path || has_query
}

/// Validate a yt-dlp entry id before interpolating it into a watch URL.
pub fn is_safe_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_common_youtube_links() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?v=dQw4w9WgXcQ&list=PL123",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/@somechannel/videos",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://WWW.YOUTUBE.COM/watch?v=dQw4w9WgXcQ",
        ] {
            assert!(is_youtube_url(url), "should accept {url}");
        }
        let padded = "  https://youtu.be/dQw4w9WgXcQ  ";
        assert!(is_youtube_url(padded));
    }

    #[test]
    fn rejects_lookalikes_and_dangerous_forms() {
        for url in [
            "https://evil.com/youtube.com/watch?v=x",
            "https://evil.com/?next=https://youtube.com/watch?v=x",
            "https://youtube.com.evil.com/watch?v=x",
            "https://notyoutube.com/watch?v=x",
            "https://youtube.com@evil.com/watch?v=x",
            "https://user:pass@youtube.com/watch?v=x",
            "http://www.youtube.com/watch?v=x",
            "https://www.youtube.com:8443/watch?v=x",
            "https://www.youtube.com/",
            "https://www.youtube.com",
            "javascript:alert(1)",
            "file:///youtube.com/x",
            "not a url youtube.com/watch?v=x",
            "https://www.youtube.com/watch?v=x\n--exec calc",
            "--exec calc https://youtube.com/watch?v=x",
            "",
            "https://www.youtube.com/watch?v=a b",
        ] {
            assert!(!is_youtube_url(url), "should reject {url:?}");
        }
        assert!(!is_youtube_url(&format!(
            "https://youtu.be/{}",
            "a".repeat(MAX_URL_LEN)
        )));
    }

    #[test]
    fn video_ids_are_restricted_to_url_safe_characters() {
        assert!(is_safe_video_id("dQw4w9WgXcQ"));
        assert!(is_safe_video_id("abc_DEF-123"));
        assert!(!is_safe_video_id(""));
        assert!(!is_safe_video_id("abc&list=evil"));
        assert!(!is_safe_video_id("abc/../../x"));
        assert!(!is_safe_video_id("abc def"));
        assert!(!is_safe_video_id(&"a".repeat(65)));
    }
}
