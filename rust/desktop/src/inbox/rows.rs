use super::{Link, Message, Model, Msg, State, Status, card, packages::LinkPkgMsg, sift};
use iced::{
    Alignment::Center,
    Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    widget::{button, checkbox, row, text},
};
use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc};

const GAP: f32 = 6.0;
const INSET: f32 = 12.0;

#[derive(Default)]
pub(super) struct Heights {
    width: f32,
    plain: [Option<Plain>; 2],
    groups: BTreeMap<String, (usize, bool, f32)>,
    cards: BTreeMap<u64, (Option<Status>, [Option<f32>; 2])>,
}

struct Plain {
    max_name: usize,
    height: f32,
}

impl Plain {
    fn measure(renderer: &Renderer, width: f32, model: &Model, state: &State) -> Self {
        let sample = Link {
            id: 1,
            name: "x".into(),
        };
        let mut card = card(model, state, &sample, None);
        let mut tree = Tree::new(&card);
        let node = card
            .as_widget_mut()
            .layout(&mut tree, renderer, &limits_for(width));
        let label = node
            .children()
            .first()
            .and_then(|row| row.children().first())
            .and_then(|checkbox| checkbox.children().get(1));
        let widest = (b' '..=b'~')
            .map(|byte| {
                let mut glyph: Element<'_, Message> = text(char::from(byte).to_string()).into();
                let mut tree = Tree::new(&glyph);
                glyph
                    .as_widget_mut()
                    .layout(&mut tree, renderer, &layout::Limits::NONE)
                    .size()
                    .width
                    .ceil()
            })
            .fold(0.0, f32::max);
        let mut available = label.map_or(0.0, |label| label.size().width);
        let mut max_name: usize = 0;
        while widest > 0.0 && available.is_finite() && available > widest && max_name < 1024 {
            available -= widest;
            max_name += 1;
        }
        Self {
            max_name: max_name.saturating_sub("#18446744073709551615    ".len()),
            height: node.size().height,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Link(u64),
    Group(String),
}

type Trees = BTreeMap<usize, (Key, Rc<RefCell<Tree>>)>;

enum Item<'a> {
    Link(&'a Link),
    Group(String, usize),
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
    offsets: Vec<f32>,
    mounted: RefCell<BTreeMap<usize, Row<'a>>>,
}

pub(super) fn list<'a>(
    model: &'a Model,
    state: &'a State,
    catalog: &'a sift::Catalog,
    links: Vec<&'a Link>,
) -> Element<'a, Message> {
    let items = if state.grouped {
        let mut items = Vec::new();
        for (name, group) in state.pkg.packages.group(&links) {
            let collapsed = state.collapsed.contains(&name);
            items.push(Item::Group(name, group.len()));
            if !collapsed {
                items.extend(group.into_iter().map(Item::Link));
            }
        }
        items
    } else {
        links.into_iter().map(Item::Link).collect()
    };
    Element::new(Rows {
        model,
        state,
        catalog,
        items,
        offsets: Vec::new(),
        mounted: RefCell::default(),
    })
}

impl<'a> Rows<'a> {
    fn element(&self, index: usize) -> Element<'a, Message> {
        match &self.items[index] {
            Item::Link(link) => card(
                self.model,
                self.state,
                link,
                self.catalog.duplicates.get(&link.id),
            ),
            Item::Group(name, count) => self.group_element(name, *count),
        }
    }

    fn group_element(&self, name: &str, count: usize) -> Element<'a, Message> {
        let marker = if self.state.collapsed.contains(name) {
            "+"
        } else {
            "-"
        };
        let prio = self.state.pkg.packages.priority_of(name);
        let prio_tag = if prio != 0 {
            format!(" [{prio:+}]")
        } else {
            String::new()
        };
        let folder_tag = self.state.pkg.packages.folder_of(name);
        let title = if folder_tag.is_empty() {
            format!("{marker}  {name}{prio_tag}  ({count})")
        } else {
            format!("{marker}  {name}{prio_tag}  ({count}) · {folder_tag}")
        };
        let pkg = name.to_owned();
        let selected = self.state.pkg.selected_packages.contains(name);
        let drag_btn = if self.state.pkg.drag.is_some() {
            button(text("Drop").size(11))
                .padding([2, 6])
                .style(button::primary)
                .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::DropOnPackage(
                    pkg.clone(),
                ))))
        } else {
            pkg_btn(
                "Drag",
                LinkPkgMsg::StartDrag(crate::pkg_ui::DragItem::Package(pkg.clone())),
            )
        };
        row![
            button(text(title).size(15))
                .style(button::secondary)
                .on_press(Message::Inbox(Msg::TogglePackageCollapse(pkg.clone()))),
            checkbox(selected).size(14).on_toggle({
                let p = pkg.clone();
                move |on| Message::Inbox(Msg::LinkPkg(LinkPkgMsg::SelectPackage(p.clone(), on)))
            }),
            drag_btn,
            pkg_btn("↑", LinkPkgMsg::MovePackage(pkg.clone(), -1)),
            pkg_btn("↓", LinkPkgMsg::MovePackage(pkg.clone(), 1)),
            pkg_btn(
                "P+",
                LinkPkgMsg::SetPriority(pkg.clone(), (prio + 1).clamp(-3, 3))
            ),
            pkg_btn("Ren", LinkPkgMsg::StartRename(pkg.clone())),
            pkg_btn("Dest", LinkPkgMsg::OpenDestination(pkg.clone())),
            pkg_btn("Merge", LinkPkgMsg::MergeSelected(pkg.clone())),
            pkg_btn("Split", LinkPkgMsg::StartSplit(pkg.clone())),
            pkg_btn("Host", LinkPkgMsg::SplitByHost(pkg)),
        ]
        .spacing(4)
        .align_y(Center)
        .into()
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

    fn layout(
        &mut self,
        _: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let mut cache = self.state.heights.borrow_mut();
        if cache.width.to_bits() != width.to_bits() {
            *cache = Heights {
                width,
                ..Heights::default()
            };
        }
        self.mounted.get_mut().clear();
        self.offsets.clear();
        let mut y = 0.0;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                y += GAP;
            }
            self.offsets.push(y);
            let measure = || self.row(i, renderer, width, None).node.size().height;
            y += match item {
                Item::Group(name, count) => {
                    let collapsed = self.state.collapsed.contains(name);
                    if let Some(&(last, closed, height)) = cache.groups.get(name)
                        && last == *count
                        && closed == collapsed
                    {
                        height
                    } else {
                        let height = measure();
                        cache
                            .groups
                            .insert(name.clone(), (*count, collapsed, height));
                        height
                    }
                }
                Item::Link(link) => {
                    let status = self.state.checks.results.get(&link.name);
                    let mode = usize::from(self.state.selected.is_empty());
                    if status.is_none()
                        && !self.catalog.duplicates.contains_key(&link.id)
                        && link.name.is_ascii()
                        && !link.name.as_bytes().iter().any(u8::is_ascii_control)
                        && iced::advanced::text::Shaping::default()
                            != iced::advanced::text::Shaping::Advanced
                    {
                        let plain = cache.plain[mode].get_or_insert_with(|| {
                            Plain::measure(renderer, width, self.model, self.state)
                        });
                        if !link.name.is_empty() && link.name.len() <= plain.max_name {
                            y += plain.height;
                            continue;
                        }
                    }
                    let (last, heights) = cache.cards.entry(link.id).or_default();
                    if last.as_ref() != status {
                        *last = status.cloned();
                        *heights = [None; 2];
                    }
                    *heights[mode].get_or_insert_with(measure)
                }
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
        for (&i, row) in self.window(tree, layout, viewport, renderer).iter() {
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
    }
}

fn pkg_btn(label: &'static str, msg: LinkPkgMsg) -> button::Button<'static, Message> {
    button(text(label).size(11))
        .padding([2, 5])
        .style(button::subtle)
        .on_press(Message::Inbox(Msg::LinkPkg(msg)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Font, Pixels, widget::column};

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
            items: std::iter::once(Item::Group("test".into(), links.len()))
                .chain(links.iter().map(Item::Link))
                .collect(),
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
