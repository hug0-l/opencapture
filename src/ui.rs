//! Embedded Web GUI assets (own "OpenCapture" branding, self-contained, no external requests).
//!
//! Served by the HTTP server in `http.rs`:
//! - `GET /`             -> `ui/index.html` (`text/html; charset=utf-8`)
//! - `GET /ui/app.js`    -> `ui/app.js`     (`text/javascript; charset=utf-8`)
//! - `GET /ui/style.css` -> `ui/style.css`  (`text/css; charset=utf-8`)
//!
//! Each file lives under `ui/` and is compiled into the binary with `include_str!`.

pub const INDEX_HTML: &str = include_str!("../ui/index.html");
pub const APP_JS: &str = include_str!("../ui/app.js");
pub const STYLE_CSS: &str = include_str!("../ui/style.css");

pub const HTML: &str = "text/html; charset=utf-8";
pub const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
pub const CSS: &str = "text/css; charset=utf-8";
pub const JSON: &str = "application/json";

/// Response for a GUI route: `(status, content_type, body)`.
pub type AssetResponse = (u16, &'static str, &'static str);

/// Resolve one of the GUI routes.  Returns `None` when `path` is not a GUI route so the
/// caller can fall through to the JSON API router.
///
/// Only `GET` is supported; any other method on a GUI path answers `405 Method Not Allowed`
/// with a small JSON body.  A query string is ignored.
pub fn asset(method: &str, path: &str) -> Option<AssetResponse> {
    let path = path.split('?').next().unwrap_or(path);
    let (content_type, body) = match path {
        "/" => (HTML, INDEX_HTML),
        "/ui/app.js" => (JAVASCRIPT, APP_JS),
        "/ui/style.css" => (CSS, STYLE_CSS),
        _ => return None,
    };
    if method == "GET" {
        Some((200, content_type, body))
    } else {
        Some((405, JSON, r#"{"error":"method not allowed"}"#))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_routes_serve_embedded_assets() {
        let (status, content_type, html) = asset("GET", "/").expect("index route");
        assert_eq!(status, 200);
        assert_eq!(content_type, HTML);
        assert!(html.contains("<title>OpenCapture Console</title>"));
        assert!(html.contains("OpenCapture"));
        assert!(html.contains("/ui/app.js") && html.contains("/ui/style.css"));
        assert!(html.contains("/api/openapi.json"));

        let (status, content_type, js) = asset("GET", "/ui/app.js").expect("app.js route");
        assert_eq!(status, 200);
        assert_eq!(content_type, JAVASCRIPT);
        for endpoint in [
            "/health", "/api/version", "/api/channels", "/api/workflows",
            "/api/source-types", "/api/jobs", "/api/snmp", "/api/openapi.json",
        ] {
            if endpoint == "/api/openapi.json" {
                assert!(html.contains(endpoint), "index.html must link {endpoint}");
            } else {
                assert!(js.contains(endpoint), "app.js must reference {endpoint}");
            }
        }
        assert!(js.contains("/run"), "app.js must call the workflow run route");
        assert!(js.contains("DELETE"), "app.js must delete workflows");

        let (status, content_type, css) = asset("GET", "/ui/style.css").expect("style.css route");
        assert_eq!(status, 200);
        assert_eq!(content_type, CSS);
        assert!(css.contains("--accent"));
        assert!(css.contains("@media"), "stylesheet must be responsive");

        // Query strings do not change asset resolution.
        assert_eq!(asset("GET", "/?tab=jobs").unwrap().0, 200);
        assert_eq!(asset("GET", "/ui/app.js?v=1").unwrap().0, 200);
        assert_eq!(asset("GET", "/ui/style.css?v=1").unwrap().1, CSS);
    }

    #[test]
    fn gui_routes_reject_non_get_and_unknown_paths() {
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let (status, content_type, body) = asset(method, "/").expect("route exists");
            assert_eq!(status, 405, "{method} /");
            assert_eq!(content_type, JSON);
            assert!(body.contains("method not allowed"));
            assert_eq!(asset(method, "/ui/app.js").unwrap().0, 405);
            assert_eq!(asset(method, "/ui/style.css").unwrap().0, 405);
        }
        // Paths outside the closed asset set fall through to the JSON API router.
        for path in ["/ui/", "/ui/other.js", "/ui/index.html", "/ui/app.js/extra", "/index.html", "/api/channels"] {
            assert!(asset("GET", path).is_none(), "{path} must not be a GUI route");
        }
    }

    #[test]
    fn gui_assets_are_self_contained_and_branded_opencapture() {
        for (name, body) in [("index.html", INDEX_HTML), ("app.js", APP_JS), ("style.css", STYLE_CSS)] {
            // The W3C SVG namespace in the inline favicon data URI is an identifier, not a request.
            let normalized = body.replace("http://www.w3.org/2000/svg", "");
            for forbidden in [
                "http://", "https://", "@import", "@font-face",
                "url(http", "url(//", "src=\"//", "href=\"//", "src='//", "href='//",
            ] {
                assert!(
                    !normalized.contains(forbidden),
                    "{name} must not reference external resources ({forbidden})"
                );
            }
            let lower = body.to_lowercase();
            for brand in ["telestream", "lightspeed", "vantage"] {
                assert!(!lower.contains(brand), "{name} must use OpenCapture branding only (found {brand})");
            }
            assert!(!lower.contains("innerhtml"), "{name} must not inject markup as HTML");
        }
        assert!(INDEX_HTML.contains("OpenCapture"));
        assert!(APP_JS.contains("OpenCapture"));
    }
}
