use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Metric {
    Solar,
    Wind,
    Nuclear,
    Gas,
    Coal,
    Hydro,
}

impl Metric {
    pub const ALL: [Self; 6] = [
        Self::Solar,
        Self::Wind,
        Self::Nuclear,
        Self::Gas,
        Self::Coal,
        Self::Hydro,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Solar => "solar",
            Self::Wind => "wind",
            Self::Nuclear => "nuclear",
            Self::Gas => "gas",
            Self::Coal => "coal",
            Self::Hydro => "hydro",
        }
    }
}

impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl FromStr for Metric {
    type Err = ParseMetricError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "solar" | "pv" => Ok(Self::Solar),
            "wind" => Ok(Self::Wind),
            "nuclear" => Ok(Self::Nuclear),
            "gas" | "natural_gas" => Ok(Self::Gas),
            "coal" | "lignite" | "hard_coal" => Ok(Self::Coal),
            "hydro" => Ok(Self::Hydro),
            other => Err(ParseMetricError(other.to_owned())),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unknown metric: {0}")]
pub struct ParseMetricError(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Country {
    pub code: String,
    pub name: String,
}

impl Country {
    pub fn new(code: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            name: name.into(),
        }
    }
}

pub fn default_countries() -> Vec<Country> {
    [
        ("DE", "Germany"),
        ("FR", "France"),
        ("ES", "Spain"),
        ("IT", "Italy"),
        ("GB", "United Kingdom"),
        ("PL", "Poland"),
        ("NL", "Netherlands"),
        ("BE", "Belgium"),
        ("AT", "Austria"),
        ("PT", "Portugal"),
        ("DK", "Denmark"),
        ("SE", "Sweden"),
        ("NO", "Norway"),
        ("FI", "Finland"),
        ("IE", "Ireland"),
        ("CZ", "Czechia"),
        ("HU", "Hungary"),
        ("RO", "Romania"),
        ("GR", "Greece"),
        ("CH", "Switzerland"),
    ]
    .iter()
    .map(|(c, n)| Country::new(*c, *n))
    .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DayMix {
    pub date: NaiveDate,
    pub solar: f64,
    pub wind: f64,
    pub nuclear: f64,
    pub gas: f64,
    pub coal: f64,
    pub hydro: f64,
}

impl DayMix {
    pub fn metric(&self, m: Metric) -> f64 {
        match m {
            Metric::Solar => self.solar,
            Metric::Wind => self.wind,
            Metric::Nuclear => self.nuclear,
            Metric::Gas => self.gas,
            Metric::Coal => self.coal,
            Metric::Hydro => self.hydro,
        }
    }

    pub fn metric_mut(&mut self, m: Metric) -> &mut f64 {
        match m {
            Metric::Solar => &mut self.solar,
            Metric::Wind => &mut self.wind,
            Metric::Nuclear => &mut self.nuclear,
            Metric::Gas => &mut self.gas,
            Metric::Coal => &mut self.coal,
            Metric::Hydro => &mut self.hydro,
        }
    }

    pub fn total(&self) -> f64 {
        Metric::ALL.iter().map(|m| self.metric(*m)).sum()
    }

    pub fn renewables(&self) -> f64 {
        self.solar + self.wind + self.hydro
    }
}

pub fn renewables_share_pct(days: &[DayMix]) -> f64 {
    let (renew, total) = days.iter().fold((0.0_f64, 0.0_f64), |(r, t), d| {
        (r + d.renewables(), t + d.total())
    });
    if total > 0.0 {
        100.0 * renew / total
    } else {
        0.0
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Dataset {
    pub source: String,
    pub fetched_at: chrono::DateTime<chrono::Utc>,
    pub series: std::collections::BTreeMap<String, Vec<DayMix>>,
}

impl Dataset {
    pub fn for_country(&self, code: &str) -> Option<&[DayMix]> {
        self.series.get(code).map(Vec::as_slice)
    }

    pub fn last_n_days(&self, code: &str, n: usize) -> Vec<DayMix> {
        self.for_country(code)
            .map(|s| {
                let len = s.len();
                let start = len.saturating_sub(n);
                s[start..].to_vec()
            })
            .unwrap_or_default()
    }

    pub fn since(&self, code: &str, since: NaiveDate) -> Vec<DayMix> {
        self.for_country(code)
            .map(|s| s.iter().filter(|d| d.date >= since).cloned().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_roundtrip() {
        for m in Metric::ALL {
            assert_eq!(m.key().parse::<Metric>().unwrap(), m);
        }
    }

    #[test]
    fn metric_aliases() {
        assert_eq!("PV".parse::<Metric>().unwrap(), Metric::Solar);
        assert_eq!("hard_coal".parse::<Metric>().unwrap(), Metric::Coal);
    }

    #[test]
    fn metric_unknown_errors() {
        assert!("plutonium".parse::<Metric>().is_err());
    }

    #[test]
    fn day_mix_total_sums_metrics() {
        let mut d = DayMix::default();
        *d.metric_mut(Metric::Solar) = 10.0;
        *d.metric_mut(Metric::Wind) = 20.0;
        assert!((d.total() - 30.0).abs() < f64::EPSILON);
    }

    #[test]
    fn renewables_share_handles_empty_and_zero() {
        assert_eq!(renewables_share_pct(&[]), 0.0);
        let zero = vec![DayMix::default()];
        assert_eq!(renewables_share_pct(&zero), 0.0);
    }

    #[test]
    fn renewables_share_matches_hand_calc() {
        let mut d = DayMix::default();
        *d.metric_mut(Metric::Solar) = 10.0;
        *d.metric_mut(Metric::Wind) = 30.0;
        *d.metric_mut(Metric::Hydro) = 10.0;
        *d.metric_mut(Metric::Gas) = 50.0;
        // 50/100 = 50%
        let pct = renewables_share_pct(&[d]);
        assert!((pct - 50.0).abs() < f64::EPSILON, "got {pct}");
    }

    #[test]
    fn last_n_days_clamps() {
        let mut ds = Dataset::default();
        let series = (0..5)
            .map(|i| DayMix {
                date: NaiveDate::from_ymd_opt(2024, 1, i + 1).unwrap(),
                ..DayMix::default()
            })
            .collect();
        ds.series.insert("DE".into(), series);
        assert_eq!(ds.last_n_days("DE", 100).len(), 5);
        assert_eq!(ds.last_n_days("DE", 2).len(), 2);
        assert!(ds.last_n_days("XX", 5).is_empty());
    }
}
