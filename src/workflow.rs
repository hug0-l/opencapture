//! Capture channel/job model: trigger kinds, state machine, job queue (Web Service trigger
//! queue limit 16 per host, recurring segment 5..=480 minutes) — cleanroom-spec/30 §6–7.
use crate::mimir::MAX_WEB_SERVICE_QUEUE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind { Manual, Dai, RecurringSegment, CalDav, WebService }
impl TriggerKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TriggerKind::Manual => "Manual", TriggerKind::Dai => "DAI",
            TriggerKind::RecurringSegment => "RecurringSegment",
            TriggerKind::CalDav => "CalDav", TriggerKind::WebService => "WebService",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelState { Waiting, Queued, Recording, Pending, Complete, Failed }
impl ChannelState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelState::Waiting => "Waiting", ChannelState::Queued => "Queued",
            ChannelState::Recording => "Recording", ChannelState::Pending => "Pending",
            ChannelState::Complete => "Complete", ChannelState::Failed => "Failed",
        }
    }
}

/// Legal transitions (documented channels behaviour).
pub fn next_state(from: ChannelState, event: &str) -> Option<ChannelState> {
    use ChannelState::*;
    Some(match (from, event) {
        (Waiting, "queue") | (Waiting, "start") => Queued,
        (Queued, "record") | (Waiting, "record_now") | (Queued, "record_now") => Recording,
        (Recording, "stop") | (Recording, "timecode_out") => Pending,
        (Pending, "finalize") => Complete,
        (_, "error") | (_, "fail") => Failed,
        (Failed, "reset") | (Complete, "reset") => Waiting,
        _ => return None,
    })
}

pub fn valid_recurring_duration_minutes(min: u32) -> bool { (5..=480).contains(&min) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    pub source: String,
    pub trigger: TriggerKind,
    pub state: ChannelState,
    pub segment_minutes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub channel_id: u32,
    pub base_name: String,
    pub state: ChannelState,
}

#[derive(Default)]
pub struct CaptureEngine {
    pub channels: Vec<Channel>,
    pub jobs: Vec<Job>,
    /// Workflow documents (see `crate::spec`).
    pub workflows: Vec<crate::spec::Workflow>,
    next_id: u32,
    next_job: u64,
    next_workflow: u32,
}

impl CaptureEngine {
    pub fn new() -> Self { Self::default() }

    /// Allocate the next workflow id (used by `crate::spec`).
    pub(crate) fn alloc_workflow_id(&mut self) -> u32 {
        self.next_workflow += 1;
        self.next_workflow
    }

    pub fn add_channel(&mut self, name: &str, source: &str, trigger: TriggerKind, segment_minutes: u32) -> Result<u32, String> {
        if trigger == TriggerKind::RecurringSegment && !valid_recurring_duration_minutes(segment_minutes) {
            return Err("Recurring Segment duration must be 5..=480 minutes".into());
        }
        self.next_id += 1;
        let id = self.next_id;
        self.channels.push(Channel {
            id, name: name.into(), source: source.into(), trigger, state: ChannelState::Waiting,
            segment_minutes: if segment_minutes == 0 { 60 } else { segment_minutes },
        });
        Ok(id)
    }

    pub fn channel(&self, id: u32) -> Option<&Channel> { self.channels.iter().find(|c| c.id == id) }
    fn channel_mut(&mut self, id: u32) -> Option<&mut Channel> { self.channels.iter_mut().find(|c| c.id == id) }

    fn apply(&mut self, id: u32, event: &str) -> Result<ChannelState, String> {
        let ch = self.channel_mut(id).ok_or_else(|| "channel not found".to_string())?;
        let next = next_state(ch.state, event).ok_or_else(|| format!("illegal transition {}({})", ch.state.as_str(), event))?;
        ch.state = next;
        Ok(next)
    }

    /// Queue a job from a trigger (Web Service / API). Enforces the 16-deep per-host queue.
    pub fn queue_job(&mut self, channel_id: u32, base_name: &str) -> Result<u64, String> {
        let queued = self.jobs.iter().filter(|j| j.state == ChannelState::Queued).count();
        if queued >= MAX_WEB_SERVICE_QUEUE {
            return Err(format!("queue limit reached ({MAX_WEB_SERVICE_QUEUE})"));
        }
        let ch = self.channel(channel_id).ok_or_else(|| "channel not found".to_string())?;
        if ch.state != ChannelState::Waiting && ch.state != ChannelState::Queued {
            return Err(format!("channel is {}", ch.state.as_str()));
        }
        if ch.state == ChannelState::Waiting { self.apply(channel_id, "queue")?; }
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job { id: jid, channel_id, base_name: base_name.into(), state: ChannelState::Queued });
        Ok(jid)
    }

    pub fn start_job(&mut self, job_id: u64) -> Result<(), String> {
        let job = self.jobs.iter_mut().find(|j| j.id == job_id).ok_or_else(|| "job not found".to_string())?;
        let next = next_state(job.state, "record").ok_or_else(|| "job cannot start".to_string())?;
        job.state = next;
        let cid = job.channel_id;
        let ch = self.channel_mut(cid).ok_or_else(|| "channel not found".to_string())?;
        let cn = next_state(ch.state, "record").or_else(|| next_state(ch.state, "record_now")).ok_or_else(|| "illegal channel transition".to_string())?;
        ch.state = cn;
        Ok(())
    }

    pub fn start_channel_now(&mut self, channel_id: u32) -> Result<u64, String> {
        self.apply(channel_id, "record_now")?;
        self.next_job += 1;
        let jid = self.next_job;
        self.jobs.push(Job { id: jid, channel_id, base_name: String::new(), state: ChannelState::Recording });
        Ok(jid)
    }

    pub fn stop_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "stop")?;
        for j in self.jobs.iter_mut().filter(|j| j.channel_id == channel_id && j.state == ChannelState::Recording) {
            j.state = ChannelState::Pending;
        }
        Ok(())
    }

    pub fn complete_channel(&mut self, channel_id: u32) -> Result<(), String> {
        self.apply(channel_id, "finalize")?;
        for j in self.jobs.iter_mut().filter(|j| j.channel_id == channel_id && j.state == ChannelState::Pending) {
            j.state = ChannelState::Complete;
        }
        Ok(())
    }

    pub fn reset_channel(&mut self, channel_id: u32) -> Result<(), String> { self.apply(channel_id, "reset").map(|_| ()) }
}
