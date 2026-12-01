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
}

pub struct Row {
    pub section: Section,
    pub diagnostic_code: Option<&'static str>,
    pub json: String,
}

pub struct InspectionReport {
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
    pub fn validate_inspection(&self) -> Result<(), &'static str> {
        if !(1..=MAXIMUM_PAGE_ITEMS).contains(&self.limit) {
            return Err("Use a supported section and limit between 1 and 200.");
        }
        if self.family.is_some() {
            return Err("Family filter is not valid for this report section.");
        }
        if self.entity_id.is_some()
            && !matches!(
                self.section,
                Section::Entities | Section::Findings | Section::Metrics
            )
        {
            return Err("Entity filter is not valid for this section.");
        }
        if self.diagnostic_code.is_some()
            && !matches!(self.section, Section::Diagnostics | Section::Prerequisites)
        {
            return Err("Diagnostic code filter is not valid for this section.");
        }
        Ok(())
    }
}

pub struct ReportPage {
    pub total: usize,
    pub items: Vec<String>,
    pub next_cursor: Option<String>,
    pub raw_chunk: Option<String>,
}

pub trait ReportStore: Send + Sync + 'static {
    fn publish(&self, report: InspectionReport) -> Result<PublishedReport, String>;
    fn page(&self, request: &PageRequest) -> Result<ReportPage, String>;
}
