//! OpenCapture workflow document (own JSON schema; cleanroom-spec decision LC-08).
//!
//! A workflow names a source, a trigger, the actions it performs (Capture / Tape / Push /
//! Deploy) and its outputs.  The schema is OpenCapture-owned: no the original workflow platform DB or XML
//! dependency is implied.  Example:
//!
//! ```json
//! {
//!   "name": "SDI 1 - Capture",
//!   "source": "SDI 1",
//!   "trigger": { "kind": "RecurringSegment", "segment_minutes": 60 },
//!   "actions": ["Capture"],
//!   "outputs": [{ "name": "Primary", "kind": "Mimir", "template": "{base}.{index}" }]
//! }
//! ```
use serde_json::{json, Value};

use crate::rules;
use crate::workflow::{CaptureEngine, TriggerKind};

pub const WORKFLOW_ACTIONS: [&str; 4] = ["Capture", "Tape", "Push", "Deploy"];
pub const OUTPUT_KINDS: [&str; 6] = ["Mimir", "HLS", "DASH", "S3Push", "S3Deploy", "File"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub kind: String,
    pub template: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub id: u32,
    pub name: String,
    pub source: String,
    pub trigger: TriggerKind,
    pub segment_minutes: u32,
    pub actions: Vec<String>,
    pub outputs: Vec<Output>,
}

impl Workflow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "source": self.source,
            "trigger": {
                "kind": self.trigger.as_str(),
                "segment_minutes": self.segment_minutes,
            },
            "actions": self.actions,
            "outputs": self.outputs.iter().map(|o| json!({
                "name": o.name, "kind": o.kind, "template": o.template
            })).collect::<Vec<_>>(),
        })
    }
}

pub(crate) fn parse_trigger_kind(s: &str) -> Option<TriggerKind> {
    match s {
        "Manual" => Some(TriggerKind::Manual),
        "DAI" => Some(TriggerKind::Dai),
        "RecurringSegment" => Some(TriggerKind::RecurringSegment),
        "CalDav" => Some(TriggerKind::CalDav),
        "WebService" => Some(TriggerKind::WebService),
        _ => None,
    }
}

/// Parse the `trigger` member (string or `{ "kind": ..., "segment_minutes": n }`).
pub fn parse_trigger(v: &Value) -> Result<(TriggerKind, u32), String> {
    let (kind_str, minutes) = match v {
        Value::String(s) => (s.as_str(), 0u32),
        Value::Object(o) => {
            let kind = o.get("kind").and_then(Value::as_str)
                .ok_or_else(|| "trigger.kind is required".to_string())?;
            let minutes = match o.get("segment_minutes") {
                None | Some(Value::Null) => 0,
                Some(m) => m.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| "trigger.segment_minutes must be a non-negative integer".to_string())?,
            };
            (kind, minutes)
        }
        _ => return Err("trigger must be a kind string or an object".into()),
    };
    let kind = parse_trigger_kind(kind_str)
        .ok_or_else(|| format!("unknown trigger kind '{kind_str}'"))?;
    if kind == TriggerKind::RecurringSegment {
        if !rules::validate_recurring_segment(minutes).is_ok() {
            return Err(rules::validate_recurring_segment(minutes).unwrap_err());
        }
    } else if minutes != 0 {
        return Err("segment_minutes is only valid for RecurringSegment".into());
    }
    Ok((kind, minutes))
}

/// Validate and parse a workflow JSON document.  `id` is assigned by the engine.
pub fn parse_workflow(v: &Value, id: u32) -> Result<Workflow, String> {
    let o = v.as_object().ok_or_else(|| "workflow must be a JSON object".to_string())?;
    let name = o.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
    rules::validate_workflow_name(&name)?;
    let source = o.get("source").and_then(Value::as_str).unwrap_or("").trim().to_string();
    rules::validate_source_name(&source)?;

    let trigger_v = o.get("trigger").ok_or_else(|| "trigger is required".to_string())?;
    let (trigger, segment_minutes) = parse_trigger(trigger_v)?;

    let actions_v = o.get("actions").and_then(Value::as_array)
        .ok_or_else(|| "actions must be a non-empty array".to_string())?;
    if actions_v.is_empty() {
        return Err("actions must not be empty".into());
    }
    let mut actions: Vec<String> = Vec::new();
    for a in actions_v {
        let s = a.as_str().ok_or_else(|| "actions entries must be strings".to_string())?;
        if !WORKFLOW_ACTIONS.contains(&s) {
            return Err(format!("unknown action '{s}' (expected one of {WORKFLOW_ACTIONS:?})"));
        }
        if actions.iter().any(|x| x == s) {
            return Err(format!("duplicate action '{s}'"));
        }
        actions.push(s.to_string());
    }

    let mut outputs: Vec<Output> = Vec::new();
    if let Some(outs) = o.get("outputs") {
        let arr = outs.as_array().ok_or_else(|| "outputs must be an array".to_string())?;
        for out in arr {
            let oo = out.as_object().ok_or_else(|| "each output must be an object".to_string())?;
            let oname = oo.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if oname.is_empty() {
                return Err("output name is required".into());
            }
            if outputs.iter().any(|x| x.name == oname) {
                return Err(format!("duplicate output name '{oname}'"));
            }
            let kind = oo.get("kind").and_then(Value::as_str).unwrap_or("")
                .to_string();
            if !OUTPUT_KINDS.contains(&kind.as_str()) {
                return Err(format!("unknown output kind '{kind}' (expected one of {OUTPUT_KINDS:?})"));
            }
            let template = oo.get("template").and_then(Value::as_str).unwrap_or("").to_string();
            outputs.push(Output { name: oname, kind, template });
        }
    }
    if actions.iter().any(|a| a == "Capture") && outputs.is_empty() {
        return Err("a Capture workflow requires at least one output".into());
    }

    Ok(Workflow { id, name, source, trigger, segment_minutes, actions, outputs })
}

impl CaptureEngine {
    /// Parse, validate and store a workflow document.  Workflow names are unique per host.
    pub fn add_workflow_json(&mut self, v: &Value) -> Result<Workflow, String> {
        let id = self.alloc_workflow_id();
        let wf = parse_workflow(v, id)?;
        if self.workflows.iter().any(|w| w.name == wf.name) {
            return Err(format!("workflow name '{}' already exists", wf.name));
        }
        self.workflows.push(wf.clone());
        Ok(wf)
    }

    pub fn workflow(&self, id: u32) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.id == id)
    }

    /// Replace an existing workflow document in place (keeps its id).  The new document
    /// is validated with the same rules as creation; names stay unique across workflows.
    pub fn update_workflow_json(&mut self, id: u32, v: &Value) -> Result<Workflow, String> {
        let wf = parse_workflow(v, id)?;
        if self.workflows.iter().any(|w| w.id != id && w.name == wf.name) {
            return Err(format!("workflow name '{}' already exists", wf.name));
        }
        match self.workflows.iter_mut().find(|w| w.id == id) {
            Some(slot) => {
                *slot = wf.clone();
                Ok(wf)
            }
            None => Err("workflow not found".into()),
        }
    }

    pub fn remove_workflow(&mut self, id: u32) -> bool {
        let before = self.workflows.len();
        self.workflows.retain(|w| w.id != id);
        self.workflows.len() != before
    }

    /// Run a workflow: reuses (or creates) the channel named after the workflow.  Web Service
    /// workflows enqueue a job (16-deep queue); every other trigger starts recording with the
    /// supplied record options (immediate, or scheduled as a queued timed job when the
    /// planned `start_offset_secs` is greater than zero).
    pub fn run_workflow(&mut self, id: u32, base_name: &str) -> Result<(u32, u64), String> {
        let opts = crate::workflow::RecordOptions {
            base_name: base_name.to_string(),
            ..crate::workflow::RecordOptions::default()
        };
        self.run_workflow_with_options(id, &opts)
    }

    /// Run a workflow with full Record dialog options (`base_name`, `timed`, `start_timecode`,
    /// `stop_timecode`, `duration_secs`, `ignore_discontinuity`).  Timed jobs carry
    /// `start_offset_secs` and, when the plan rolls to the next day, `scheduled_start_secs`.
    pub fn run_workflow_with_options(&mut self, id: u32, opts: &crate::workflow::RecordOptions) -> Result<(u32, u64), String> {
        let wf = self.workflow(id).cloned().ok_or_else(|| "workflow not found".to_string())?;
        let cid = match self.channels.iter().find(|c| c.name == wf.name) {
            Some(c) => c.id,
            None => self.add_channel(&wf.name, &wf.source, wf.trigger, wf.segment_minutes)?,
        };
        let jid = match wf.trigger {
            TriggerKind::WebService => self.queue_job(cid, &opts.base_name)?,
            _ => self.start_channel_recording(cid, opts)?,
        };
        Ok((cid, jid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "name": "SDI 1 - Capture",
            "source": "SDI 1",
            "trigger": {"kind": "RecurringSegment", "segment_minutes": 60},
            "actions": ["Capture"],
            "outputs": [{"name": "Primary", "kind": "Mimir", "template": "{base}.{index}"}]
        })
    }

    #[test]
    fn parses_workflow_and_validates() {
        let wf = parse_workflow(&sample(), 1).unwrap();
        assert_eq!(wf.trigger, TriggerKind::RecurringSegment);
        assert_eq!(wf.segment_minutes, 60);
        assert_eq!(wf.outputs[0].kind, "Mimir");

        let mut bad = sample();
        bad["name"] = json!("bad/name");
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["trigger"]["segment_minutes"] = json!(4);
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["actions"] = json!(["Explode"]);
        assert!(parse_workflow(&bad, 1).is_err());

        let mut bad = sample();
        bad["outputs"] = json!([]);
        assert!(parse_workflow(&bad, 1).is_err());

        // trigger as a plain string is accepted
        let ok = json!({"name": "Manual 1", "source": "SDI 1", "trigger": "Manual", "actions": ["Tape"]});
        assert_eq!(parse_workflow(&ok, 2).unwrap().trigger, TriggerKind::Manual);
    }

    #[test]
    fn engine_workflow_store_and_run() {
        let mut e = CaptureEngine::new();
        let wf = e.add_workflow_json(&sample()).unwrap();
        assert_eq!(wf.id, 1);
        assert!(e.add_workflow_json(&sample()).is_err(), "duplicate name rejected");
        let (cid, jid) = e.run_workflow(1, "").unwrap();
        assert_eq!(e.channel(cid).unwrap().state.as_str(), "Recording");
        assert_eq!(e.jobs.iter().find(|j| j.id == jid).unwrap().state.as_str(), "Recording");
        assert!(e.remove_workflow(1));
        assert!(e.workflow(1).is_none());
        assert!(e.run_workflow(1, "").is_err());
    }

    #[test]
    fn engine_updates_workflow_in_place_and_allows_tape() {
        let mut e = CaptureEngine::new();
        e.add_workflow_json(&sample()).unwrap();
        let tape = json!({"name": "VTR 1 - Tape", "source": "VTR 1", "trigger": "Manual", "actions": ["Tape"]});
        e.add_workflow_json(&tape).unwrap();
        assert_eq!(e.workflows[1].actions, vec!["Tape".to_string()]);
        assert_eq!(e.workflows[1].outputs.len(), 0);

        let edited = json!({"name": "VTR 1 - Tape", "source": "VTR 2", "trigger": "Manual", "actions": ["Tape", "Capture"], "outputs": [{"name": "P", "kind": "File", "template": "{base}"}]});
        let wf = e.update_workflow_json(2, &edited).unwrap();
        assert_eq!(wf.id, 2);
        assert_eq!(wf.source, "VTR 2");
        assert_eq!(e.workflow(2).unwrap().actions, vec!["Tape".to_string(), "Capture".to_string()]);
        // renaming onto another workflow's name is rejected and leaves the document intact
        let mut clash = sample();
        clash["name"] = json!("SDI 1 - Capture");
        assert!(e.update_workflow_json(2, &clash).unwrap_err().contains("already exists"));
        assert_eq!(e.workflow(2).unwrap().source, "VTR 2");
        // invalid document rejected, missing id rejected
        assert!(e.update_workflow_json(2, &json!({"name": "x"})).is_err());
        assert!(e.update_workflow_json(9, &edited).is_err());
        assert_eq!(e.workflows.len(), 2);
    }
}
