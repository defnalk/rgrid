use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState};
use ratatui::Frame;

use crate::data::model::Country;

pub struct CountriesView<'a> {
    pub countries: &'a [Country],
    pub focused: bool,
}

impl<'a> CountriesView<'a> {
    pub fn render(&self, frame: &mut Frame<'_>, area: Rect, state: &mut ListState) {
        let items: Vec<ListItem<'_>> = self
            .countries
            .iter()
            .map(|c| ListItem::new(format!(" {} {}", c.code, c.name)))
            .collect();
        let border_style = if self.focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let block = Block::default()
            .title(" countries ")
            .borders(Borders::ALL)
            .border_style(border_style);
        let list = List::new(items)
            .block(block)
            .highlight_style(
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▶ ");
        frame.render_stateful_widget(list, area, state);
    }
}
