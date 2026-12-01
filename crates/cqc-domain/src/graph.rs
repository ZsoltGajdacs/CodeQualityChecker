use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

/// Returns strongly connected components for directed edges or connected
/// components for undirected edges. Edges outside the node set are ignored.
pub fn components<'a>(
    nodes: impl IntoIterator<Item = &'a str>,
    edges: impl IntoIterator<Item = (&'a str, &'a str)>,
    directed: bool,
) -> Vec<Vec<&'a str>> {
    let mut nodes: Vec<_> = nodes.into_iter().collect();
    nodes.sort_unstable_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    nodes.dedup();

    let (forward, reverse) = adjacency(&nodes, edges, directed);
    let mut visited = vec![false; nodes.len()];
    let mut groups = Vec::new();
    for root in finish_order(&forward).into_iter().rev() {
        if mark_new(&mut visited, root) {
            groups.push(collect(root, &reverse, &mut visited));
        }
    }
    groups.sort_unstable_by_key(|group| group[0]);
    groups
        .into_iter()
        .map(|group| group.into_iter().map(|index| nodes[index]).collect())
        .collect()
}

type Adjacency = Vec<Vec<usize>>;

fn adjacency<'a>(
    nodes: &[&'a str],
    edges: impl IntoIterator<Item = (&'a str, &'a str)>,
    directed: bool,
) -> (Adjacency, Adjacency) {
    let indexes: BTreeMap<_, _> = nodes
        .iter()
        .copied()
        .enumerate()
        .map(|(index, name)| (name, index))
        .collect();
    let mut forward = vec![Vec::new(); nodes.len()];
    let mut reverse = vec![Vec::new(); nodes.len()];
    let valid_edges = edges
        .into_iter()
        .filter_map(|(from, to)| Some((*indexes.get(from)?, *indexes.get(to)?)));
    for (from, to) in valid_edges {
        forward[from].push(to);
        reverse[to].push(from);
        if !directed {
            forward[to].push(from);
            reverse[from].push(to);
        }
    }
    (forward, reverse)
}

fn collect(root: usize, graph: &[Vec<usize>], visited: &mut [bool]) -> Vec<usize> {
    let mut group = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        group.push(node);
        pending.extend(
            graph[node]
                .iter()
                .copied()
                .filter(|&next| mark_new(visited, next)),
        );
    }
    group.sort_unstable();
    group
}

fn finish_order(graph: &[Vec<usize>]) -> Vec<usize> {
    let mut visited = vec![false; graph.len()];
    let mut finished = Vec::with_capacity(graph.len());
    for root in 0..graph.len() {
        if mark_new(&mut visited, root) {
            finish_from(root, graph, &mut visited, &mut finished);
        }
    }
    finished
}

fn finish_from(root: usize, graph: &[Vec<usize>], visited: &mut [bool], finished: &mut Vec<usize>) {
    let mut pending = vec![(root, graph[root].iter())];
    while let Some((node, neighbors)) = pending.last_mut() {
        if let Some(&next) = neighbors.find(|&&next| mark_new(visited, next)) {
            pending.push((next, graph[next].iter()));
        } else {
            finished.push(*node);
            pending.pop();
        }
    }
}

fn mark_new(visited: &mut [bool], node: usize) -> bool {
    !core::mem::replace(&mut visited[node], true)
}
