use super::Msg;
use crate::{Message, model::Action};
use iced::{
    Event, Subscription, event,
    keyboard::{self, Key, Modifiers, key::Named},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Nav {
    Move(isize),
    Collapse,
    Expand,
    Toggle,
    All,
    FocusFilter,
    CopySelected,
    Rename,
    Refresh,
    ReorderUp,
    ReorderDown,
    ReorderTop,
    ReorderBottom,
    ConfirmOrOpen,
    Escape,
    Detail,
    Paste,
    Act(Action),
}

#[must_use]
pub fn map(key: &Key, modifiers: Modifiers) -> Option<Nav> {
    map_with_focus(key, modifiers, false)
}

#[must_use]
pub fn map_with_focus(key: &Key, modifiers: Modifiers, editing_text: bool) -> Option<Nav> {
    if editing_text {
        return match key.as_ref() {
            Key::Named(Named::Escape) => Some(Nav::Escape),
            Key::Named(Named::Enter) => Some(Nav::ConfirmOrOpen),
            _ => None,
        };
    }
    let nav = match key.as_ref() {
        Key::Named(Named::ArrowUp) if modifiers.alt() => Nav::ReorderUp,
        Key::Named(Named::ArrowDown) if modifiers.alt() => Nav::ReorderDown,
        Key::Named(Named::Home) if modifiers.alt() => Nav::ReorderTop,
        Key::Named(Named::End) if modifiers.alt() => Nav::ReorderBottom,
        Key::Named(Named::ArrowDown) => Nav::Move(1),
        Key::Named(Named::ArrowUp) => Nav::Move(-1),
        Key::Named(Named::ArrowLeft) => Nav::Collapse,
        Key::Named(Named::ArrowRight) => Nav::Expand,
        Key::Named(Named::PageDown) => Nav::Move(10),
        Key::Named(Named::PageUp) => Nav::Move(-10),
        Key::Named(Named::Home) => Nav::Move(isize::MIN),
        Key::Named(Named::End) => Nav::Move(isize::MAX),
        Key::Named(Named::Space) => Nav::Toggle,
        Key::Named(Named::Enter) => Nav::ConfirmOrOpen,
        Key::Named(Named::Escape) => Nav::Escape,
        Key::Named(Named::Delete) => Nav::Act(Action::Cancel),
        Key::Named(Named::F2) => Nav::Rename,
        Key::Named(Named::F5) => Nav::Refresh,
        Key::Character("a" | "A") if modifiers.command() => Nav::All,
        Key::Character("f" | "F") if modifiers.command() => Nav::FocusFilter,
        Key::Character("c" | "C") if modifiers.command() => Nav::CopySelected,
        Key::Character("v" | "V") if modifiers.command() => Nav::Paste,
        Key::Character("p") if !modifiers.command() && !modifiers.alt() => Nav::Act(Action::Pause),
        Key::Character("r") if !modifiers.command() && !modifiers.alt() => Nav::Act(Action::Resume),
        Key::Character("i") if !modifiers.command() && !modifiers.alt() => Nav::Detail,
        _ => return None,
    };
    Some(nav)
}

fn translate(event: Event, status: event::Status, _: iced::window::Id) -> Option<Message> {
    match event {
        Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
            Some(Message::Table(Msg::Modifiers(modifiers)))
        }
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if status == event::Status::Ignored =>
        {
            map(&key, modifiers).map(|nav| Message::Table(Msg::Key(nav, modifiers.shift())))
        }
        _ => None,
    }
}

pub fn listen() -> Subscription<Message> {
    event::listen_with(translate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_respect_edit_focus_and_platform_modifiers() {
        let none = Modifiers::empty();
        assert_eq!(
            map_with_focus(&Key::Character("a".into()), Modifiers::CTRL, false),
            Some(Nav::All)
        );
        assert_eq!(
            map_with_focus(&Key::Character("f".into()), Modifiers::CTRL, false),
            Some(Nav::FocusFilter)
        );
        assert_eq!(
            map_with_focus(&Key::Character("c".into()), Modifiers::CTRL, false),
            Some(Nav::CopySelected)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::F2), none, false),
            Some(Nav::Rename)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::F5), none, false),
            Some(Nav::Refresh)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::ArrowUp), Modifiers::ALT, false),
            Some(Nav::ReorderUp)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::ArrowDown), Modifiers::ALT, false),
            Some(Nav::ReorderDown)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::Enter), none, false),
            Some(Nav::ConfirmOrOpen)
        );

        assert_eq!(
            map_with_focus(&Key::Character("p".into()), none, true),
            None
        );
        assert_eq!(map_with_focus(&Key::Named(Named::Delete), none, true), None);
        assert_eq!(
            map_with_focus(&Key::Named(Named::ArrowDown), none, true),
            None
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::Escape), none, true),
            Some(Nav::Escape)
        );
        assert_eq!(
            map_with_focus(&Key::Named(Named::Enter), none, true),
            Some(Nav::ConfirmOrOpen)
        );
    }

    #[test]
    fn ctrl_v_on_the_list_requests_paste_but_not_while_typing() {
        let paste = Key::Character("v".into());
        assert_eq!(
            map_with_focus(&paste, Modifiers::CTRL, false),
            Some(Nav::Paste)
        );
        assert_eq!(map_with_focus(&paste, Modifiers::CTRL, true), None);
        assert_eq!(map_with_focus(&paste, Modifiers::empty(), false), None);
    }
}
