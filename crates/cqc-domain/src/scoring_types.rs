use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::{AnalysisFacts, Diagnostic, Location, MethodCoverage};

pub type HotspotEdits = BTreeMap<String, BTreeSet<String>>;
pub type ChangeScope = BTreeMap<String, ChangedFile>;
pub type Metrics = BTreeMap<String, Option<f64>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedFile {
    pub whole_file: bool,
    pub hunks: Vec<LineHunk>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineHunk {
    pub start: i32,
    pub count: i32,
}

impl ChangedFile {
    pub fn includes(&self, location: &Location) -> bool {
        self.whole_file || self.hunks.iter().any(|hunk| hunk.touches(location))
    }
}

impl LineHunk {
    pub fn touches(self, location: &Location) -> bool {
        self.start <= location.end_line
            && if self.count == 0 {
                location.start_line <= self.start && self.start < location.end_line
            } else {
                i64::from(location.start_line) < i64::from(self.start) + i64::from(self.count)
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotspotRange {
    pub lower: i32,
    pub upper: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotspotThresholds {
    pub edit_commits: HotspotRange,
    pub constructor_parameters: HotspotRange,
    pub class_lines: HotspotRange,
}

impl Default for HotspotThresholds {
    fn default() -> Self {
        Self {
            edit_commits: HotspotRange {
                lower: 10,
                upper: 30,
            },
            constructor_parameters: HotspotRange {
                lower: 7,
                upper: 10,
            },
            class_lines: HotspotRange {
                lower: 400,
                upper: 800,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QualityConfig {
    pub complexity_threshold: i32,
    pub crap_threshold: f64,
    pub test_lines_threshold: i32,
    pub duplicate_similarity: f64,
    pub duplicate_min_lines: i32,
    pub duplicate_min_nodes: i32,
    pub hotspots: HotspotThresholds,
    pub components: BTreeMap<String, Vec<String>>,
    pub allowed_dependencies: BTreeMap<String, Vec<String>>,
    pub forbidden_dependencies: Vec<Vec<String>>,
    pub exclude: Vec<String>,
}

impl Default for QualityConfig {
    fn default() -> Self {
        Self {
            complexity_threshold: 8,
            crap_threshold: 30.0,
            test_lines_threshold: 50,
            duplicate_similarity: 0.82,
            duplicate_min_lines: 4,
            duplicate_min_nodes: 20,
            hotspots: HotspotThresholds::default(),
            components: BTreeMap::new(),
            allowed_dependencies: BTreeMap::new(),
            forbidden_dependencies: Vec::new(),
            exclude: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finding {
    pub id: String,
    pub rule: String,
    pub message: String,
    pub advice: String,
    pub entity_ids: Vec<String>,
    pub locations: Vec<Location>,
    pub deduction: i32,
    pub severity: Option<String>,
    pub start_column: Option<i32>,
    pub end_column: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssessmentResult {
    pub status: String,
    pub score: Option<f64>,
    pub finding_ids: Vec<String>,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityScore {
    pub entity_id: String,
    pub kind: String,
    pub file: String,
    pub status: String,
    pub score: Option<f64>,
    pub finding_ids: Vec<String>,
    pub metrics: Metrics,
    pub blockers: Vec<String>,
    pub static_complexity: Option<AssessmentResult>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FamilyResult {
    pub family: String,
    pub status: String,
    pub entities: Vec<EntityScore>,
    pub findings: Vec<Finding>,
    pub diagnostics: Vec<Diagnostic>,
    pub scored_file_count: Option<usize>,
    pub unscored_file_count: Option<usize>,
}

pub struct ScoringInput<'a> {
    pub facts: &'a AnalysisFacts,
    pub selected_files: &'a [String],
    pub source_languages: &'a BTreeMap<String, String>,
    pub changed: Option<&'a ChangeScope>,
    pub config: &'a QualityConfig,
    pub families: &'a [&'a str],
    pub source_only: bool,
    pub coverage: &'a [MethodCoverage],
    pub hotspot_edits: Option<&'a HotspotEdits>,
    pub hotspot_diagnostic: Option<&'a Diagnostic>,
}
