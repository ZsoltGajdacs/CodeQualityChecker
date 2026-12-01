use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::Finding;

use super::{Context, Family, LocatedFinding, locations, ordinal, sorted_strings};

pub(super) struct Findings<'a> {
    pub(super) entries: Vec<LocatedFinding<'a>>,
    by_type: BTreeMap<String, Vec<usize>>,
    by_file_and_type: BTreeMap<(&'a str, &'a str), Vec<usize>>,
}

impl<'a> Findings<'a> {
    pub(super) fn new(context: &Context<'_>, family: &'a Family<'a>) -> Self {
        let touched = context.input.changed.is_some();
        let mut entries = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for item in &family.findings {
            if let Some(selected) = select_finding(context, item, family.trim_locations)
                && seen.insert(&item.finding.id)
            {
                entries.push(selected);
            }
        }
        entries.sort_by(|left, right| ordinal(&left.finding.id, &right.finding.id));
        let mut by_type = BTreeMap::<_, Vec<_>>::new();
        let mut by_file_and_type = BTreeMap::<_, Vec<_>>::new();
        for (index, item) in entries.iter().enumerate() {
            for entity in &item.finding.entity_ids {
                by_type.entry(entity.clone()).or_default().push(index);
            }
            for key in visible_origins(item, touched) {
                by_file_and_type.entry(key).or_default().push(index);
            }
        }
        Self {
            entries,
            by_type,
            by_file_and_type,
        }
    }

    pub(super) fn for_type(&self, type_id: &str, file: Option<&str>) -> Vec<&Finding> {
        let indexes = match file {
            Some(file) => self.by_file_and_type.get(&(file, type_id)),
            None => self.by_type.get(type_id),
        };
        indexes
            .into_iter()
            .flatten()
            .map(|&index| &self.entries[index].finding)
            .collect()
    }
}

fn visible_origins<'a>(item: &LocatedFinding<'a>, touched: bool) -> BTreeSet<(&'a str, &'a str)> {
    item.origins
        .iter()
        .filter(|origin| touched || item.finding.locations.contains(origin.location))
        .map(|origin| (origin.location.file.as_str(), origin.type_id))
        .collect()
}

fn select_finding<'a>(
    context: &Context<'_>,
    item: &LocatedFinding<'a>,
    trim: bool,
) -> Option<LocatedFinding<'a>> {
    let origins: Vec<_> = item
        .origins
        .iter()
        .copied()
        .filter(|origin| context.includes(origin.touch_range.unwrap_or(origin.location)))
        .collect();
    if origins.is_empty() {
        return None;
    }
    let mut finding = item.finding.clone();
    if context.input.changed.is_some() {
        finding.entity_ids = sorted_strings(origins.iter().map(|origin| origin.type_id));
        if trim {
            finding.locations = origins
                .iter()
                .map(|origin| origin.location.clone())
                .collect();
            finding.locations.sort_by(locations);
            finding.locations.dedup();
        }
    }
    Some(LocatedFinding { finding, origins })
}
