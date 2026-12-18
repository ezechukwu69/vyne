//! The layout of a goal's graph (M56), drawn as text on a grid of cells, so that the window and
//! the terminal show the same thing and Scheme only draws the spans it is given.
//!
//! - **Layers** by longest path: a node is one layer right of the furthest node it needs, so
//!   everything a node needs is to its left.
//! - **Long edges** get a dummy in each layer they cross, so every edge joins two neighbouring
//!   layers and is drawn the same way.
//! - **Order** within a layer by barycentre: sweeps left to right and back, each node placed at
//!   the mean slot of its neighbours in the layer it looks at. Ties keep the order before.
//! - **Edges** are drawn in the gutter between two layers: right from the node, down or up
//!   the gutter's middle column, and right into the node. Each cell keeps which of its four
//!   sides are joined, so edges that meet become `┬ ┴ ├ ┤ ┼`. An edge whose node is done is solid;
//!   one that still waits is dashed (`┄ ┆`), and a cell that both cross is solid.

use std::collections::{BTreeMap, BTreeSet};

/// A node of the graph to lay out: its id, the ids it needs, and whether it is done (its
/// edges are solid).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutNode {
    pub id: i64,
    pub needs: Vec<i64>,
    pub done: bool,
}

/// Where each node sits, and which nodes are next to it for the keys `h l j k`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The real nodes of each layer, top to bottom.
    pub layers: Vec<Vec<i64>>,
    /// Each layer's slots, top to bottom, dummies (`None`) included.
    pub slots: Vec<Vec<Option<i64>>>,
    /// Each node's neighbours.
    pub around: BTreeMap<i64, Around>,
    /// Edges between neighbouring layers' slots: (layer, from slot, to slot, solid).
    edges: Vec<(usize, usize, usize, bool)>,
    /// Each edge whole, for a client that draws lines rather than cells.
    pub paths: Vec<EdgePath>,
}

/// An edge from the node needed to the node that needs it, through the slots it crosses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgePath {
    pub from: i64,
    pub to: i64,
    /// Whether the node needed is done.
    pub solid: bool,
    /// (layer, slot) from `from` to `to`, both included, as [`Layout::slots`] has them.
    pub via: Vec<(usize, usize)>,
}

/// A node's neighbours: what it needs (left), what needs it (right), and the nodes above and
/// below it in its layer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Around {
    pub needs: Vec<i64>,
    pub needed_by: Vec<i64>,
    pub up: Option<i64>,
    pub down: Option<i64>,
}

/// What a span of a drawn line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Nothing.
    Blank,
    /// An edge, solid or dashed.
    Edge { solid: bool },
    /// A node's first line (`0`) or second (`1`).
    Node { id: i64, line: u8 },
}

/// A run of text on a line, all of one part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub part: Part,
}

/// How wide a node's cell is, in characters, unless [`Layout::draw`] is told another width.
pub const NODE_WIDTH: usize = 24;
/// The narrowest a node's cell is drawn.
pub const NODE_WIDTH_MIN: usize = 12;
/// The gutter between two layers.
const GUTTER: usize = 5;
/// Rows a slot takes: a node's two lines and a gap.
const SLOT_ROWS: usize = 3;
/// Sweeps of the barycentre ordering.
const SWEEPS: usize = 4;

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;

/// Lays out the nodes. Needs naming nodes that are not there are left out; a cycle (which
/// the engine refuses) is broken where it is met.
pub fn layout(nodes: &[LayoutNode]) -> Layout {
    let ids: BTreeSet<i64> = nodes.iter().map(|node| node.id).collect();
    let needs: BTreeMap<i64, Vec<i64>> = nodes
        .iter()
        .map(|node| {
            let mut needs: Vec<i64> = node
                .needs
                .iter()
                .copied()
                .filter(|need| ids.contains(need) && *need != node.id)
                .collect();
            needs.sort_unstable();
            needs.dedup();
            (node.id, needs)
        })
        .collect();
    let done: BTreeMap<i64, bool> = nodes.iter().map(|node| (node.id, node.done)).collect();

    // Layers by longest path.
    let mut layer: BTreeMap<i64, usize> = BTreeMap::new();
    fn depth(
        id: i64,
        needs: &BTreeMap<i64, Vec<i64>>,
        layer: &mut BTreeMap<i64, usize>,
        visiting: &mut BTreeSet<i64>,
    ) -> usize {
        if let Some(found) = layer.get(&id) {
            return *found;
        }
        if !visiting.insert(id) {
            return 0;
        }
        let at = needs[&id]
            .iter()
            .map(|need| depth(*need, needs, layer, visiting) + 1)
            .max()
            .unwrap_or(0);
        visiting.remove(&id);
        layer.insert(id, at);
        at
    }
    let mut visiting = BTreeSet::new();
    for node in nodes {
        depth(node.id, &needs, &mut layer, &mut visiting);
    }
    let count = layer.values().max().map_or(0, |most| most + 1);

    // Slots, dummies included: a slot is a real node or a step of a long edge.
    let mut slots: Vec<Vec<Slot>> = vec![Vec::new(); count];
    for node in nodes {
        slots[layer[&node.id]].push(Slot { id: Some(node.id) });
    }
    // Each edge as a chain of (layer, slot) steps; and the links between neighbouring layers.
    let mut links: Vec<(usize, usize, usize, bool)> = Vec::new();
    // Each edge whole, its steps in slots until the slots are placed.
    let mut chains: Vec<EdgePath> = Vec::new();
    for node in nodes {
        let to_layer = layer[&node.id];
        for need in &needs[&node.id] {
            let from_layer = layer[need];
            if from_layer >= to_layer {
                continue;
            }
            let solid = done[need];
            let mut at_slot = slot_of(&slots[from_layer], *need);
            let mut via = vec![(from_layer, at_slot)];
            for (step, crossed) in slots
                .iter_mut()
                .enumerate()
                .take(to_layer)
                .skip(from_layer + 1)
            {
                crossed.push(Slot { id: None });
                let next = crossed.len() - 1;
                links.push((step - 1, at_slot, next, solid));
                via.push((step, next));
                at_slot = next;
            }
            let last = slot_of(&slots[to_layer], node.id);
            links.push((to_layer - 1, at_slot, last, solid));
            via.push((to_layer, last));
            chains.push(EdgePath {
                from: *need,
                to: node.id,
                solid,
                via,
            });
        }
    }

    // Barycentre sweeps: `order[layer][i]` is the slot index at position i.
    let mut order: Vec<Vec<usize>> = slots.iter().map(|s| (0..s.len()).collect()).collect();
    for sweep in 0..SWEEPS {
        let forward = sweep % 2 == 0;
        let layers: Vec<usize> = if forward {
            (1..count).collect()
        } else {
            (0..count.saturating_sub(1)).rev().collect()
        };
        for at in layers {
            let other = if forward { at - 1 } else { at + 1 };
            let place: BTreeMap<usize, usize> = order[other]
                .iter()
                .enumerate()
                .map(|(position, slot)| (*slot, position))
                .collect();
            let mut keyed: Vec<(f64, usize, usize)> = order[at]
                .iter()
                .enumerate()
                .map(|(position, slot)| {
                    let touching: Vec<usize> = links
                        .iter()
                        .filter_map(|(from_layer, from, to, _)| {
                            if forward && *from_layer == other && *to == *slot {
                                Some(place[from])
                            } else if !forward && *from_layer == at && *from == *slot {
                                Some(place[to])
                            } else {
                                None
                            }
                        })
                        .collect();
                    let centre = if touching.is_empty() {
                        position as f64
                    } else {
                        touching.iter().sum::<usize>() as f64 / touching.len() as f64
                    };
                    (centre, position, *slot)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            order[at] = keyed.into_iter().map(|(_, _, slot)| slot).collect();
        }
    }

    // The laid out slots, and the links in positions.
    let positions: Vec<BTreeMap<usize, usize>> = order
        .iter()
        .map(|layer| {
            layer
                .iter()
                .enumerate()
                .map(|(position, slot)| (*slot, position))
                .collect()
        })
        .collect();
    let placed: Vec<Vec<Option<i64>>> = order
        .iter()
        .enumerate()
        .map(|(at, layer)| layer.iter().map(|slot| slots[at][*slot].id).collect())
        .collect();
    let edges = links
        .iter()
        .map(|(at, from, to, solid)| (*at, positions[*at][from], positions[at + 1][to], *solid))
        .collect();
    for chain in &mut chains {
        for (layer, slot) in &mut chain.via {
            *slot = positions[*layer][slot];
        }
    }
    let paths = chains;
    let layers: Vec<Vec<i64>> = placed
        .iter()
        .map(|layer| layer.iter().flatten().copied().collect())
        .collect();
    let mut around: BTreeMap<i64, Around> = BTreeMap::new();
    for layer in &layers {
        for (at, id) in layer.iter().enumerate() {
            let entry = around.entry(*id).or_default();
            entry.up = at.checked_sub(1).map(|up| layer[up]);
            entry.down = layer.get(at + 1).copied();
        }
    }
    for node in nodes {
        for need in &needs[&node.id] {
            if layer[need] < layer[&node.id] {
                around.entry(node.id).or_default().needs.push(*need);
                around.entry(*need).or_default().needed_by.push(node.id);
            }
        }
    }
    // Neighbours in the order they are drawn, so `h` and `l` go to the nearest first.
    let row_of: BTreeMap<i64, usize> = layers
        .iter()
        .flat_map(|layer| layer.iter().enumerate().map(|(row, id)| (*id, row)))
        .collect();
    for entry in around.values_mut() {
        entry.needs.sort_by_key(|id| row_of[id]);
        entry.needed_by.sort_by_key(|id| row_of[id]);
    }
    Layout {
        layers,
        slots: placed,
        around,
        edges,
        paths,
    }
}

/// A place in a layer: a real node, or (`None`) a step of a long edge.
#[derive(Clone, Copy)]
struct Slot {
    id: Option<i64>,
}

fn slot_of(slots: &[Slot], id: i64) -> usize {
    slots
        .iter()
        .position(|slot| slot.id == Some(id))
        .unwrap_or(0)
}

impl Layout {
    /// The nodes in dependency order: layer by layer, top to bottom. The outline's order.
    pub fn order(&self) -> Vec<i64> {
        self.layers.iter().flatten().copied().collect()
    }

    /// The graph as lines of spans, each node's cell `node_width` characters wide (at least
    /// [`NODE_WIDTH_MIN`]). `label(id, line)` gives a node's first and second line, which are
    /// cut or padded to that width.
    pub fn draw(&self, node_width: usize, label: impl Fn(i64, u8) -> String) -> Vec<Vec<Span>> {
        let node_width = node_width.max(NODE_WIDTH_MIN);
        let layers = self.slots.len();
        let height = self.slots.iter().map(Vec::len).max().unwrap_or(0) * SLOT_ROWS;
        let width = layers * (node_width + GUTTER);
        // Each cell: a node's text, or the sides an edge joins and whether it is solid.
        #[derive(Clone, Copy, Default)]
        struct Cell {
            sides: u8,
            solid: bool,
        }
        let mut cells = vec![vec![Cell::default(); width]; height];
        let mut join = |row: usize, col: usize, sides: u8, solid: bool| {
            let cell = &mut cells[row][col];
            cell.sides |= sides;
            cell.solid |= solid;
        };
        let left_of = |layer: usize| layer * (node_width + GUTTER);
        // Dummies are a straight line across their layer.
        for (at, layer) in self.slots.iter().enumerate() {
            for (position, slot) in layer.iter().enumerate() {
                if slot.is_none() {
                    let solid = self
                        .edges
                        .iter()
                        .any(|(l, _, to, solid)| *l + 1 == at && *to == position && *solid);
                    for col in left_of(at)..left_of(at) + node_width {
                        join(position * SLOT_ROWS, col, LEFT | RIGHT, solid);
                    }
                }
            }
        }
        for (at, from, to, solid) in &self.edges {
            let (from_row, to_row) = (from * SLOT_ROWS, to * SLOT_ROWS);
            let start = left_of(*at) + node_width;
            let middle = start + GUTTER / 2;
            let end = start + GUTTER;
            for col in start..middle {
                join(from_row, col, LEFT | RIGHT, *solid);
            }
            if from_row == to_row {
                join(from_row, middle, LEFT | RIGHT, *solid);
            } else {
                let down = to_row > from_row;
                join(
                    from_row,
                    middle,
                    LEFT | if down { DOWN } else { UP },
                    *solid,
                );
                let (low, high) = (from_row.min(to_row), from_row.max(to_row));
                for row in low + 1..high {
                    join(row, middle, UP | DOWN, *solid);
                }
                join(to_row, middle, RIGHT | if down { UP } else { DOWN }, *solid);
            }
            for col in middle + 1..end {
                join(to_row, col, LEFT | RIGHT, *solid);
            }
        }
        let mut lines = Vec::with_capacity(height);
        for (row, cells_of_row) in cells.iter().enumerate() {
            let mut spans: Vec<Span> = Vec::new();
            let push = |spans: &mut Vec<Span>, text: &str, part: Part| match spans.last_mut() {
                Some(last) if last.part == part => last.text.push_str(text),
                _ => spans.push(Span {
                    text: text.to_owned(),
                    part,
                }),
            };
            let mut col = 0;
            while col < width {
                let layer = col / (node_width + GUTTER);
                let in_node = col - left_of(layer) < node_width;
                let slot = row / SLOT_ROWS;
                let line = (row % SLOT_ROWS) as u8;
                if in_node
                    && line < 2
                    && let Some(Some(id)) = self.slots[layer].get(slot)
                {
                    push(
                        &mut spans,
                        &fit(&label(*id, line), node_width),
                        Part::Node { id: *id, line },
                    );
                    col += node_width;
                    continue;
                }
                let cell = cells_of_row[col];
                if cell.sides == 0 {
                    push(&mut spans, " ", Part::Blank);
                } else {
                    let glyph = glyph(cell.sides, cell.solid).to_string();
                    push(&mut spans, &glyph, Part::Edge { solid: cell.solid });
                }
                col += 1;
            }
            // Blanks at the end of a line are dropped.
            if spans.last().is_some_and(|span| span.part == Part::Blank) {
                spans.pop();
            }
            lines.push(spans);
        }
        lines
    }
}

/// A node's line cut or padded to exactly `width` characters, with `…` where cut.
fn fit(text: &str, width: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() > width {
        let mut cut: String = chars[..width - 1].iter().collect();
        cut.push('…');
        cut
    } else {
        format!("{text:<width$}")
    }
}

fn glyph(sides: u8, solid: bool) -> char {
    match (sides, solid) {
        (s, true) if s == LEFT | RIGHT => '─',
        (s, false) if s == LEFT | RIGHT => '┄',
        (s, _) if s == LEFT || s == RIGHT => {
            if solid {
                '─'
            } else {
                '┄'
            }
        }
        (s, true) if s == UP | DOWN => '│',
        (s, false) if s == UP | DOWN => '┆',
        (s, _) if s == UP || s == DOWN => {
            if solid {
                '│'
            } else {
                '┆'
            }
        }
        (s, _) if s == RIGHT | DOWN => '┌',
        (s, _) if s == LEFT | DOWN => '┐',
        (s, _) if s == RIGHT | UP => '└',
        (s, _) if s == LEFT | UP => '┘',
        (s, _) if s == UP | DOWN | RIGHT => '├',
        (s, _) if s == UP | DOWN | LEFT => '┤',
        (s, _) if s == LEFT | RIGHT | DOWN => '┬',
        (s, _) if s == LEFT | RIGHT | UP => '┴',
        _ => '┼',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: i64, needs: &[i64]) -> LayoutNode {
        LayoutNode {
            id,
            needs: needs.to_vec(),
            done: id == 1,
        }
    }

    fn text(lines: &[Vec<Span>]) -> Vec<String> {
        lines
            .iter()
            .map(|spans| spans.iter().map(|span| span.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn layers_follow_the_longest_path_and_long_edges_pass_through() {
        // 1 → 2 → 3, and 1 → 3 directly: 3 is two layers right of 1.
        let layout = layout(&[node(1, &[]), node(2, &[1]), node(3, &[1, 2])]);
        assert_eq!(layout.layers, [vec![1], vec![2], vec![3]]);
        assert_eq!(
            layout.slots[1].len(),
            2,
            "a dummy carries 1 → 3 past layer 1"
        );
        assert_eq!(layout.around[&3].needs.len(), 2);
        assert_eq!(layout.around[&1].needed_by.len(), 2);
        assert_eq!(layout.order(), [1, 2, 3]);
    }

    #[test]
    fn a_sweep_removes_a_crossing() {
        // 1 and 2 on the left; 3 needs 2 and 4 needs 1. Entered in that order they cross.
        let layout = layout(&[node(1, &[]), node(2, &[]), node(4, &[1]), node(3, &[2])]);
        assert_eq!(layout.layers[0], [1, 2]);
        assert_eq!(layout.layers[1], [4, 3], "4 sits by 1, 3 by 2");
        assert_eq!(layout.around[&4].down, Some(3));
        assert_eq!(layout.around[&3].up, Some(4));
        assert_eq!(layout.around[&3].down, None);
    }

    #[test]
    fn edges_are_drawn_on_the_grid_solid_from_done_nodes_and_dashed_else() {
        let layout = layout(&[node(1, &[]), node(2, &[1]), node(3, &[1]), node(4, &[2, 3])]);
        let lines = layout.draw(NODE_WIDTH, |id, line| {
            if line == 0 {
                format!("node {id}")
            } else {
                String::new()
            }
        });
        let text = text(&lines);
        let width = NODE_WIDTH;
        // Row 0: node 1, a solid edge that splits down to node 3, node 2, a dashed edge to 4.
        assert!(text[0].starts_with("node 1"));
        assert_eq!(
            &text[0][width..].chars().take(GUTTER).collect::<String>(),
            "──┬──"
        );
        let pad = |text: &str| format!("{text:<width$}");
        assert_eq!(
            text[0],
            format!(
                "{}──┬──{}┄┄┬┄┄{}",
                pad("node 1"),
                pad("node 2"),
                pad("node 4")
            )
        );
        assert_eq!(
            text[1].trim_end(),
            format!("{}  │  {}  ┆", " ".repeat(width), " ".repeat(width))
        );
        assert_eq!(
            text[3].trim_end(),
            format!("{}  └──{}┄┄┘", " ".repeat(width), pad("node 3")).trim_end()
        );
        // Spans say what they are, for faces and for the node under the cursor.
        assert!(
            lines[0]
                .iter()
                .any(|span| span.part == Part::Node { id: 4, line: 0 })
        );
        assert!(
            lines[0]
                .iter()
                .any(|span| span.part == Part::Edge { solid: false })
        );
    }

    #[test]
    fn a_long_edge_is_one_path_through_the_slots_it_crosses() {
        let mut done = node(1, &[]);
        done.done = true;
        let layout = layout(&[done, node(2, &[1]), node(3, &[2, 1])]);
        let long = layout
            .paths
            .iter()
            .find(|p| p.from == 1 && p.to == 3)
            .unwrap();
        assert!(long.solid);
        assert_eq!(long.via.len(), 3, "node 1, a dummy in layer 1, node 3");
        assert_eq!(long.via[0], (0, 0));
        assert_eq!(layout.slots[1][long.via[1].1], None);
        assert_eq!(layout.slots[2][long.via[2].1], Some(3));
        let short = layout.paths.iter().find(|p| p.from == 2).unwrap();
        assert!(!short.solid);
        assert_eq!(layout.slots[1][short.via[0].1], Some(2));
    }

    #[test]
    fn nodes_are_drawn_as_wide_as_asked_and_never_below_the_least() {
        let layout = layout(&[node(1, &[]), node(2, &[1])]);
        let title = |_: i64, line: u8| {
            if line == 0 {
                "x".repeat(60)
            } else {
                String::new()
            }
        };
        let wide = text(&layout.draw(40, title));
        assert_eq!(wide[0].chars().count(), 40 + GUTTER + 40);
        assert!(wide[0].starts_with(&format!("{}…", "x".repeat(39))));
        let narrow = text(&layout.draw(3, title));
        assert_eq!(narrow[0].chars().count(), 2 * NODE_WIDTH_MIN + GUTTER);
    }

    #[test]
    fn a_long_title_is_cut_and_nothing_breaks_on_an_empty_graph() {
        assert_eq!(fit(&"x".repeat(40), NODE_WIDTH).chars().count(), NODE_WIDTH);
        assert!(fit(&"x".repeat(40), NODE_WIDTH).ends_with('…'));
        let empty = layout(&[]);
        assert!(empty.draw(NODE_WIDTH, |_, _| String::new()).is_empty());
        // A cycle, which the engine refuses, does not hang the layout.
        let cycle = layout(&[node(1, &[2]), node(2, &[1])]);
        assert_eq!(cycle.order().len(), 2);
    }
}
