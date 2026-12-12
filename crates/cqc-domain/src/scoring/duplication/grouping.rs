use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::components;

use super::Pair;
use crate::scoring::complexity::decimal;
use crate::scoring::{Context, Executable, LocatedFinding, Origin, ordinal};

/// Equivalent project instances share a comparison vertex and retain their finding origins.
pub(super) struct Variants<'body, 'data> {
    pub(super) representatives: Vec<&'body Executable<'data>>,
    aliases: BTreeMap<&'data str, Vec<&'body Executable<'data>>>,
}

impl<'body, 'data> Variants<'body, 'data> {
    pub(super) fn new(candidates: &'body [Executable<'data>]) -> Self {
        let mut representatives = Vec::new();
        let mut aliases = BTreeMap::<_, Vec<_>>::new();
        let mut shared = BTreeMap::new();
        for body in candidates {
            if let Some(source) = body.source_identity {
                let fingerprints: BTreeSet<_> =
                    body.fingerprints.iter().map(String::as_str).collect();
                let signature = (body.language, source, fingerprints);
                if let Some(&representative) = shared.get(&signature) {
                    aliases.entry(representative).or_default().push(body);
                    continue;
                }
                shared.insert(signature, body.id);
            }
            representatives.push(body);
        }
        Self {
            representatives,
            aliases,
        }
    }

    pub(super) fn findings(
        &self,
        context: &Context<'_>,
        matches: &[Pair<'data>],
    ) -> Vec<LocatedFinding<'data>> {
        let by_id: BTreeMap<_, _> = self
            .representatives
            .iter()
            .map(|&body| (body.id, body))
            .collect();
        let links = matches.iter().map(|&(left, right, _)| (left, right));
        let components = components(by_id.keys().copied(), links, false);
        let minimums = component_minimums(&components, matches);
        let mut groups = BTreeMap::<_, CloneGroup<'data>>::new();
        for (index, minimum) in minimums {
            let ids = &components[index];
            let bodies: Vec<_> = ids.iter().map(|id| by_id[id]).collect();
            let (key, sites) = group_identity(ids, &bodies);
            let group = groups
                .entry(key)
                .or_insert_with(|| CloneGroup::new(sites, minimum));
            group.minimum = group.minimum.min(minimum);
            for body in bodies.into_iter().flat_map(|body| self.instances(body)) {
                group.add(body);
            }
        }
        groups
            .into_iter()
            .map(|(key, group)| group.finding(context, &key))
            .collect()
    }

    fn instances(
        &self,
        body: &'body Executable<'data>,
    ) -> impl Iterator<Item = &'body Executable<'data>> {
        core::iter::once(body).chain(self.aliases.get(body.id).into_iter().flatten().copied())
    }
}

fn component_minimums(groups: &[Vec<&str>], matches: &[Pair<'_>]) -> BTreeMap<usize, f64> {
    let mut owners = BTreeMap::new();
    for (index, group) in groups.iter().enumerate() {
        for &id in group {
            owners.insert(id, index);
        }
    }
    let mut minimums = BTreeMap::<_, f64>::new();
    for &(left, _, similarity) in matches {
        minimums
            .entry(owners[left])
            .and_modify(|previous| *previous = previous.min(similarity))
            .or_insert(similarity);
    }
    minimums
}

fn group_identity(ids: &[&str], bodies: &[&Executable<'_>]) -> (String, usize) {
    if bodies.iter().all(|body| body.source_identity.is_none()) {
        return (ids.join("|"), ids.len());
    }
    let mut sites: Vec<_> = bodies
        .iter()
        .map(|body| match body.source_identity {
            Some(source) => format!("source:{source}"),
            None => format!("fact:{}", body.id),
        })
        .collect();
    sites.sort_unstable_by(|left, right| ordinal(left, right));
    sites.dedup();
    let mut key = String::from("shared:");
    for site in &sites {
        key.push_str(&format!("{}:{site}", site.len()));
    }
    (key, sites.len())
}

struct CloneGroup<'a> {
    sites: usize,
    minimum: f64,
    methods_only: bool,
    origins: Vec<Origin<'a>>,
}

impl<'a> CloneGroup<'a> {
    fn new(sites: usize, minimum: f64) -> Self {
        Self {
            sites,
            minimum,
            methods_only: true,
            origins: Vec::new(),
        }
    }

    fn add(&mut self, body: &Executable<'a>) {
        self.methods_only &= body.method.is_some();
        self.origins.push(Origin::new(body.type_id, body.location));
    }

    fn finding(self, context: &Context<'_>, key: &str) -> LocatedFinding<'a> {
        let kind = if self.methods_only {
            "methods"
        } else {
            "executable bodies"
        };
        let minimum = decimal(self.minimum, 3);
        context.finding(
            "duplication.group",
            key,
            format!("Structural duplicate group with {} {kind}; minimum qualifying pair similarity {minimum}.", self.sites),
            "Inspect all locations and extract shared behavior only when it improves cohesion; parameterized test cases may be intentional.",
            1,
            self.origins,
        )
    }
}
