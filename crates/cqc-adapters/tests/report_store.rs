use cqc_adapters::FileReportStore;
use cqc_app::report::{InspectionReport, PageRequest, ReportStore, Row, Section};

fn request(report_id: String, section: Section) -> PageRequest {
    PageRequest {
        report_id,
        section,
        family: None,
        entity_id: None,
        diagnostic_code: None,
        cursor: None,
        limit: 1,
    }
}

#[test]
fn raw_pages_preserve_utf8_across_chunk_boundary() {
    let store = FileReportStore::new().unwrap();
    let raw = format!("\"{}é終\"", "a".repeat(32 * 1024 - 2));
    let report = store
        .publish(InspectionReport {
            raw_json: raw.clone(),
            rows: Vec::new(),
        })
        .unwrap();
    let mut request = request(report.id, Section::Raw);
    let first = store.page(&request).unwrap();
    request.cursor = first.next_cursor;
    let last = store.page(&request).unwrap();
    assert_eq!(first.total, raw.len());
    assert_eq!(last.next_cursor, None);
    assert_eq!(first.raw_chunk.unwrap() + &last.raw_chunk.unwrap(), raw);
}

#[test]
fn paginates_filtered_rows_and_binds_the_cursor_to_its_filters() {
    let store = FileReportStore::new().unwrap();
    let rows = [("one", "first"), ("two", "second"), ("one", "third")]
        .map(|(code, message)| Row {
            section: Section::Diagnostics,
            diagnostic_code: Some(code),
            json: format!("\"{message}\""),
        })
        .into_iter()
        .collect();
    let report = store
        .publish(InspectionReport {
            raw_json: "{}".into(),
            rows,
        })
        .unwrap();
    let mut request = request(report.id, Section::Diagnostics);
    request.diagnostic_code = Some("one".into());
    let first = store.page(&request).unwrap();
    assert_eq!(first.total, 2);
    assert_eq!(first.items, ["\"first\""]);
    request.cursor = first.next_cursor;
    let last = store.page(&request).unwrap();
    assert_eq!(last.items, ["\"third\""]);
    assert_eq!(last.next_cursor, None);
    request.diagnostic_code = Some("two".into());
    assert_eq!(
        store.page(&request).err().unwrap(),
        "Invalid cursor or cursor does not match report filters."
    );
}

#[test]
fn evicts_the_oldest_report_without_disrupting_retained_reports() {
    let store = FileReportStore::new().unwrap();
    let reports: Vec<_> = (0..11)
        .map(|_| {
            store
                .publish(InspectionReport {
                    raw_json: "{}".into(),
                    rows: Vec::new(),
                })
                .unwrap()
        })
        .collect();
    assert!(
        store
            .page(&request(reports[0].id.clone(), Section::Raw))
            .is_err()
    );
    for report in &reports[1..] {
        assert_eq!(
            store
                .page(&request(report.id.clone(), Section::Raw))
                .unwrap()
                .raw_chunk
                .as_deref(),
            Some("{}")
        );
    }
}
