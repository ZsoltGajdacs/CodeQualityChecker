use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{Finding, TypeFact};

use super::{Context, Contribution, Family, SelectedEvidence};

#[derive(Default)]
struct Part<'a> {
    declarations: Vec<&'a TypeFact>,
    contributions: Vec<&'a Contribution<'a>>,
}

pub(super) struct Selection<'a> {
    parts: Parts<'a>,
    pub(super) types: BTreeMap<&'a str, Vec<&'a str>>,
    pub(super) files: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Selection<'a> {
    pub(super) fn new(context: &Context<'_>, family: &'a Family<'a>) -> Self {
        let (mut parts, declaration_order) = declarations(&family.types);
        align_contributions(&mut parts, context, &family.contributions);
        if context.input.changed.is_some() {
            parts.retain(|_, part| part.is_touched(family));
        }
        let mut types = BTreeMap::<_, Vec<_>>::new();
        let mut files = BTreeMap::<_, Vec<_>>::new();
        for (type_id, file) in declaration_order {
            if parts.contains_key(&(type_id, file)) {
                types.entry(type_id).or_default().push(file);
                files.entry(file).or_default().push(type_id);
            }
        }
        Self {
            parts,
            types,
            files,
        }
    }

    pub(super) fn selected(
        &self,
        type_id: &'a str,
        file: Option<&'a str>,
        findings: Vec<&'a Finding>,
        touched: bool,
    ) -> SelectedEvidence<'a> {
        let mut declarations = Vec::new();
        let mut contributions = Vec::new();
        let files = file.as_slice();
        let files = if file.is_some() {
            files
        } else {
            self.types[type_id].as_slice()
        };
        for file in files {
            let part = &self.parts[&(type_id, *file)];
            declarations.extend(part.declarations.iter().copied());
            contributions.extend(part.contributions.iter().copied());
        }
        SelectedEvidence {
            type_id,
            declarations,
            contributions,
            findings,
            touched,
        }
    }
}

type PartKey<'a> = (&'a str, &'a str);
type Parts<'a> = BTreeMap<PartKey<'a>, Part<'a>>;

impl Part<'_> {
    fn is_touched(&self, family: &Family<'_>) -> bool {
        !self.contributions.is_empty()
            || self
                .declarations
                .iter()
                .any(|item| (family.include_touched_declaration)(item))
    }
}

fn declarations<'a>(types: &[&'a TypeFact]) -> (Parts<'a>, Vec<PartKey<'a>>) {
    let mut parts = BTreeMap::<_, Part<'_>>::new();
    let mut declaration_order = Vec::new();
    for &item in types {
        let key = (item.id.as_str(), item.location.file.as_str());
        let part = parts.entry(key).or_default();
        if part.declarations.is_empty() {
            declaration_order.push(key);
        }
        part.declarations.push(item);
    }
    (parts, declaration_order)
}

fn align_contributions<'a>(
    parts: &mut Parts<'a>,
    context: &Context<'_>,
    contributions: &'a [Contribution<'a>],
) {
    for item in contributions {
        if context.includes(item.location)
            && let Some(part) = parts.get_mut(&(item.type_id, item.location.file.as_str()))
        {
            part.contributions.push(item);
        }
    }
}
