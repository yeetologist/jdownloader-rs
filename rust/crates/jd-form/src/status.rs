use std::collections::HashMap;

#[must_use]
pub fn allowed(code: i32, allowed: &[i32]) -> bool {
    allowed.iter().any(|&c| c == code || c == -1)
}

#[must_use]
pub fn is_ok(code: i32, allowed_codes: &[i32]) -> bool {
    (200..400).contains(&code) || allowed(code, allowed_codes)
}

#[must_use]
pub fn has_allowed(code: i32, allowed: &[i32]) -> bool {
    allowed.contains(&code)
}

#[must_use]
pub fn build(existing: Option<&[i32]>, add: &[i32]) -> Vec<i32> {
    let mut set = JavaSet::default();
    for &value in existing.unwrap_or_default().iter().chain(add) {
        set.insert(value);
    }
    set.table.into_iter().flat_map(|bin| bin.list).collect()
}

fn spread(value: i32) -> i32 {
    value ^ (value.cast_unsigned() >> 16).cast_signed()
}

#[derive(Clone, Copy, Default)]
struct Node {
    left: Option<i32>,
    right: Option<i32>,
    parent: Option<i32>,
    red: bool,
}

#[derive(Default)]
struct Tree {
    root: i32,
    nodes: HashMap<i32, Node>,
}

#[derive(Default)]
struct Bin {
    list: Vec<i32>,
    tree: Option<Tree>,
}

#[derive(Default)]
struct JavaSet {
    table: Vec<Bin>,
    size: usize,
}

fn index(value: i32, len: usize) -> usize {
    (spread(value).cast_unsigned() as usize) & (len - 1)
}

impl JavaSet {
    fn insert(&mut self, value: i32) {
        if self.table.is_empty() {
            self.resize();
        }
        let len = self.table.len();
        let bin = &mut self.table[index(value, len)];
        if bin.list.contains(&value) {
            return;
        }
        if let Some(tree) = &mut bin.tree {
            tree_insert(tree, &mut bin.list, value);
        } else {
            bin.list.push(value);
            if bin.list.len() >= 9 {
                if len < 64 {
                    self.resize();
                } else {
                    bin.tree = Some(treeify(&mut bin.list));
                }
            }
        }
        self.size += 1;
        if self.size > self.table.len() * 3 / 4 {
            self.resize();
        }
    }

    fn resize(&mut self) {
        let old = std::mem::take(&mut self.table);
        let len = if old.is_empty() { 16 } else { old.len() * 2 };
        self.table = (0..len).map(|_| Bin::default()).collect();
        for (position, bin) in old.into_iter().enumerate() {
            let tree = bin.tree.is_some();
            let (low, high): (Vec<i32>, Vec<i32>) =
                bin.list.iter().partition(|&&v| index(v, len) == position);
            let low_kept = high.is_empty();
            let high_kept = low.is_empty();
            let mut slot =
                |list: Vec<i32>, target: usize, kept: bool, original: &mut Option<Tree>| {
                    if list.is_empty() {
                        return;
                    }
                    let mut list = list;
                    let tree = if !tree || list.len() <= 6 {
                        None
                    } else if kept {
                        original.take()
                    } else {
                        Some(treeify(&mut list))
                    };
                    self.table[target] = Bin { list, tree };
                };
            let mut original = bin.tree;
            slot(low, position, low_kept, &mut original);
            slot(high, position + len / 2, high_kept, &mut original);
        }
    }
}

fn treeify(list: &mut Vec<i32>) -> Tree {
    let mut tree = Tree {
        root: list[0],
        nodes: HashMap::new(),
    };
    tree.nodes.insert(list[0], Node::default());
    for &value in &list[1..] {
        let parent = leaf_parent(&tree, value);
        attach(&mut tree, parent, value);
        tree.root = balance(&mut tree, value);
    }
    move_root_to_front(list, tree.root);
    tree
}

fn tree_insert(tree: &mut Tree, list: &mut Vec<i32>, value: i32) {
    let parent = leaf_parent(tree, value);
    attach(tree, parent, value);
    let at = list
        .iter()
        .position(|&v| v == parent)
        .map_or(list.len(), |p| p + 1);
    list.insert(at, value);
    tree.root = balance(tree, value);
    move_root_to_front(list, tree.root);
}

fn move_root_to_front(list: &mut Vec<i32>, root: i32) {
    if let Some(at) = list.iter().position(|&v| v == root) {
        let value = list.remove(at);
        list.insert(0, value);
    }
}

fn leaf_parent(tree: &Tree, value: i32) -> i32 {
    let mut current = tree.root;
    loop {
        let node = tree.nodes[&current];
        let next = if spread(current) > spread(value) {
            node.left
        } else {
            node.right
        };
        match next {
            Some(next) => current = next,
            None => return current,
        }
    }
}

fn attach(tree: &mut Tree, parent: i32, value: i32) {
    let left = spread(parent) > spread(value);
    if let Some(node) = tree.nodes.get_mut(&parent) {
        if left {
            node.left = Some(value);
        } else {
            node.right = Some(value);
        }
    }
    tree.nodes.insert(
        value,
        Node {
            parent: Some(parent),
            ..Node::default()
        },
    );
}

fn node(tree: &mut Tree, key: i32) -> &mut Node {
    tree.nodes.entry(key).or_default()
}

fn red(tree: &Tree, key: Option<i32>) -> bool {
    key.is_some_and(|k| tree.nodes[&k].red)
}

fn balance(tree: &mut Tree, inserted: i32) -> i32 {
    let mut root = tree.root;
    let mut x = inserted;
    node(tree, x).red = true;
    loop {
        let Some(xp) = tree.nodes[&x].parent else {
            node(tree, x).red = false;
            return x;
        };
        let Some(xpp) = tree.nodes[&xp].parent.filter(|_| tree.nodes[&xp].red) else {
            return root;
        };
        let pp_left = tree.nodes[&xpp].left;
        let pp_right = tree.nodes[&xpp].right;
        let left_side = pp_left == Some(xp);
        let uncle = if left_side { pp_right } else { pp_left };
        if red(tree, uncle) {
            if let Some(u) = uncle {
                node(tree, u).red = false;
            }
            node(tree, xp).red = false;
            node(tree, xpp).red = true;
            x = xpp;
            continue;
        }
        let inner = if left_side {
            tree.nodes[&xp].right == Some(x)
        } else {
            tree.nodes[&xp].left == Some(x)
        };
        let mut xp = Some(xp);
        let mut xpp = Some(xpp);
        if inner {
            x = xp.unwrap_or(x);
            root = rotate(tree, root, x, left_side);
            xp = tree.nodes[&x].parent;
            xpp = xp.and_then(|p| tree.nodes[&p].parent);
        }
        if let Some(xp) = xp {
            node(tree, xp).red = false;
            if let Some(xpp) = xpp {
                node(tree, xpp).red = true;
                root = rotate(tree, root, xpp, !left_side);
            }
        }
    }
}

fn rotate(tree: &mut Tree, mut root: i32, p: i32, left: bool) -> i32 {
    let pivot = if left {
        tree.nodes[&p].right
    } else {
        tree.nodes[&p].left
    };
    let Some(r) = pivot else {
        return root;
    };
    let inner = if left {
        tree.nodes[&r].left
    } else {
        tree.nodes[&r].right
    };
    if left {
        node(tree, p).right = inner;
    } else {
        node(tree, p).left = inner;
    }
    if let Some(i) = inner {
        node(tree, i).parent = Some(p);
    }
    let pp = tree.nodes[&p].parent;
    node(tree, r).parent = pp;
    match pp {
        None => {
            root = r;
            node(tree, r).red = false;
        }
        Some(pp) => {
            let parent = node(tree, pp);
            if parent.left == Some(p) {
                parent.left = Some(r);
            } else {
                parent.right = Some(r);
            }
        }
    }
    if left {
        node(tree, r).left = Some(p);
    } else {
        node(tree, r).right = Some(p);
    }
    node(tree, p).parent = Some(r);
    root
}
