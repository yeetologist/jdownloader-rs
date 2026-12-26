use super::{Link, Message, Model, State, grid, sift};
use iced::{
    Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
};
use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc};

const GAP: f32 = 0.0;
const INSET: f32 = 0.0;

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Link(u64),
    Group(String),
}

type Trees = BTreeMap<usize, (Key, Rc<RefCell<Tree>>)>;

pub(crate) enum Item<'a> {
    Link(&'a Link),
    Group(String, grid::Agg),
}

struct Row<'a> {
    element: Element<'a, Message>,
    node: layout::Node,
    tree: Rc<RefCell<Tree>>,
}

struct Rows<'a> {
    model: &'a Model,
    state: &'a State,
    catalog: &'a sift::Catalog,
    items: Vec<Item<'a>>,
    base: &'a str,
    offsets: Vec<f32>,
    mounted: RefCell<BTreeMap<usize, Row<'a>>>,
}

pub(super) fn list<'a>(
    model: &'a Model,
    state: &'a State,
    catalog: &'a sift::Catalog,
    items: Vec<Item<'a>>,
    base: &'a str,
) -> Element<'a, Message> {
    Element::new(Rows {
        model,
        state,
        catalog,
        items,
        base,
        offsets: Vec::new(),
        mounted: RefCell::default(),
    })
}

impl<'a> Rows<'a> {
    fn element(&self, index: usize) -> Element<'a, Message> {
        let mut link_index = 0;
        for item in &self.items[..index] {
            if matches!(item, Item::Link(_)) {
                link_index += 1;
            }
        }
        match &self.items[index] {
            Item::Link(link) => grid::link_row(
                self.model,
                self.state,
                &grid::Row {
                    link,
                    index: link_index,
                    duplicate: self
                        .catalog
                        .duplicates
                        .get(&link.id)
                        .map(|dup| grid::duplicate_label(self.model, *dup)),
                    base: self.base,
                },
            ),
            Item::Group(name, agg) => grid::group_row(self.state, name, agg, self.base),
        }
    }

    fn row(
        &self,
        index: usize,
        renderer: &Renderer,
        width: f32,
        trees: Option<&mut Trees>,
    ) -> Row<'a> {
        let mut element = self.element(index);
        let tree = if let Some(trees) = trees {
            let key = match &self.items[index] {
                Item::Link(link) => Key::Link(link.id),
                Item::Group(name, _) => Key::Group(name.clone()),
            };
            let (old, tree) = trees
                .entry(index)
                .or_insert_with(|| (key.clone(), Rc::new(RefCell::new(Tree::empty()))));
            if *old != key {
                *old = key;
                *tree.borrow_mut() = Tree::empty();
            }
            tree.borrow_mut().diff(&element);
            Rc::clone(tree)
        } else {
            Rc::new(RefCell::new(Tree::new(&element)))
        };
        let node =
            element
                .as_widget_mut()
                .layout(&mut tree.borrow_mut(), renderer, &limits_for(width));
        Row {
            element,
            node,
            tree,
        }
    }

    fn window(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> std::cell::RefMut<'_, BTreeMap<usize, Row<'a>>> {
        let bounds = layout.bounds();
        let range = visible(&self.offsets, viewport.y - bounds.y, viewport.height);
        let mut rows = self.mounted.borrow_mut();
        let mut trees = tree.state.downcast_ref::<RefCell<Trees>>().borrow_mut();
        trees.retain(|i, _| range.contains(i));
        rows.retain(|i, _| range.contains(i));
        for i in range {
            rows.entry(i)
                .or_insert_with(|| self.row(i, renderer, bounds.width, Some(&mut trees)));
        }
        rows
    }

    fn position<'b>(&self, layout: Layout<'_>, i: usize, node: &'b layout::Node) -> Layout<'b> {
        let bounds = layout.bounds();
        Layout::with_offset(
            Vector::new(bounds.x + INSET, bounds.y + self.offsets[i]),
            node,
        )
    }
}

impl Rows<'_> {
    fn extent(&self) -> f32 {
        self.offsets.last().copied().unwrap_or_default() * 0.37
    }
}

fn scroll_marker(offset: f32) -> f32 {
    (offset * 0.618_034).rem_euclid(1.0) / 1000.0
}

fn limits_for(width: f32) -> layout::Limits {
    layout::Limits::new(
        Size::ZERO,
        Size::new((width - 2.0 * INSET).max(0.0), f32::INFINITY),
    )
}

fn visible(offsets: &[f32], top: f32, height: f32) -> Range<usize> {
    let first = offsets.partition_point(|&y| y <= top).saturating_sub(2);
    let end = offsets.partition_point(|&y| y < top + height);
    first..(end + 1).min(offsets.len())
}

impl Widget<Message, Theme, Renderer> for Rows<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RefCell<Trees>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(RefCell::new(Trees::default()))
    }
    fn operate(
        &mut self,
        _: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for (&i, row) in self.mounted.borrow_mut().iter_mut() {
            row.element.as_widget_mut().operate(
                &mut row.tree.borrow_mut(),
                self.position(layout, i, &row.node),
                renderer,
                operation,
            );
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let width = limits.max().width;
        self.mounted.get_mut().clear();
        self.offsets.clear();
        let mut y = 0.0;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                y += GAP;
            }
            self.offsets.push(y);
            y += match item {
                Item::Group(..) => grid::HEAD,
                Item::Link(_) => grid::ROW,
            };
        }
        layout::Node::new(Size::new(width, y))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for (&i, row) in self.window(tree, layout, viewport, renderer).iter_mut() {
            row.element.as_widget_mut().update(
                &mut row.tree.borrow_mut(),
                event,
                self.position(layout, i, &row.node),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.window(tree, layout, viewport, renderer)
            .iter()
            .map(|(&i, row)| {
                row.element.as_widget().mouse_interaction(
                    &row.tree.borrow(),
                    self.position(layout, i, &row.node),
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let clip = Rectangle {
            height: (clip.height - scroll_marker(viewport.y - bounds.y + self.extent())).max(0.0),
            ..clip
        };
        let rows = self.window(tree, layout, viewport, renderer);
        iced::advanced::Renderer::with_layer(renderer, clip, |renderer| {
            for (&i, row) in rows.iter() {
                let position = self.position(layout, i, &row.node);
                if position.bounds().intersects(viewport) {
                    row.element.as_widget().draw(
                        &row.tree.borrow(),
                        renderer,
                        theme,
                        style,
                        position,
                        cursor,
                        viewport,
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbox::check::Status;
    use iced::{Font, Pixels, widget::column};

    #[test]
    fn scroll_marker_is_invisible_and_changes_with_each_offset() {
        let marks: Vec<f32> = (0..20_000u16)
            .map(|y| scroll_marker(f32::from(y) * 0.5))
            .collect();
        assert!(marks.iter().all(|m| (0.0..0.001).contains(m)));
        assert!(marks.windows(2).all(|w| w[0].to_bits() != w[1].to_bits()));
        for step in [26u16, 40, 120, 251] {
            assert!((0..2000u16).all(|y| scroll_marker(f32::from(y)).to_bits()
                != scroll_marker(f32::from(y + step)).to_bits()));
        }
        assert!(scroll_marker(-3.0) >= 0.0);
    }

    #[test]
    fn scrolling_is_bounded_and_keeps_both_edges() {
        let offsets: Vec<_> = (0..10_000).map(|i: u16| f32::from(i) * 60.).collect();
        assert_eq!(visible(&[], 0., 600.), 0..0);
        assert_eq!(visible(&offsets, 0., 600.), 0..11);
        assert_eq!(visible(&offsets, 300_001., 600.), 4999..5012);
        assert_eq!(visible(&offsets, 599_400., 600.), 9989..10_000);
    }

    fn check_layout(model: &Model, state: &State, width: f32) {
        let renderer = Renderer::new(Font::DEFAULT, Pixels(16.));
        let links = &model.data.links;
        let catalog = state.catalog(links);
        let mut rows = Rows {
            model,
            state,
            catalog,
            items: std::iter::once(Item::Group("test".into(), grid::Agg::default()))
                .chain(links.iter().map(Item::Link))
                .collect(),
            base: "/downloads",
            offsets: Vec::new(),
            mounted: RefCell::default(),
        };
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let mut reference: Element<'_, Message> =
            column((0..rows.items.len()).map(|i| rows.element(i)))
                .spacing(GAP)
                .padding([0., INSET])
                .into();
        let mut tree = Tree::new(&reference);
        let expected = reference
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let node = rows.layout(&mut Tree::empty(), &renderer, &limits);
        assert_eq!(node.size(), expected.size());
        assert_eq!(
            rows.offsets,
            expected
                .children()
                .iter()
                .map(|child| child.bounds().y)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn measured_positions_match_native_column_after_each_change() {
        let mut model = Model::default();
        let mut state = State::default();
        for (id, name) in [
            (1, "test/a.zip".into()),
            (2, "test/long path ".repeat(24)),
            (3, "other/a.zip".into()),
            (4, "test/λ.txt".into()),
            (u64::MAX, "W".repeat(52)),
        ] {
            model.data.links.push(Link { id, name });
        }
        for width in [1400., 340., 900.] {
            check_layout(&model, &state, width);
            state.collapsed.insert("test".into());
            state.selected.insert(3);
            check_layout(&model, &state, width);
            state.checks.results.insert(
                "test/a.zip".into(),
                Status::Available("checked ".repeat(24)),
            );
            check_layout(&model, &state, width);
            state.checks.results.clear();
            state.selected.clear();
            state.collapsed.clear();
            check_layout(&model, &state, width);
        }
        assert_eq!(state.catalog(&model.data.links).duplicates.len(), 1);
        model.data.links[0].name = "new/changed.zip".into();
        state.sync_links(&[]);
        assert!(state.catalog(&model.data.links).duplicates.is_empty());
        check_layout(&model, &state, 900.);
    }
}
