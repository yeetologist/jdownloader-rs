use super::Msg;
use crate::{Message, model::Action};
use iced::{
    Event, Subscription, event,
    keyboard::{self, Key, Modifiers, key::Named},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Nav {
    Move(isize),
    Toggle,
    All,
    Escape,
    Detail,
    Act(Action),
}

pub fn map(key: &Key, modifiers: Modifiers) -> Option<Nav> {
    let nav = match key.as_ref() {
        Key::Named(Named::ArrowDown) => Nav::Move(1),
        Key::Named(Named::ArrowUp) => Nav::Move(-1),
        Key::Named(Named::PageDown) => Nav::Move(10),
        Key::Named(Named::PageUp) => Nav::Move(-10),
        Key::Named(Named::Home) => Nav::Move(isize::MIN),
        Key::Named(Named::End) => Nav::Move(isize::MAX),
        Key::Named(Named::Space) => Nav::Toggle,
        Key::Named(Named::Escape) => Nav::Escape,
        Key::Named(Named::Delete) => Nav::Act(Action::Cancel),
        Key::Character("a") if modifiers.command() => Nav::All,
        Key::Character("p") if !modifiers.command() => Nav::Act(Action::Pause),
        Key::Character("r") if !modifiers.command() => Nav::Act(Action::Resume),
        Key::Character("i") if !modifiers.command() => Nav::Detail,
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
