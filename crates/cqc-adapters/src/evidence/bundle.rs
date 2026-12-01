use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path};

use cqc_app::DiscoveryControl;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::{COVERAGE_FILE, EvidenceError, EvidenceRun};

const ENTRY_ERROR: &str = "Evidence bundle entries must have distinct simple filenames.";

pub(super) fn write(
    output: &mut File,
    run: EvidenceRun<'_>,
    mut coverage: &[u8],
    control: &DiscoveryControl,
) -> Result<(), EvidenceError> {
    validate_names(run.manifest_names.iter().copied().chain([COVERAGE_FILE]))?;
    let mut archive = ZipWriter::new(output);
    for &name in run.manifest_names {
        control.check()?;
        let path = run.directory.join(name);
        let mut source = File::open(&path).map_err(|error| EvidenceError::io(&path, error))?;
        let size = source
            .metadata()
            .map_err(|error| EvidenceError::io(&path, error))?
            .len();
        archive.start_file(name, options(size))?;
        copy(&mut source, &mut archive, control)?;
    }
    archive.start_file(COVERAGE_FILE, options(coverage.len() as u64))?;
    copy(&mut coverage, &mut archive, control)?;
    archive.finish()?;
    Ok(())
}

fn options(size: u64) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(size >= u32::MAX.into())
}

pub(super) fn read(
    input: File,
    destination: Option<&Path>,
    control: &DiscoveryControl,
) -> Result<(), EvidenceError> {
    control.check()?;
    let mut archive = ZipArchive::new(input)?;
    if archive.has_duplicate_names() {
        return Err(EvidenceError::invalid(ENTRY_ERROR));
    }
    let names = archive.file_names().collect::<Result<Vec<_>, _>>()?;
    validate_names(names.iter().map(|name| name.as_ref()))?;
    for index in 0..archive.len() {
        control.check()?;
        let mut entry = archive.by_index(index)?;
        if let Some(directory) = destination {
            let path = directory.join(&*entry.name()?);
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| EvidenceError::io(&path, error))?;
            copy(&mut entry, &mut output, control)?;
        } else {
            copy(&mut entry, &mut io::sink(), control)?;
        }
    }
    Ok(())
}

fn validate_names<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), EvidenceError> {
    let mut unique = HashSet::new();
    let mut includes_coverage = false;
    for name in names {
        if !is_simple_name(name) || !unique.insert(case_key(name)) {
            return Err(EvidenceError::invalid(ENTRY_ERROR));
        }
        includes_coverage |= name == COVERAGE_FILE;
    }
    if !includes_coverage {
        return Err(EvidenceError::invalid(
            "Evidence bundle is missing coverage.json.",
        ));
    }
    Ok(())
}

fn is_simple_name(name: &str) -> bool {
    !name.contains(['\0', '/', '\\'])
        && matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
}

fn case_key(name: &str) -> String {
    name.chars()
        .map(|character| {
            let mut uppercase = character.to_uppercase();
            match (uppercase.next(), uppercase.next()) {
                (Some(mapped), None) => mapped,
                _ => character,
            }
        })
        .collect()
}

pub(super) fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    control: &DiscoveryControl,
) -> Result<(), EvidenceError> {
    let mut buffer = [0; 64 * 1024];
    loop {
        control.check()?;
        let read = from.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..read])?;
    }
}
