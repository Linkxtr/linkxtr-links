//! XSS-hardened HTML retargeting pixel bridge and password challenge rendering (`SPEC.md` §4).

use std::fmt::Write as _;

use crate::enums::PixelProvider;
use crate::models::PixelPayload;

/// Renders XSS-safe retargeting pixel snippets (`Meta`, `TikTok`, `GA4`, `Snapchat`, `Custom`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PixelScriptRenderer;

impl PixelScriptRenderer {
    /// Renders all `pixels` separated by `\n`, omitting inactive/empty entries.
    ///
    /// [`PixelProvider::Custom`] scripts are emitted **only** when `allow_custom_scripts` is `true`.
    #[must_use]
    pub fn render_all(&self, pixels: &[PixelPayload], allow_custom_scripts: bool) -> String {
        let mut rendered = Vec::new();
        for pixel in pixels {
            let chunk = self.render(pixel, allow_custom_scripts);
            if !chunk.is_empty() {
                rendered.push(chunk);
            }
        }
        rendered.join("\n")
    }

    /// Renders a single retargeting pixel snippet.
    #[must_use]
    pub fn render(&self, pixel: &PixelPayload, allow_custom_scripts: bool) -> String {
        match pixel.provider {
            PixelProvider::Meta => render_meta(&pixel.pixel_id),
            PixelProvider::TikTok => render_tiktok(&pixel.pixel_id),
            PixelProvider::Ga4 => render_ga4(&pixel.pixel_id),
            PixelProvider::Snapchat => render_snapchat(&pixel.pixel_id),
            PixelProvider::Custom => {
                if !allow_custom_scripts {
                    return String::new();
                }
                pixel
                    .custom_script
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_default()
                    .to_owned()
            }
        }
    }
}

/// Renders the complete HTML Pixel Bridge interstitial page matching `pixel-bridge.blade.php`.
#[must_use]
pub fn render_pixel_bridge_html(destination_url: &str, pixels_html: &str, delay_ms: u64) -> String {
    let refresh_seconds = delay_ms.div_ceil(1000).max(1);
    let escaped_url = html_escape(destination_url);
    let js_destination = encode_js_hex(destination_url);

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <meta http-equiv="refresh" content="{refresh_seconds};url={escaped_url}">
    <title>Redirecting...</title>
    {pixels_html}
</head>
<body>
    <noscript>
        <p>Redirecting... <a href="{escaped_url}">Continue to destination</a></p>
    </noscript>
    <script>
        (function () {{
            var destination = {js_destination};
            setTimeout(function () {{
                window.location.replace(destination);
            }}, {delay_ms});
        }})();
    </script>
</body>
</html>"#
    )
}

/// Renders the HTML password challenge page matching `password-challenge.blade.php`.
#[must_use]
pub fn render_password_challenge_html(
    slug: &str,
    action_url: &str,
    error: Option<&str>,
    csrf_token: Option<&str>,
) -> String {
    let escaped_slug = html_escape(slug);
    let escaped_action = html_escape(action_url);
    let error_block = error
        .filter(|msg| !msg.is_empty())
        .map(|msg| format!("\n        <p role=\"alert\">{}</p>", html_escape(msg)))
        .unwrap_or_default();
    let csrf_input = csrf_token
        .filter(|token| !token.is_empty())
        .map(|token| {
            format!(
                "\n            <input type=\"hidden\" name=\"_token\" value=\"{}\">",
                html_escape(token)
            )
        })
        .unwrap_or_default();

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Password Protected Short Link</title>
</head>
<body>
    <main>
        <h1>Password Required</h1>
        <p>This destination URL for <code>{escaped_slug}</code> is password protected.</p>{error_block}
        <form method="POST" action="{escaped_action}">{csrf_input}
            <label for="password">Password</label>
            <input id="password" type="password" name="password" required autocomplete="current-password">
            <button type="submit">Unlock Link</button>
        </form>
    </main>
</body>
</html>"#
    )
}

/// JSON-encodes a string while hex-escaping `<`, `>`, `&`, `'`, and inner `"` characters
/// (equivalent to PHP `JSON_HEX_TAG | JSON_HEX_AMP | JSON_HEX_APOS | JSON_HEX_QUOT`).
#[must_use]
pub fn encode_js_hex(value: &str) -> String {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned());
    let inner = &json[1..json.len() - 1];
    let mut out = String::with_capacity(json.len() + 8);
    out.push('"');

    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '&' => out.push_str("\\u0026"),
            '\'' => out.push_str("\\u0027"),
            '\\' if chars.peek() == Some(&'"') => {
                let _ = chars.next();
                out.push_str("\\u0022");
            }
            _ => out.push(ch),
        }
    }

    out.push('"');
    out
}

/// Escapes HTML special characters (`&`, `<`, `>`, `"`, `'`) for safe attribute/body output.
#[must_use]
pub fn html_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

fn raw_url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn render_meta(pixel_id: &str) -> String {
    let js_id = encode_js_hex(pixel_id);
    let url_id = html_escape(&raw_url_encode(pixel_id));

    format!(
        r#"<script>
!function(f,b,e,v,n,t,s){{if(f.fbq)return;n=f.fbq=function(){{n.callMethod?
n.callMethod.apply(n,arguments):n.queue.push(arguments)}};if(!f._fbq)f._fbq=n;
n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;
t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}}(window,
document,'script','https://connect.facebook.net/en_US/fbevents.js');
fbq('init', {js_id});
fbq('track', 'PageView');
</script>
<noscript><img height="1" width="1" style="display:none" src="https://www.facebook.com/tr?id={url_id}&amp;ev=PageView&amp;noscript=1" alt=""></noscript>"#
    )
}

fn render_tiktok(pixel_id: &str) -> String {
    let js_id = encode_js_hex(pixel_id);

    format!(
        r#"<script>
!function(w,d,t){{w.TiktokAnalyticsObject=t;var ttq=w[t]=w[t]||[];ttq.methods=["page","track","identify","instances","debug","on","off","once","ready","alias","group","enableCookie","disableCookie"];ttq.setAndDefer=function(t,e){{t[e]=function(){{t.push([e].concat(Array.prototype.slice.call(arguments,0)))}}}};for(var i=0;i<ttq.methods.length;i++)ttq.setAndDefer(ttq,ttq.methods[i]);ttq.instance=function(t){{for(var e=ttq._i[t]||[],n=0;n<ttq.methods.length;n++)ttq.setAndDefer(e,ttq.methods[n]);return e}};ttq.load=function(e,n){{var i="https://analytics.tiktok.com/i18n/pixel/events.js";ttq._i=ttq._i||{{}};ttq._i[e]=[];ttq._i[e]._u=i;ttq._t=ttq._t||{{}};ttq._t[e]=+new Date;ttq._o=ttq._o||{{}};ttq._o[e]=n||{{}};var o=document.createElement("script");o.type="text/javascript";o.async=!0;o.src=i+"?sdkid="+e+"&lib="+t;var a=document.getElementsByTagName("script")[0];a.parentNode.insertBefore(o,a)}};
ttq.load({js_id});
ttq.page();
}}(window,document,'ttq');
</script>"#
    )
}

fn render_ga4(measurement_id: &str) -> String {
    let js_id = encode_js_hex(measurement_id);
    let url_id = html_escape(&raw_url_encode(measurement_id));

    format!(
        r#"<script async src="https://www.googletagmanager.com/gtag/js?id={url_id}"></script>
<script>
window.dataLayer = window.dataLayer || [];
function gtag(){{dataLayer.push(arguments);}}
gtag('js', new Date());
gtag('config', {js_id});
</script>"#
    )
}

fn render_snapchat(pixel_id: &str) -> String {
    let js_id = encode_js_hex(pixel_id);

    format!(
        r#"<script>
(function(e,t,n){{if(e.snaptr)return;var a=e.snaptr=function(){{a.handleRequest?a.handleRequest.apply(a,arguments):a.queue.push(arguments)}};a.queue=[];var s='script';var r=t.createElement(s);r.async=!0;r.src=n;var u=t.getElementsByTagName(s)[0];u.parentNode.insertBefore(r,u);}})(window,document,'https://sc-static.net/scevent.min.js');
snaptr('init', {js_id});
snaptr('track', 'PAGE_VIEW');
</script>"#
    )
}
