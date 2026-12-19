//! Generated preview slate artwork for channels (`GET /api/channels/{id}/slate.svg`).
//!
//! Own SVG composition: dark console background, generated grid, OpenCapture ring mark,
//! channel name, bound source, trigger and state pill.  No external assets or fonts.
use crate::workflow::{Channel, ChannelState, TriggerKind};

pub const CONTENT_TYPE: &str = "image/svg+xml; charset=utf-8";

/// Escape text for XML content and attribute values; control characters become spaces.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn shorten(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let kept: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{kept}…")
}

fn state_color(state: ChannelState) -> &'static str {
    match state {
        ChannelState::Waiting => "#f5b942",
        ChannelState::Queued => "#4fc3f7",
        ChannelState::Recording => "#ff5d5d",
        ChannelState::Pending => "#b388ff",
        ChannelState::Complete => "#5ddb8a",
        ChannelState::Failed => "#ff7b72",
        ChannelState::WaitingForTape => "#63b3ff",
    }
}

fn trigger_detail(channel: &Channel) -> String {
    match channel.trigger {
        TriggerKind::RecurringSegment => format!("{} · {} min", channel.trigger.as_str(), channel.segment_minutes),
        other => other.as_str().to_string(),
    }
}

/// Render the channel slate as a self-contained SVG document (640×360).
pub fn channel_slate(c: &Channel) -> String {
    let color = state_color(c.state);
    let name_full = xml_escape(&c.name);
    let name_attr = xml_escape(&shorten(&c.name, 40));
    let name_size = match c.name.chars().count() {
        0..=16 => 46,
        17..=24 => 38,
        25..=32 => 30,
        _ => 24,
    };
    let source = xml_escape(&shorten(&c.source, 26));
    let trigger = xml_escape(&shorten(&trigger_detail(c), 30));
    let state_text = xml_escape(&c.state.as_str().to_ascii_uppercase());
    let state_word = xml_escape(c.state.as_str());
    let title = xml_escape(&format!("{} — {} ({})", c.name, c.state.as_str(), c.source));
    let rec_dot = if c.state == ChannelState::Recording {
        format!(
            "<circle cx=\"566\" cy=\"152\" r=\"11\" fill=\"{color}\"><animate attributeName=\"opacity\" values=\"1;0.2;1\" dur=\"1.2s\" repeatCount=\"indefinite\"/></circle>"
        )
    } else {
        format!("<circle cx=\"566\" cy=\"152\" r=\"11\" fill=\"{color}\"/>")
    };

    // Six decorative code bars (own palette).
    let bars = ["#ffc46b", "#ff8a4c", "#ff5d5d", "#c06bff", "#4f9dff", "#4fd1c5"];
    let mut bars_svg = String::new();
    for (i, b) in bars.iter().enumerate() {
        let x = 34 + i * 18;
        bars_svg.push_str(&format!("<rect x=\"{x}\" y=\"300\" width=\"12\" height=\"26\" rx=\"2\" fill=\"{b}\" opacity=\"0.88\"/>"));
    }

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360" role="img" aria-label="{title}">
  <title>{title}</title>
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#0c131b"/>
      <stop offset="0.55" stop-color="#121c27"/>
      <stop offset="1" stop-color="#1a2735"/>
    </linearGradient>
    <linearGradient id="ring" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#ffc46b"/>
      <stop offset="1" stop-color="#ff5d5d"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.82" cy="0.38" r="0.55">
      <stop offset="0" stop-color="{color}" stop-opacity="0.28"/>
      <stop offset="1" stop-color="{color}" stop-opacity="0"/>
    </radialGradient>
    <pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse">
      <path d="M 40 0 L 0 0 0 40" fill="none" stroke="#22303f" stroke-width="1"/>
    </pattern>
  </defs>
  <rect width="640" height="360" fill="url(#bg)"/>
  <rect width="640" height="360" fill="url(#grid)" opacity="0.55"/>
  <rect width="640" height="360" fill="url(#glow)"/>
  <rect x="0" y="0" width="640" height="4" fill="{color}"/>

  <g transform="translate(34 36)">
    <rect x="2" y="2" width="36" height="36" rx="10" fill="#121a23" stroke="#273545" stroke-width="2"/>
    <circle cx="20" cy="20" r="10.5" fill="none" stroke="url(#ring)" stroke-width="3.5" stroke-dasharray="49 17" stroke-linecap="round" transform="rotate(-45 20 20)"/>
    <circle cx="20" cy="20" r="4.5" fill="url(#ring)"/>
    <text x="50" y="18" fill="#f2f6fa" font-family="'Segoe UI', Arial, sans-serif" font-size="18" font-weight="700">OpenCapture</text>
    <text x="50" y="34" fill="#8ba0b5" font-family="Consolas, 'Courier New', monospace" font-size="10.5" letter-spacing="2">CHANNEL SLATE</text>
  </g>
  <text x="606" y="52" text-anchor="end" fill="#8ba0b5" font-family="Consolas, 'Courier New', monospace" font-size="12">CH #{id:02} · {state_word}</text>

  <g>
    <rect x="34" y="106" width="{pill_w}" height="28" rx="14" fill="{color}" opacity="0.16" stroke="{color}" stroke-width="1.5"/>
    {rec_dot}
    <text x="52" y="125" fill="{color}" font-family="Consolas, 'Courier New', monospace" font-size="13" font-weight="700" letter-spacing="2">{state_text}</text>
  </g>

  <text x="34" y="196" fill="#f2f6fa" font-family="'Segoe UI', Arial, sans-serif" font-size="{name_size}" font-weight="700">{name_attr}</text>
  <text x="34" y="228" fill="#9fb3c8" font-family="Consolas, 'Courier New', monospace" font-size="13">SOURCE  {source}</text>
  <text x="34" y="250" fill="#9fb3c8" font-family="Consolas, 'Courier New', monospace" font-size="13">TRIGGER {trigger}</text>

  <g transform="translate(476 112)">
    <circle cx="46" cy="46" r="42" fill="none" stroke="#243445" stroke-width="10"/>
    <path d="M 46 4 A 42 42 0 0 1 88 46" fill="none" stroke="{color}" stroke-width="10" stroke-linecap="round"/>
    <text x="46" y="52" text-anchor="middle" fill="{color}" font-family="Consolas, 'Courier New', monospace" font-size="13" font-weight="700">{state_text}</text>
  </g>

  {bars_svg}
  <text x="606" y="317" text-anchor="end" fill="#6f859b" font-family="Consolas, 'Courier New', monospace" font-size="10.5">OpenCapture Preview Slate</text>
  <rect x="34" y="338" width="572" height="1" fill="#243445"/>
  <text x="34" y="352" fill="#6f859b" font-family="Consolas, 'Courier New', monospace" font-size="10.5">channel #{id:02} · {state_word}</text>
  <text x="606" y="352" text-anchor="end" fill="#6f859b" font-family="Consolas, 'Courier New', monospace" font-size="10.5">{name_full}</text>
</svg>
"##,
        id = c.id,
        state_word = state_word,
        name_full = name_full,
        name_attr = name_attr,
        name_size = name_size,
        source = source,
        trigger = trigger,
        state_text = state_text,
        color = color,
        pill_w = (state_text.chars().count() as usize * 9 + 40).max(84),
        rec_dot = rec_dot,
        bars_svg = bars_svg,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::CaptureEngine;

    #[test]
    fn slate_contains_channel_identity_and_is_xml_safe() {
        let mut e = CaptureEngine::new();
        let id = e.add_channel("A&B <Cam> \"1\"", "SDI 1", TriggerKind::RecurringSegment, 30).unwrap();
        let c = e.channel(id).unwrap();
        let svg = channel_slate(c);
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("A&amp;B &lt;Cam&gt; &quot;1&quot;"));
        assert!(!svg.contains("<Cam>"));
        assert!(svg.contains("SDI 1"));
        assert!(svg.contains("RecurringSegment · 30 min"));
        assert!(svg.contains("WAITING"));
        assert!(svg.contains("channel #01"));
        assert!(svg.matches("<svg").count() == 1);
        assert!(svg.trim_end().ends_with("</svg>"));

        // recording state uses the recording colour + pulsing dot; complete uses green
        let svg_rec = channel_slate(&Channel { state: ChannelState::Recording, ..c.clone() });
        assert!(svg_rec.contains("#ff5d5d"));
        assert!(svg_rec.contains("RECORDING"));
        assert!(svg_rec.contains("<animate"));
        let svg_done = channel_slate(&Channel { state: ChannelState::Complete, ..c.clone() });
        assert!(svg_done.contains("#5ddb8a"));
        assert!(svg_done.contains("COMPLETE"));
        assert!(!svg_done.contains("<animate"));
        // long names are shortened for the canvas but kept in the footer/title
        let long = Channel { name: "Very Long Channel Name That Keeps Going And Going 1234567890".into(), ..c.clone() };
        let svg_long = channel_slate(&long);
        assert!(svg_long.contains("…"));
        assert!(svg_long.contains("Very Long Channel Name That Keeps Going And Going 1234567890"));
    }
}
