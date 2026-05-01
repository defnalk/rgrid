use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Points};
use ratatui::widgets::{Block, Borders};
use ratatui::Frame;

use crate::data::model::{renewables_share_pct, DayMix, Metric};

pub struct ChartView<'a> {
    pub country_name: &'a str,
    pub days: &'a [DayMix],
    pub compare: &'a [(String, Vec<DayMix>)],
    pub window_days: usize,
    pub focused: bool,
}

impl<'a> ChartView<'a> {
    pub fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let border_style = if self.focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        if self.compare.len() >= 2 {
            self.render_compare(frame, area, border_style);
        } else {
            self.render_stacked(frame, area, border_style);
        }
    }

    fn render_stacked(&self, frame: &mut Frame<'_>, area: Rect, border_style: Style) {
        let title = if self.days.is_empty() {
            format!(" {} — no data — run `rgrid sync` ", self.country_name)
        } else {
            let first = self.days.first().map(|d| d.date).unwrap();
            let last = self.days.last().map(|d| d.date).unwrap();
            let pct = renewables_share_pct(self.days);
            format!(
                " {} — generation mix MWh — {} → {} — {}d window — renewables {:.0}% ",
                self.country_name, first, last, self.window_days, pct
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

    fn render_compare(&self, frame: &mut Frame<'_>, area: Rect, border_style: Style) {
        let labels: Vec<&str> = self.compare.iter().map(|(c, _)| c.as_str()).collect();
        let title = format!(
            " compare totals MWh — {} — {}d window ",
            labels.join(" · "),
            self.window_days
        );
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(border_style);

        let max_x = self.compare.iter().map(|(_, d)| d.len()).max().unwrap_or(0);
        if max_x == 0 {
            frame.render_widget(block, area);
            return;
        }
        let max_total = self
            .compare
            .iter()
            .flat_map(|(_, d)| d.iter().map(DayMix::total))
            .fold(0.0_f64, f64::max)
            .max(1.0);

        let series: Vec<(String, Vec<DayMix>)> = self.compare.to_vec();
        let canvas = Canvas::default()
            .block(block)
            .marker(Marker::Braille)
            .x_bounds([0.0, (max_x as f64 - 1.0).max(1.0)])
            .y_bounds([0.0, max_total])
            .paint(move |ctx| {
                for (idx, (_, days)) in series.iter().enumerate() {
                    let color = compare_color(idx);
                    let mut points: Vec<(f64, f64)> = Vec::new();
                    for (i, day) in days.iter().enumerate() {
                        let y = day.total();
                        let x = i as f64;
                        points.push((x, y));
                        if i + 1 < days.len() {
                            let next_y = days[i + 1].total();
                            let steps = 24usize;
                            for s in 1..steps {
                                let t = s as f64 / steps as f64;
                                points.push((x + t, y + (next_y - y) * t));
                            }
                        }
                    }
                    ctx.draw(&Points {
                        coords: &points,
                        color,
                    });
                }
            });
        frame.render_widget(canvas, area);
    }
}

pub fn compare_color(idx: usize) -> Color {
    const PALETTE: &[Color] = &[
        Color::Rgb(120, 200, 255),
        Color::Rgb(255, 210, 60),
        Color::Rgb(180, 60, 200),
        Color::Rgb(50, 220, 130),
        Color::Rgb(200, 100, 50),
        Color::Rgb(50, 130, 220),
        Color::Rgb(255, 120, 180),
        Color::Rgb(160, 160, 160),
    ];
    PALETTE[idx % PALETTE.len()]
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
