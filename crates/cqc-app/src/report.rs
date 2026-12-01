pub const MAXIMUM_PAGE_ITEMS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Files,
    Modules,
    Entities,
    Findings,
    Diagnostics,
    Metrics,
    Prerequisites,
    Raw,
}

impl Section {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "files" => Self::Files,
            "modules" => Self::Modules,
            "entities" => Self::Entities,
            "findings" => Self::Findings,
            "diagnostics" => Self::Diagnostics,
            "metrics" => Self::Metrics,
            "prerequisites" => Self::Prerequisites,
            "raw" => Self::Raw,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Modules => "modules",
            Self::Entities => "entities",
            Self::Findings => "findings",
            Self::Diagnostics => "diagnostics",
            Self::Metrics => "metrics",
            Self::Prerequisites => "prerequisites",
            Self::Raw => "raw",
        }
    }

    fn supports_entities(self) -> bool {
        matches!(self, Self::Entities | Self::Findings | Self::Metrics)
    }

    fn supports_family(self) -> bool {
        self.supports_entities() || self == Self::Diagnostics
    }

    fn supports_diagnostic_codes(self) -> bool {
        matches!(self, Self::Diagnostics | Self::Prerequisites)
    }
}

pub struct Row {
    pub index: RowIndex,
    pub json: String,
}

impl Row {
    pub fn new(section: Section, json: String) -> Self {
        Self {
            index: RowIndex {
                section,
                diagnostic_code: None,
                family: None,
                entities: Vec::new(),
            },
            json,
        }
    }
}

pub struct RowIndex {
    pub section: Section,
    pub diagnostic_code: Option<String>,
    pub family: Option<String>,
    pub entities: Vec<String>,
}

impl RowIndex {
    pub fn matches(&self, request: &PageRequest) -> bool {
        self.section == request.section
            && request
                .family
                .as_ref()
                .is_none_or(|family| self.family.as_ref() == Some(family))
            && request
                .diagnostic_code
                .as_ref()
                .is_none_or(|code| self.diagnostic_code.as_ref() == Some(code))
            && request
                .entity_id
                .as_ref()
                .is_none_or(|entity| self.entities.contains(entity))
    }

    pub fn retained_bytes(&self) -> usize {
        self.family.as_ref().map_or(0, String::capacity)
            + self.diagnostic_code.as_ref().map_or(0, String::capacity)
            + self.entities.capacity() * core::mem::size_of::<String>()
            + self.entities.iter().map(String::capacity).sum::<usize>()
    }
}

pub enum ReportKind {
    Inspection,
    Analysis { families: Vec<String> },
}

pub struct ReportArtifact {
    pub kind: ReportKind,
    pub raw_json: String,
    pub rows: Vec<Row>,
}

pub struct PublishedReport {
    pub id: String,
    pub expires_at: String,
}

pub struct PageRequest {
    pub report_id: String,
    pub section: Section,
    pub family: Option<String>,
    pub entity_id: Option<String>,
    pub diagnostic_code: Option<String>,
    pub cursor: Option<String>,
    pub limit: usize,
}

impl PageRequest {
    pub fn validate(&self, kind: &ReportKind) -> Result<(), &'static str> {
        self.validate_section(kind)?;
        if !self.valid_family(kind) {
            return Err("Family filter is not valid for this report section.");
        }
        if self.entity_id.is_some() && !self.section.supports_entities() {
            return Err("Entity filter is not valid for this section.");
        }
        if self.diagnostic_code.is_some() && !self.section.supports_diagnostic_codes() {
            return Err("Diagnostic code filter is not valid for this section.");
        }
        Ok(())
    }

    fn validate_section(&self, kind: &ReportKind) -> Result<(), &'static str> {
        if !(1..=MAXIMUM_PAGE_ITEMS).contains(&self.limit) {
            return Err("Use a supported section and limit between 1 and 200.");
        }
        if self.section == Section::Prerequisites && !matches!(kind, ReportKind::Inspection) {
            return Err("Prerequisites require an inspection report.");
        }
        Ok(())
    }

    fn valid_family(&self, kind: &ReportKind) -> bool {
        let Some(family) = &self.family else {
            return true;
        };
        let ReportKind::Analysis { families } = kind else {
            return false;
        };
        self.section.supports_family() && families.contains(family)
    }
}

pub struct ReportPage {
    pub total: usize,
    pub items: Vec<String>,
    pub next_cursor: Option<String>,
    pub raw_chunk: Option<String>,
}

pub trait ReportStore: Send + Sync + 'static {
    fn publish(&self, report: ReportArtifact) -> Result<PublishedReport, String>;
    fn page(&self, request: &PageRequest) -> Result<ReportPage, String>;
}
