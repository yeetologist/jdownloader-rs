use iced::{
    Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

use crate::Message;

const INSET: f32 = 0.000_4;

pub(crate) struct Own<'a> {
    content: Element<'a, Message>,
}

pub(crate) fn own(content: Element<'_, Message>) -> Element<'_, Message> {
    Element::new(Own { content })
}

fn bounds(layout: Layout<'_>, viewport: &Rectangle) -> Option<Rectangle> {
    layout
        .bounds()
        .intersection(viewport)
        .map(|clip| Rectangle {
            height: (clip.height - INSET).max(0.0),
            ..clip
        })
}

impl Widget<Message, Theme, Renderer> for Own<'_> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        let Some(clip) = bounds(layout, viewport) else {
            return;
        };
        iced::advanced::Renderer::with_layer(renderer, clip, |renderer| {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, &clip);
        });
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_bounds_differ_from_the_panel_but_stay_inside_it() {
        let node = layout::Node::new(Size::new(800.0, 600.0)).move_to((20.0, 30.0));
        let layout = Layout::new(&node);
        let viewport = Rectangle::new((0.0, 0.0).into(), Size::new(1440.0, 1080.0));
        let clip = bounds(layout, &viewport).unwrap();
        assert_ne!(clip, layout.bounds());
        assert!(layout.bounds().contains(clip.position()));
        assert!((layout.bounds().height - clip.height) < 0.001);
        let hidden = Rectangle::new((0.0, 900.0).into(), Size::new(100.0, 100.0));
        assert!(bounds(layout, &hidden).is_none());
    }
}
