//! DAI trigger: SCTE-104 segmentation markers (VANC) -> start/stop decisions, with a minimal
//! parser for the documented rules XML shape (cleanroom-spec/30 §7: `<triggers><rule>...`).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaiAction { Start, Stop }

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DaiRule {
    pub description: String,
    pub action: Option<DaiAction>,
    pub ignore_event_ids: bool,
    pub segmentation_type_id: Option<u16>, // 16 = Start Program (0x10), 17 = Stop Program (0x11)
    pub extract_variable: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaiMatch {
    pub action: DaiAction,
    pub rule_index: usize,
    pub extracted: Option<(String, String)>,
}

/// Trigger stateful engine: Start arms the trigger with the marker's event id; Stop only fires
/// when the Stop marker's event id matches the armed Start event id.
#[derive(Debug, Clone, Default)]
pub struct DaiTrigger {
    pub rules: Vec<DaiRule>,
    armed_event_id: Option<u64>,
    recording: bool,
}

impl DaiTrigger {
    pub fn new(rules: Vec<DaiRule>) -> Self {
        Self { rules, armed_event_id: None, recording: false }
    }

    pub fn is_recording(&self) -> bool { self.recording }
    pub fn armed_event_id(&self) -> Option<u64> { self.armed_event_id }

    /// Process one SCTE-104 marker (segmentation_type_id from `insert_segmentation_descriptor`,
    /// event id of the time_signal/segmentation event).
    pub fn on_marker(&mut self, segmentation_type_id: u16, event_id: u64) -> Option<DaiMatch> {
        for (i, r) in self.rules.iter().enumerate() {
            let Some(action) = &r.action else { continue };
            if r.segmentation_type_id != Some(segmentation_type_id) { continue; }
            match action {
                DaiAction::Start => {
                    if self.recording { continue; }
                    self.armed_event_id = Some(event_id);
                    self.recording = true;
                    return Some(DaiMatch { action: DaiAction::Start, rule_index: i, extracted: r.extract_variable.clone() });
                }
                DaiAction::Stop => {
                    if !self.recording { continue; }
                    if self.armed_event_id != Some(event_id) { continue; } // must match the Start event id
                    self.recording = false;
                    self.armed_event_id = None;
                    return Some(DaiMatch { action: DaiAction::Stop, rule_index: i, extracted: r.extract_variable.clone() });
                }
            }
        }
        None
    }
}

fn tag_text(fragment: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = fragment.find(&open)? + open.len();
    let e = fragment[s..].find(&close)? + s;
    Some(fragment[s..e].trim().to_string())
}

/// Parse the documented `<triggers><rule>…</rule></triggers>` XML (subset: description,
/// captureaction, ignoreeventids, extracttovariable, segmentation_type_id).
pub fn parse_dai_rules(xml: &str) -> Result<Vec<DaiRule>, String> {
    if !xml.contains("<triggers") { return Err("missing <triggers> root".into()); }
    let mut rules = Vec::new();
    let mut rest = xml;
    while let Some(a) = rest.find("<rule>") {
        let after = &rest[a + "<rule>".len()..];
        let Some(b) = after.find("</rule>") else { return Err("unterminated <rule>".into()) };
        let frag = &after[..b];
        let mut r = DaiRule { description: tag_text(frag, "description").unwrap_or_default(), ..Default::default() };
        match tag_text(frag, "captureaction").as_deref() {
            Some("Start") => r.action = Some(DaiAction::Start),
            Some("Stop") => r.action = Some(DaiAction::Stop),
            _ => {}
        }
        r.ignore_event_ids = frag.contains("<ignoreeventids");
        if let Some(seg) = tag_text(frag, "segmentation_type_id") {
            r.segmentation_type_id = seg.parse::<u16>().ok();
        }
        if let Some(ev) = frag.find("<extracttovariable") {
            let tag_end = frag[ev..].find('>').map(|x| ev + x + 1).unwrap_or(frag.len());
            let open_tag = &frag[ev..tag_end];
            let vn = open_tag.split("variablename=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("").to_string();
            let value = frag[tag_end..].split("</extracttovariable>").next().unwrap_or("").trim().to_string();
            r.extract_variable = Some((vn, value));
        }
        rules.push(r);
        rest = &after[b + "</rule>".len()..];
    }
    if rules.is_empty() { return Err("no <rule> elements".into()); }
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = r#"<triggers>
      <rule>
        <description>Default Start - Program Start</description>
        <captureaction>Start</captureaction>
        <ignoreeventids/>
        <extracttovariable variablename="segmentation_upid_name">segmentation_upid</extracttovariable>
        <scte104><multiple_operation_message>
          <insert_segmentation_descriptor_request_data><segmentation_type_id>16</segmentation_type_id></insert_segmentation_descriptor_request_data>
        </multiple_operation_message></scte104>
      </rule>
      <rule>
        <description>Default Stop - Program End</description>
        <captureaction>Stop</captureaction>
        <ignoreeventids/>
        <scte104><multiple_operation_message>
          <insert_segmentation_descriptor_request_data><segmentation_type_id>17</segmentation_type_id></insert_segmentation_descriptor_request_data>
        </multiple_operation_message></scte104>
      </rule>
    </triggers>"#;

    #[test]
    fn parses_documented_rules_xml() {
        let rules = parse_dai_rules(RULES).unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].action, Some(DaiAction::Start));
        assert_eq!(rules[0].segmentation_type_id, Some(16));
        assert!(rules[0].ignore_event_ids);
        assert_eq!(rules[0].extract_variable, Some(("segmentation_upid_name".into(), "segmentation_upid".into())));
        assert_eq!(rules[1].action, Some(DaiAction::Stop));
        assert_eq!(rules[1].segmentation_type_id, Some(17));
        assert!(parse_dai_rules("<other/>").is_err());
    }

    #[test]
    fn start_stop_pairs_on_matching_event_id() {
        let mut t = DaiTrigger::new(parse_dai_rules(RULES).unwrap());
        assert!(!t.is_recording());
        // Stop without start ignored
        assert!(t.on_marker(17, 7).is_none());
        // Start with markers that don't match a rule
        assert!(t.on_marker(18, 7).is_none());
        // Start program marker
        let m = t.on_marker(16, 42).unwrap();
        assert_eq!(m.action, DaiAction::Start);
        assert_eq!(m.extracted, Some(("segmentation_upid_name".into(), "segmentation_upid".into())));
        assert!(t.is_recording());
        assert_eq!(t.armed_event_id(), Some(42));
        // duplicate Start while recording is ignored
        assert!(t.on_marker(16, 43).is_none());
        // Stop with a different event id does not stop recording
        assert!(t.on_marker(17, 43).is_none());
        assert!(t.is_recording());
        // matching Stop ends the recording
        let m = t.on_marker(17, 42).unwrap();
        assert_eq!(m.action, DaiAction::Stop);
        assert!(!t.is_recording());
        // can start again with a new event id
        assert!(t.on_marker(16, 100).is_some());
        assert_eq!(t.armed_event_id(), Some(100));
    }
}
