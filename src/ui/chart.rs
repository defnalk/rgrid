use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Points};
use ratatui::widgets::{Block, Borders};
use ratatui::Frame;

use crate::data::model::{DayMix, Metric};

pub struct ChartView<'a> {
    pub country_name: &'a str,
    pub days: &'a [DayMix],
    pub focused: bool,
}

impl<'a> ChartView<'a> {
    pub fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let border_style = if self.focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let title = if self.days.is_empty() {
            format!(" {} — no data — run `rgrid sync` ", self.country_name)
        } else {
            let first = self.days.first().map(|d| d.date).unwrap();
            let last = self.days.last().map(|d| d.date).unwrap();
            format!(
                " {} — generation mix MWh — {} → {} ",
                self.country_name, first, last
            )
        };
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(border_style);

        if self.days.is_empty() {
            frame.render_widget(block, area);
            return;
        }

        let n = self.days.len() as f64;
        let max_total = self
            .days
            .iter()
            .map(DayMix::total)
            .fold(0.0_f64, f64::max)
            .max(1.0);

        let bands: Vec<(Metric, Color)> = vec![
            (Metric::Coal, Color::Rgb(80, 80, 80)),
            (Metric::Gas, Color::Rgb(200, 100, 50)),
            (Metric::Nuclear, Color::Rgb(180, 60, 200)),
            (Metric::Hydro, Color::Rgb(50, 130, 220)),
            (Metric::Wind, Color::Rgb(120, 200, 255)),
            (Metric::Solar, Color::Rgb(255, 210, 60)),
        ];

        let days = self.days.to_vec();
        let canvas = Canvas::default()
            .block(block)
            .marker(Marker::Braille)
            .x_bounds([0.0, (n - 1.0).max(1.0)])
            .y_bounds([0.0, max_total])
            .paint(move |ctx| {
                for (band_idx, (metric, color)) in bands.iter().enumerate() {
                    let mut points: Vec<(f64, f64)> = Vec::new();
                    for (i, day) in days.iter().enumerate() {
                        let mut bottom = 0.0_f64;
                        for (lower, _) in &bands[..band_idx] {
                            bottom += day.metric(*lower);
                        }
                        let top = bottom + day.metric(*metric);
                        let x = i as f64;
                        let steps = 24usize;
                        for s in 0..steps {
                            let t = s as f64 / steps as f64;
                            let y = bottom + (top - bottom) * t;
                            points.push((x, y));
                            if i + 1 < days.len() {
                                points.push((x + 0.5, y));
                            }
                        }
                    }
                    ctx.draw(&Points {
                        coords: &points,
                        color: *color,
                    });
                }
            });
        frame.render_widget(canvas, area);
    }
}

pub fn legend_line() -> &'static str {
    "■ solar  ■ wind  ■ hydro  ■ nuclear  ■ gas  ■ coal"
}

pub fn band_color(metric: Metric) -> Color {
    match metric {
        Metric::Solar => Color::Rgb(255, 210, 60),
        Metric::Wind => Color::Rgb(120, 200, 255),
        Metric::Hydro => Color::Rgb(50, 130, 220),
        Metric::Nuclear => Color::Rgb(180, 60, 200),
        Metric::Gas => Color::Rgb(200, 100, 50),
        Metric::Coal => Color::Rgb(80, 80, 80),
    }
}

pub fn area_at(days: &[DayMix], rect: Rect) -> Rect {
    Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width.min(days.len() as u16 * 2 + 2),
        height: rect.height,
    }
}
