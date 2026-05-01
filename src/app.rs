use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::backend::Backend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::widgets::{ListState, Paragraph};
use ratatui::Terminal;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::claude::client::{ChatMessage, ClaudeClient, Role, StreamEvent};
use crate::claude::SYSTEM_PROMPT;
use crate::data::model::{Country, Dataset, DayMix};
use crate::ui::chart::{legend_line, ChartView};
use crate::ui::chat::{ChatTurn, ChatView};
use crate::ui::countries::CountriesView;
use crate::ui::{split_main, Pane};

pub const WINDOW_OPTIONS: &[usize] = &[7, 30, 90, 180];
const DEFAULT_WINDOW_IDX: usize = 1;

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
    pub window_idx: usize,
    pub compare: BTreeSet<String>,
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
            window_idx: DEFAULT_WINDOW_IDX,
            compare: BTreeSet::new(),
        }
    }

    pub fn window_days(&self) -> usize {
        WINDOW_OPTIONS[self.window_idx]
    }

    pub fn cycle_window_smaller(&mut self) {
        if self.window_idx == 0 {
            self.window_idx = WINDOW_OPTIONS.len() - 1;
        } else {
            self.window_idx -= 1;
        }
        self.status = format!("window: {}d", self.window_days());
    }

    pub fn cycle_window_larger(&mut self) {
        self.window_idx = (self.window_idx + 1) % WINDOW_OPTIONS.len();
        self.status = format!("window: {}d", self.window_days());
    }

    pub fn toggle_compare(&mut self) {
        let Some(c) = self.selected_country().cloned() else {
            return;
        };
        if self.compare.remove(&c.code) {
            self.status = format!("compare: removed {} ({} total)", c.code, self.compare.len());
        } else {
            self.compare.insert(c.code.clone());
            self.status = format!("compare: added {} ({} total)", c.code, self.compare.len());
        }
    }

    pub fn export_csv(&mut self) {
        let Some(country) = self.selected_country().cloned() else {
            self.status = "export: no country selected".into();
            return;
        };
        let days = self.dataset.last_n_days(&country.code, self.window_days());
        if days.is_empty() {
            self.status = format!("export: no data for {}", country.code);
            return;
        }
        let last = days.last().map(|d| d.date).unwrap();
        let path = csv_export_path(&country.code, last);
        match write_days_csv(&path, &days) {
            Ok(()) => self.status = format!("export: wrote {}", path.display()),
            Err(e) => self.status = format!("export failed: {e}"),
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
        if matches!(key.code, KeyCode::Char('c')) && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Tab => self.cycle_focus(),
            KeyCode::Up | KeyCode::Char('k') => self.select_prev(),
            KeyCode::Down | KeyCode::Char('j') => self.select_next(),
            KeyCode::Char('[') => self.cycle_window_smaller(),
            KeyCode::Char(']') => self.cycle_window_larger(),
            KeyCode::Char(' ') => self.toggle_compare(),
            KeyCode::Char('e') => self.export_csv(),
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

            let window = self.window_days();
            let selected = self.selected_country();
            let (name, days): (&str, Vec<_>) = if let Some(c) = selected {
                let d = self.dataset.last_n_days(&c.code, window);
                (c.name.as_str(), d)
            } else {
                ("—", Vec::new())
            };
            let compare: Vec<(String, Vec<DayMix>)> = self
                .compare
                .iter()
                .map(|code| (code.clone(), self.dataset.last_n_days(code, window)))
                .filter(|(_, d)| !d.is_empty())
                .collect();
            let chart = ChartView {
                country_name: name,
                days: &days,
                compare: &compare,
                window_days: window,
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
                    "{}     tab · ↑↓ country · [/] window · space cmp · e export · i ask · q quit",
                    legend_line()
                )
            } else {
                format!("{}     {}", legend_line(), self.status)
            };
            let footer = Paragraph::new(footer_text).style(Style::default().fg(Color::DarkGray));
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

fn csv_export_path(country_code: &str, last_date: chrono::NaiveDate) -> PathBuf {
    let filename = format!("rgrid-{country_code}-{last_date}.csv");
    let dir = directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(std::path::Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    dir.join(filename)
}

fn write_days_csv(path: &std::path::Path, days: &[DayMix]) -> Result<()> {
    let mut w = csv::Writer::from_path(path)?;
    w.write_record([
        "date", "solar", "wind", "hydro", "nuclear", "gas", "coal", "total",
    ])?;
    for d in days {
        w.write_record([
            d.date.to_string(),
            format!("{:.3}", d.solar),
            format!("{:.3}", d.wind),
            format!("{:.3}", d.hydro),
            format!("{:.3}", d.nuclear),
            format!("{:.3}", d.gas),
            format!("{:.3}", d.coal),
            format!("{:.3}", d.total()),
        ])?;
    }
    w.flush()?;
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
    fn window_cycles_through_options() {
        let mut app = make_app();
        let start_idx = app.window_idx;
        let start = app.window_days();
        assert_eq!(start, WINDOW_OPTIONS[DEFAULT_WINDOW_IDX]);
        app.cycle_window_larger();
        assert_ne!(app.window_idx, start_idx);
        // Cycle exactly len() steps total returns to start.
        for _ in 0..WINDOW_OPTIONS.len() - 1 {
            app.cycle_window_larger();
        }
        assert_eq!(app.window_idx, start_idx);
    }

    #[test]
    fn window_smaller_wraps() {
        let mut app = make_app();
        app.window_idx = 0;
        app.cycle_window_smaller();
        assert_eq!(app.window_idx, WINDOW_OPTIONS.len() - 1);
    }

    #[test]
    fn space_toggles_compare_for_selected() {
        let mut app = make_app();
        let code = app.selected_country().unwrap().code.clone();
        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(app.compare.contains(&code));
        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert!(!app.compare.contains(&code));
    }

    #[test]
    fn bracket_keys_change_window() {
        let mut app = make_app();
        let original = app.window_idx;
        app.handle_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE));
        assert_ne!(app.window_idx, original);
        app.handle_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
        assert_eq!(app.window_idx, original);
    }

    #[test]
    fn export_with_no_data_sets_status() {
        let mut app = make_app();
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert!(app.status.contains("export"));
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
