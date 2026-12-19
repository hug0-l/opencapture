//! Ordered capture pipeline graph mirroring the recovered `Record.Configure` stage
//! order with converter de-duplication.
//!
//! Order: Synchronizer -> CaptureManager -> Timeline -> LeaderTrailer ->
//! MetadataConverter -> per-output converter chain -> writer. Outputs that need
//! the same `(ResizeConverterSettings, FormatConverterSettings)` share a single
//! converter stage.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageKind {
    Synchronizer,
    CaptureManager,
    Timeline,
    LeaderTrailer,
    MetadataConverter,
    ResizeConverter,
    FormatConverter,
    Writer,
}

impl StageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synchronizer => "Synchronizer",
            Self::CaptureManager => "CaptureManager",
            Self::Timeline => "Timeline",
            Self::LeaderTrailer => "LeaderTrailer",
            Self::MetadataConverter => "MetadataConverter",
            Self::ResizeConverter => "ResizeConverter",
            Self::FormatConverter => "FormatConverter",
            Self::Writer => "Writer",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub kind: StageKind,
    pub name: String,
    pub params: Value,
    pub depends_on: Vec<usize>,
}

impl Stage {
    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "name": self.name,
            "params": self.params,
            "depends_on": self.depends_on,
        })
    }
}

/// One output description used to plan the per-output converter chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSpec {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub writer: String,
}

/// Ordered pipeline plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineGraph {
    pub stages: Vec<Stage>,
}

impl PipelineGraph {
    /// Build the stage list for `outputs` on source `source_name`.
    pub fn build(source_name: &str, outputs: &[OutputSpec]) -> Self {
        let mut stages = Vec::new();
        stages.push(Stage {
            kind: StageKind::Synchronizer,
            name: format!("{source_name} synchronizer"),
            params: json!({}),
            depends_on: vec![],
        });
        stages.push(Stage {
            kind: StageKind::CaptureManager,
            name: format!("{source_name} capture manager"),
            params: json!({"source": source_name}),
            depends_on: vec![0],
        });
        stages.push(Stage {
            kind: StageKind::Timeline,
            name: "Timeline".into(),
            params: json!({}),
            depends_on: vec![1],
        });
        stages.push(Stage {
            kind: StageKind::LeaderTrailer,
            name: "LeaderTrailer".into(),
            params: json!({}),
            depends_on: vec![2],
        });
        stages.push(Stage {
            kind: StageKind::MetadataConverter,
            name: "MetadataConverter".into(),
            params: json!({}),
            depends_on: vec![3],
        });

        // Converter de-duplication keyed by (resize, format).
        let mut converter_cache: Vec<((String, String), (usize, usize))> = Vec::new();
        for out in outputs {
            let resize_key = format!("{}x{}", out.width, out.height);
            let format_key = out.format.clone();
            let key = (resize_key.clone(), format_key.clone());
            let (resize_idx, format_idx) = if let Some((_, pair)) =
                converter_cache.iter().find(|(k, _)| *k == key)
            {
                *pair
            } else {
                let resize_idx = stages.len();
                stages.push(Stage {
                    kind: StageKind::ResizeConverter,
                    name: format!("Resize {resize_key}"),
                    params: json!({"width": out.width, "height": out.height}),
                    depends_on: vec![4],
                });
                let format_idx = stages.len();
                stages.push(Stage {
                    kind: StageKind::FormatConverter,
                    name: format!("Format {format_key}"),
                    params: json!({"format": format_key}),
                    depends_on: vec![resize_idx],
                });
                converter_cache.push((key, (resize_idx, format_idx)));
                (resize_idx, format_idx)
            };
            // A writer depends on the shared format converter (the resize stage is
            // its ancestor); keep both indices available to callers via params.
            stages.push(Stage {
                kind: StageKind::Writer,
                name: out.name.clone(),
                params: json!({
                    "writer": out.writer,
                    "resize_stage": resize_idx,
                    "format_stage": format_idx,
                }),
                depends_on: vec![format_idx],
            });
        }
        Self { stages }
    }

    /// Number of converter pairs actually created (after de-duplication).
    pub fn converter_count(&self) -> usize {
        self.stages
            .iter()
            .filter(|s| s.kind == StageKind::ResizeConverter)
            .count()
    }

    pub fn writer_indices(&self) -> Vec<usize> {
        self.stages
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == StageKind::Writer)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "stages": self.stages.iter().map(Stage::to_json).collect::<Vec<_>>(),
            "stage_count": self.stages.len(),
            "converter_count": self.converter_count(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(name: &str, w: u32, h: u32, fmt: &str) -> OutputSpec {
        OutputSpec { name: name.into(), width: w, height: h, format: fmt.into(), writer: "Mimir".into() }
    }

    #[test]
    fn stage_order_matches_recovered_configure_sequence() {
        let g = PipelineGraph::build("SDI 1", &[out("Main", 1920, 1080, "h264")]);
        let kinds: Vec<StageKind> = g.stages.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                StageKind::Synchronizer,
                StageKind::CaptureManager,
                StageKind::Timeline,
                StageKind::LeaderTrailer,
                StageKind::MetadataConverter,
                StageKind::ResizeConverter,
                StageKind::FormatConverter,
                StageKind::Writer,
            ]
        );
        assert_eq!(g.stages[0].depends_on, Vec::<usize>::new());
        assert_eq!(g.stages[1].depends_on, vec![0]);
        assert_eq!(g.stages[7].depends_on, vec![6]);
        assert_eq!(g.converter_count(), 1);
    }

    #[test]
    fn converters_are_deduplicated_by_resize_and_format_pair() {
        let g = PipelineGraph::build(
            "SDI 1",
            &[
                out("Main", 1920, 1080, "h264"),
                out("Proxy", 640, 360, "h264"),
                out("Main2", 1920, 1080, "h264"),
                out("MainHEVC", 1920, 1080, "hevc"),
            ],
        );
        // (1920x1080,h264), (640x360,h264), (1920x1080,hevc)
        assert_eq!(g.converter_count(), 3);
        assert_eq!(g.writer_indices().len(), 4);
        let wi = g.writer_indices();
        assert_eq!(g.stages[wi[0]].params["resize_stage"], g.stages[wi[2]].params["resize_stage"]);
        assert_eq!(g.stages[wi[0]].params["format_stage"], g.stages[wi[2]].params["format_stage"]);
        assert_ne!(g.stages[wi[0]].params["resize_stage"], g.stages[wi[1]].params["resize_stage"]);
        assert_ne!(g.stages[wi[0]].params["format_stage"], g.stages[wi[3]].params["format_stage"]);
    }

    #[test]
    fn json_shape_lists_stage_kinds() {
        let g = PipelineGraph::build("SRT 1", &[]);
        let j = g.to_json();
        assert_eq!(j["stage_count"], 5);
        assert_eq!(j["converter_count"], 0);
        assert_eq!(j["stages"][2]["kind"], "Timeline");
    }
}
