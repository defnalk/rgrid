use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::backend::Backend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::widgets::{ListState, Paragraph};
use ratatui::Terminal;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::claude::client::{ChatMessage, ClaudeClient, Role, StreamEvent};
use crate::claude::SYSTEM_PROMPT;
use crate::data::model::{Country, Dataset};
use crate::ui::chat::{ChatTurn, ChatView};
use crate::ui::chart::{legend_line, ChartView};
use crate::ui::countries::CountriesView;
use crate::ui::{split_main, Pane};

pub struct App {
    pub countries: Vec<Country>,
    pub list_state: ListState,
    pub dataset: Arc<Dataset>,
    pub turns: Vec<ChatTurn>,
    pub history: Vec<ChatMessage>,
    pub input: String,
    pub focus: Pane,
    pub composing: bool,
    pub streaming: bool,
    pub claude: Option<ClaudeClient>,
    pub status: String,
    pub should_quit: bool,
    pub stream_tx: mpsc::Sender<StreamEvent>,
}

impl App {
    pub fn new(
        countries: Vec<Country>,
        dataset: Arc<Dataset>,
        claude: Option<ClaudeClient>,
        stream_tx: mpsc::Sender<StreamEvent>,
    ) -> Self {
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        let mut status = String::new();
        if claude.is_none() {
            status.push_str("ANTHROPIC_API_KEY not set — chat disabled");
        }
        Self {
            countries,
            list_state,
            dataset,
            turns: Vec::new(),
            history: Vec::new(),
            input: String::new(),
            focus: Pane::Countries,
            composing: false,
            streaming: false,
            claude,
            status,
            should_quit: false,
            stream_tx,
        }
    }

    pub fn selected_country(&self) -> Option<&Country> {
        self.list_state
            .selected()
            .and_then(|i| self.countries.get(i))
    }

    pub fn select_next(&mut self) {
        let n = self.countries.len();
        if n == 0 {
            return;
        }
        let i = self.list_state.selected().map_or(0, |i| (i + 1) % n);
        self.list_state.select(Some(i));
    }

    pub fn select_prev(&mut self) {
        let n = self.countries.len();
        if n == 0 {
            return;
        }
        let i = self
            .list_state
            .selected()
            .map_or(0, |i| if i == 0 { n - 1 } else { i - 1 });
        self.list_state.select(Some(i));
    }

    pub fn cycle_focus(&mut self) {
        self.focus = match self.focus {
            Pane::Countries => Pane::Chart,
            Pane::Chart => Pane::Chat,
            Pane::Chat => Pane::Countries,
        };
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if self.composing {
            self.handle_compose_key(key);
            return;
        }
        if matches!(key.code, KeyCode::Char('c'))
            && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.should_quit = true;
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Tab => self.cycle_focus(),
            KeyCode::Up | KeyCode::Char('k') => self.select_prev(),
            KeyCode::Down | KeyCode::Char('j') => self.select_next(),
            KeyCode::Char('i') => {
                if self.claude.is_some() && !self.streaming {
                    self.composing = true;
                    self.focus = Pane::Chat;
                    self.input.clear();
                } else if self.claude.is_none() {
                    self.status = "set ANTHROPIC_API_KEY to chat".into();
                }
            }
            _ => {}
        }
    }

    fn handle_compose_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.composing = false;
                self.input.clear();
            }
            KeyCode::Enter => {
                let prompt = std::mem::take(&mut self.input);
                let prompt = prompt.trim().to_owned();
                if !prompt.is_empty() {
                    self.submit_prompt(prompt);
                }
                self.composing = false;
            }
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char(c) => self.input.push(c),
            _ => {}
        }
    }

    fn submit_prompt(&mut self, prompt: String) {
        let Some(client) = self.claude.clone() else {
            self.status = "no Claude client".into();
            return;
        };
        if self.streaming {
            return;
        }
        self.turns.push(ChatTurn::User(prompt.clone()));
        self.turns.push(ChatTurn::Assistant(String::new()));
        let mut framed = prompt;
        if let Some(c) = self.selected_country() {
            framed = format!("[selected: {} {}]\n\n{}", c.code, c.name, framed);
        }
        let mut history = self.history.clone();
        history.push(ChatMessage::user_text(framed));
        self.streaming = true;
        let dataset = self.dataset.clone();
        let tx = self.stream_tx.clone();
        tokio::spawn(async move {
            if let Err(e) = client
                .converse(SYSTEM_PROMPT, history, dataset, tx.clone())
                .await
            {
                let _ = tx.send(StreamEvent::Error(e.to_string())).await;
            }
        });
    }

    pub fn on_stream(&mut self, ev: StreamEvent) {
        match ev {
            StreamEvent::Token(t) => {
                if let Some(ChatTurn::Assistant(s)) = self.turns.last_mut() {
                    s.push_str(&t);
                } else {
                    self.turns.push(ChatTurn::Assistant(t));
                }
            }
            StreamEvent::ToolUse { name, input } => {
                let summary = summarize_input(&input);
                self.turns.push(ChatTurn::Tool { name, summary });
                self.turns.push(ChatTurn::Assistant(String::new()));
            }
            StreamEvent::Done { history, .. } => {
                self.history = history;
                self.streaming = false;
                if let Some(ChatTurn::Assistant(s)) = self.turns.last() {
                    if s.is_empty() {
                        self.turns.pop();
                    }
                }
            }
            StreamEvent::Error(e) => {
                self.streaming = false;
                self.turns.push(ChatTurn::System(format!("error: {e}")));
            }
        }
    }

    pub fn render<B: Backend>(&mut self, terminal: &mut Terminal<B>) -> Result<()> {
        terminal.draw(|f| {
            let outer = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(1),
                    Constraint::Min(10),
                    Constraint::Length(1),
                ])
                .split(f.area());

            let header = Paragraph::new(format!(
                "rgrid — the European grid in your terminal — {}",
                self.dataset.source
            ))
            .style(Style::default().fg(Color::Magenta));
            f.render_widget(header, outer[0]);

            let panes = split_main(outer[1]);
            let countries_area = panes[0];
            let chart_area = panes[1];
            let chat_area = panes[2];

            let cv = CountriesView {
                countries: &self.countries,
                focused: self.focus == Pane::Countries,
            };
            cv.render(f, countries_area, &mut self.list_state);

            let selected = self.selected_country();
            let (name, days): (&str, Vec<_>) = if let Some(c) = selected {
                let d = self.dataset.last_n_days(&c.code, 30);
                (c.name.as_str(), d)
            } else {
                ("—", Vec::new())
            };
            let chart = ChartView {
                country_name: name,
                days: &days,
                focused: self.focus == Pane::Chart,
            };
            chart.render(f, chart_area);

            let chat = ChatView {
                turns: &self.turns,
                input: &self.input,
                composing: self.composing,
                focused: self.focus == Pane::Chat,
                streaming: self.streaming,
            };
            chat.render(f, chat_area);

            let footer_text = if self.status.is_empty() {
                format!(
                    "{}     tab: switch pane · ↑↓: country · i: ask · q: quit",
                    legend_line()
                )
            } else {
                format!("{}     {}", legend_line(), self.status)
            };
            let footer =
                Paragraph::new(footer_text).style(Style::default().fg(Color::DarkGray));
            f.render_widget(footer, outer[2]);
        })?;
        Ok(())
    }
}

pub async fn run<B: Backend>(
    terminal: &mut Terminal<B>,
    mut app: App,
    mut stream_rx: mpsc::Receiver<StreamEvent>,
) -> Result<()> {
    use crossterm::event::EventStream;
    use futures_util::StreamExt;
    let mut events = EventStream::new();
    loop {
        app.render(terminal)?;
        if app.should_quit {
            break;
        }
        tokio::select! {
            maybe_evt = events.next() => {
                if let Some(Ok(Event::Key(k))) = maybe_evt {
                    app.handle_key(k);
                }
            }
            Some(ev) = stream_rx.recv() => {
                app.on_stream(ev);
            }
        }
    }
    Ok(())
}

fn summarize_input(input: &Value) -> String {
    if let Some(obj) = input.as_object() {
        let mut parts: Vec<String> = obj
            .iter()
            .map(|(k, v)| format!("{k}={}", short_value(v)))
            .collect();
        parts.sort();
        parts.join(", ")
    } else {
        input.to_string()
    }
}

fn short_value(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => v.to_string(),
    }
}

pub fn assistant_text(messages: &[ChatMessage]) -> String {
    for m in messages.iter().rev() {
        if m.role != Role::Assistant {
            continue;
        }
        let mut out = String::new();
        match &m.content {
            Value::Array(arr) => {
                for blk in arr {
                    if blk["type"] == "text" {
                        if let Some(t) = blk["text"].as_str() {
                            out.push_str(t);
                        }
                    }
                }
            }
            Value::String(s) => out.push_str(s),
            _ => {}
        }
        if !out.is_empty() {
            return out;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::default_countries;

    fn make_app() -> App {
        let (tx, _rx) = mpsc::channel(1);
        App::new(default_countries(), Arc::new(Dataset::default()), None, tx)
    }

    #[test]
    fn select_wraps() {
        let mut app = make_app();
        app.list_state.select(Some(0));
        app.select_prev();
        assert_eq!(
            app.list_state.selected(),
            Some(default_countries().len() - 1)
        );
        app.select_next();
        assert_eq!(app.list_state.selected(), Some(0));
    }

    #[test]
    fn focus_cycles() {
        let mut app = make_app();
        assert_eq!(app.focus, Pane::Countries);
        app.cycle_focus();
        assert_eq!(app.focus, Pane::Chart);
        app.cycle_focus();
        assert_eq!(app.focus, Pane::Chat);
        app.cycle_focus();
        assert_eq!(app.focus, Pane::Countries);
    }

    #[test]
    fn q_quits() {
        let mut app = make_app();
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }

    #[test]
    fn ctrl_c_quits() {
        let mut app = make_app();
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.should_quit);
    }

    #[test]
    fn i_without_claude_sets_status() {
        let mut app = make_app();
        app.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
        assert!(!app.composing);
        assert!(!app.status.is_empty());
    }

    #[test]
    fn assistant_text_picks_latest() {
        let history = vec![
            ChatMessage {
                role: Role::Assistant,
                content: serde_json::json!([{"type":"text","text":"first"}]),
            },
            ChatMessage::user_text("u"),
            ChatMessage {
                role: Role::Assistant,
                content: serde_json::json!([{"type":"text","text":"latest"}]),
            },
        ];
        assert_eq!(assistant_text(&history), "latest");
    }
}
