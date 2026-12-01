use cqc_domain::components;

#[test]
fn distinguishes_directed_cycles_from_undirected_groups() {
    let nodes = ["d", "c", "a", "b", "a", "isolated"];
    let edges = [
        ("a", "b"),
        ("b", "a"),
        ("b", "c"),
        ("b", "c"),
        ("d", "c"),
        ("d", "d"),
        ("isolated", "missing"),
        ("missing", "a"),
    ];
    assert_eq!(
        components(nodes, edges, true),
        [vec!["a", "b"], vec!["c"], vec!["d"], vec!["isolated"]]
    );
    assert_eq!(
        components(nodes, edges, false),
        [vec!["a", "b", "c", "d"], vec!["isolated"]]
    );
}

#[test]
fn preserves_the_reference_hosts_utf16_sort_order() {
    assert_eq!(
        components(["\u{e000}", "\u{10000}"], [], true),
        [vec!["\u{10000}"], vec!["\u{e000}"]]
    );
}

#[test]
fn traverses_depth_without_recursion() {
    let nodes: Vec<_> = (0..20_000).map(|id| format!("{id:05}")).collect();
    let edges = nodes
        .windows(2)
        .map(|pair| (pair[0].as_str(), pair[1].as_str()));
    let components = components(nodes.iter().map(String::as_str), edges, true);
    assert_eq!(components.len(), nodes.len());
}
