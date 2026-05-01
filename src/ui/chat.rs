use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

#[derive(Debug, Clone)]
pub enum ChatTurn {
    User(String),
    Assistant(String),
    Tool { name: String, summary: String },
    System(String),
}

pub struct ChatView<'a> {
    pub turns: &'a [ChatTurn],
    pub input: &'a str,
    pub composing: bool,
    pub focused: bool,
    pub streaming: bool,
}

impl<'a> ChatView<'a> {
    pub fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(3)])
            .split(area);

        let border_style = if self.focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let title = if self.streaming {
            " chat — streaming "
        } else {
            " chat "
        };
        let body_block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(border_style);

        let mut lines: Vec<Line<'_>> = Vec::new();
        for turn in self.turns {
            match turn {
                ChatTurn::User(t) => {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "you  ",
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(t.clone()),
                    ]));
                }
                ChatTurn::Assistant(t) => {
                    lines.push(Line::from(vec![
                        Span::styled(
                            "rgrid",
                            Style::default()
                                .fg(Color::Magenta)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw("  "),
                        Span::raw(t.clone()),
                    ]));
                }
                ChatTurn::Tool { name, summary } => {
                    lines.push(Line::from(vec![
                        Span::styled("tool ", Style::default().fg(Color::Yellow)),
                        Span::raw(format!("{name}({summary})")),
                    ]));
                }
                ChatTurn::System(t) => {
                    lines.push(Line::from(Span::styled(
                        t.clone(),
                        Style::default()
                            .fg(Color::DarkGray)
                            .add_modifier(Modifier::ITALIC),
                    )));
                }
            }
            lines.push(Line::from(""));
        }

        let body = Paragraph::new(lines)
            .block(body_block)
            .wrap(Wrap { trim: false });
        frame.render_widget(body, chunks[0]);

        let input_title = if self.composing {
            " ask Claude (enter to send, esc to cancel) "
        } else {
            " press i to ask Claude "
        };
        let input_block = Block::default()
            .title(input_title)
            .borders(Borders::ALL)
            .border_style(border_style);
        let input_para = Paragraph::new(self.input).block(input_block);
        frame.render_widget(input_para, chunks[1]);
    }
}
