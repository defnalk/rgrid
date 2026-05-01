pub mod chart;
pub mod chat;
pub mod countries;

use ratatui::layout::{Constraint, Direction, Layout, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Countries,
    Chart,
    Chat,
}

pub fn split_main(area: Rect) -> [Rect; 3] {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(24),
            Constraint::Min(40),
            Constraint::Length(48),
        ])
        .split(area);
    [chunks[0], chunks[1], chunks[2]]
}
