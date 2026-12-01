use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::{Mutex, MutexGuard};

use cqc_app::report::{
    InspectionReport, PageRequest, PublishedReport, ReportPage, ReportStore, Section,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const MAX_REPORT_BYTES: usize = 512 * 1024 * 1024;
const MAX_REPORTS: usize = 10;
const MAX_ROW_BYTES: usize = 190 * 1024;
const MAX_PAGE_BYTES: usize = 200 * 1024;
const RAW_CHUNK_BYTES: usize = 32 * 1024;
const INVALID_CURSOR: &str = "Invalid cursor or cursor does not match report filters.";

pub struct FileReportStore {
    reports: Mutex<VecDeque<StoredReport>>,
    cursor_key: [u8; 32],
}

struct IndexedRow {
    section: Section,
    code: Option<&'static str>,
    offset: u64,
    length: usize,
}

struct StoredReport {
    id: String,
    expires_at: OffsetDateTime,
    raw_bytes: usize,
    bytes: usize,
    file: File,
    rows: Vec<IndexedRow>,
}

impl FileReportStore {
    pub fn new() -> io::Result<Self> {
        let mut cursor_key = [0; 32];
        getrandom::fill(&mut cursor_key).map_err(|error| io::Error::other(error.to_string()))?;
        Ok(Self {
            reports: Mutex::default(),
            cursor_key,
        })
    }

    pub fn expire_reports(&self) {
        drop(self.active(OffsetDateTime::now_utc()));
    }

    fn active(
        &self,
        now: OffsetDateTime,
    ) -> Result<MutexGuard<'_, VecDeque<StoredReport>>, String> {
        let mut reports = self.reports.lock().map_err(|error| error.to_string())?;
        reports.retain(|report| report.expires_at > now);
        Ok(reports)
    }

    fn signature(&self, request: &PageRequest, position: usize) -> blake3::Hash {
        let key = serde_json::json!([
            request.report_id,
            request.section.name(),
            request.family,
            request.entity_id,
            request.diagnostic_code,
            position
        ]);
        blake3::keyed_hash(&self.cursor_key, key.to_string().as_bytes())
    }

    fn position(&self, request: &PageRequest) -> Result<usize, &'static str> {
        let Some(cursor) = &request.cursor else {
            return Ok(0);
        };
        let (position, signature) = cursor.split_once('.').ok_or(INVALID_CURSOR)?;
        let position = position.parse().map_err(|_| INVALID_CURSOR)?;
        let signature = blake3::Hash::from_hex(signature).map_err(|_| INVALID_CURSOR)?;
        if signature != self.signature(request, position) {
            return Err(INVALID_CURSOR);
        }
        Ok(position)
    }
}

impl ReportStore for FileReportStore {
    fn publish(&self, report: InspectionReport) -> Result<PublishedReport, String> {
        let mut reports = self.active(OffsetDateTime::now_utc())?;
        let stored = StoredReport::stage(report)?;
        let published = PublishedReport {
            id: stored.id.clone(),
            expires_at: stored
                .expires_at
                .format(&Rfc3339)
                .map_err(|error| error.to_string())?,
        };
        let mut retained: usize = reports.iter().map(|report| report.bytes).sum();
        while reports.len() >= MAX_REPORTS || retained > MAX_REPORT_BYTES - stored.bytes {
            let removed = reports
                .pop_front()
                .expect("capacity requires a retained report");
            retained -= removed.bytes;
        }
        reports.push_back(stored);
        Ok(published)
    }

    fn page(&self, request: &PageRequest) -> Result<ReportPage, String> {
        let mut reports = self.active(OffsetDateTime::now_utc())?;
        let report = reports
            .iter_mut()
            .find(|report| report.id == request.report_id)
            .ok_or(
                "Report is unavailable, expired, or evicted; run inspection or analysis again.",
            )?;
        request.validate_inspection()?;
        let position = self.position(request)?;
        let (mut page, next) = if request.section == Section::Raw {
            report.raw(position)?
        } else {
            report.rows(request, position)?
        };
        if next < page.total {
            page.next_cursor = Some(format!("{next}.{}", self.signature(request, next)));
        }
        Ok(page)
    }
}

impl StoredReport {
    fn stage(report: InspectionReport) -> Result<Self, String> {
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|error| error.to_string())?;
        let id = id.iter().map(|byte| format!("{byte:02x}")).collect();

        let raw_bytes = report.raw_json.len();
        let Some(bytes) = report
            .rows
            .iter()
            .try_fold(raw_bytes, |total, row| {
                total.checked_add(row.json.len() + core::mem::size_of::<IndexedRow>())
            })
            .filter(|&bytes| bytes <= MAX_REPORT_BYTES)
        else {
            return Err("Report exceeds the storage budget.".into());
        };

        // The anonymous file is removed by the OS when the store releases it.
        let mut file = tempfile::tempfile().map_err(|error| error.to_string())?;
        file.write_all(report.raw_json.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut rows = Vec::with_capacity(report.rows.len());
        let mut offset = raw_bytes as u64;
        for row in report.rows {
            let length = row.json.len();
            file.write_all(row.json.as_bytes())
                .map_err(|error| error.to_string())?;
            rows.push(IndexedRow {
                section: row.section,
                code: row.diagnostic_code,
                offset,
                length,
            });
            offset += length as u64;
        }
        Ok(Self {
            id,
            expires_at: OffsetDateTime::now_utc() + time::Duration::hours(1),
            raw_bytes,
            bytes,
            file,
            rows,
        })
    }

    fn raw(&mut self, position: usize) -> Result<(ReportPage, usize), String> {
        if position > self.raw_bytes {
            return Err("Raw cursor is outside the report.".into());
        }
        let length = (self.raw_bytes - position).min(RAW_CHUNK_BYTES);
        let chunk = read_bytes(&mut self.file, position as u64, length)?;
        let complete = match std::str::from_utf8(&chunk) {
            Ok(text) => text,
            Err(error) if error.error_len().is_none() => {
                std::str::from_utf8(&chunk[..error.valid_up_to()])
                    .map_err(|error| error.to_string())?
            }
            Err(error) => return Err(error.to_string()),
        };
        let page = ReportPage {
            total: self.raw_bytes,
            items: Vec::new(),
            next_cursor: None,
            raw_chunk: Some(complete.into()),
        };
        Ok((page, position + complete.len()))
    }

    fn rows(
        &mut self,
        request: &PageRequest,
        position: usize,
    ) -> Result<(ReportPage, usize), String> {
        let matching = self.rows.iter().filter(|row| {
            row.section == request.section
                && request
                    .diagnostic_code
                    .as_deref()
                    .is_none_or(|code| row.code == Some(code))
        });
        let total = matching.clone().count();
        if position > total {
            return Err("Cursor is outside the section.".into());
        }
        let mut items = Vec::new();
        let mut bytes = 2;
        for (index, row) in matching.enumerate().skip(position).take(request.limit) {
            let item = if row.length <= MAX_ROW_BYTES {
                String::from_utf8(read_bytes(&mut self.file, row.offset, row.length)?)
                    .map_err(|error| error.to_string())?
            } else {
                serde_json::json!({
                    "oversizedItem": true,
                    "index": index,
                    "detailSection": "raw",
                    "message": "Retrieve raw chunks to access this complete record."
                })
                .to_string()
            };
            bytes += item.len() + usize::from(!items.is_empty());
            if bytes > MAX_PAGE_BYTES {
                break;
            }
            items.push(item);
        }
        let next = position + items.len();
        Ok((
            ReportPage {
                total,
                items,
                next_cursor: None,
                raw_chunk: None,
            },
            next,
        ))
    }
}

fn read_bytes(file: &mut File, offset: u64, length: usize) -> Result<Vec<u8>, String> {
    let mut buffer = vec![0; length];
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut buffer))
        .map_err(|error| error.to_string())?;
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_removes_the_report_and_releases_its_file() {
        let store = FileReportStore::new().unwrap();
        store
            .publish(InspectionReport {
                raw_json: "{}".into(),
                rows: Vec::new(),
            })
            .unwrap();
        let later = OffsetDateTime::now_utc() + time::Duration::minutes(61);
        assert!(store.active(later).unwrap().is_empty());
    }
}
