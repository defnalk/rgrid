use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use std::collections::BTreeMap;
use std::path::Path;

use super::cache::CacheDir;
use super::model::{Dataset, DayMix, Metric};

#[derive(Debug, Clone)]
pub struct OpsdSource {
    pub url: String,
}

impl Default for OpsdSource {
    fn default() -> Self {
        Self {
            url: Self::DEFAULT_URL.into(),
        }
    }
}

impl OpsdSource {
    pub const DEFAULT_URL: &'static str =
        "https://data.open-power-system-data.org/time_series/2020-10-06/time_series_60min_singleindex.csv";

    pub fn from_url(url: impl Into<String>) -> Self {
        Self { url: url.into() }
    }

    pub async fn fetch(&self, cache: &CacheDir) -> Result<Dataset> {
        let raw = cache.raw_path("opsd_60min_singleindex.csv");
        if !raw.exists() {
            tracing::info!(url = %self.url, "downloading OPSD CSV");
            let resp = reqwest::get(&self.url)
                .await
                .with_context(|| format!("requesting {}", self.url))?;
            let resp = resp.error_for_status().context("OPSD HTTP error")?;
            let bytes = resp.bytes().await.context("reading OPSD body")?;
            std::fs::write(&raw, &bytes)
                .with_context(|| format!("writing {}", raw.display()))?;
        }
        parse_singleindex(&raw, &self.url)
    }
}

pub fn parse_singleindex(path: &Path, source: &str) -> Result<Dataset> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_path(path)
        .with_context(|| format!("opening CSV {}", path.display()))?;
    let headers = rdr.headers().context("reading headers")?.clone();
    let ts_idx = headers
        .iter()
        .position(|h| h == "utc_timestamp")
        .ok_or_else(|| anyhow!("missing column utc_timestamp"))?;

    let mut col_map: Vec<(usize, String, Metric)> = Vec::new();
    for (i, h) in headers.iter().enumerate() {
        if let Some((c, m)) = parse_column_name(h) {
            col_map.push((i, c, m));
        }
    }

    let mut bucket: BTreeMap<(String, NaiveDate), DayMix> = BTreeMap::new();
    for record in rdr.records() {
        let rec = record.context("reading CSV record")?;
        let ts = rec.get(ts_idx).unwrap_or("");
        let Some(date) = parse_utc_date(ts) else {
            continue;
        };
        for (idx, country, metric) in &col_map {
            let Some(v_str) = rec.get(*idx) else { continue };
            if v_str.is_empty() {
                continue;
            }
            let Ok(v) = v_str.parse::<f64>() else {
                continue;
            };
            let entry = bucket
                .entry((country.clone(), date))
                .or_insert_with(|| DayMix {
                    date,
                    ..DayMix::default()
                });
            *entry.metric_mut(*metric) += v;
        }
    }

    let mut ds = Dataset {
        source: source.to_owned(),
        fetched_at: Utc::now(),
        series: BTreeMap::new(),
    };
    for ((country, _), mix) in bucket {
        ds.series.entry(country).or_default().push(mix);
    }
    for v in ds.series.values_mut() {
        v.sort_by_key(|d| d.date);
    }
    Ok(ds)
}

fn parse_utc_date(ts: &str) -> Option<NaiveDate> {
    if ts.is_empty() {
        return None;
    }
    if let Ok(dt) = ts.parse::<DateTime<Utc>>() {
        return Some(dt.date_naive());
    }
    if let Ok(d) = NaiveDate::parse_from_str(ts, "%Y-%m-%d") {
        return Some(d);
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%SZ") {
        return Some(dt.date());
    }
    None
}

fn parse_column_name(h: &str) -> Option<(String, Metric)> {
    let suffix = "_generation_actual";
    let stem = h.strip_suffix(suffix)?;
    let (country, rest) = stem.split_once('_')?;
    if country.len() != 2 {
        return None;
    }
    let metric = match rest {
        "solar" | "solar_pv" => Metric::Solar,
        "wind" | "wind_onshore" | "wind_offshore" | "wind_onshore_and_offshore" => Metric::Wind,
        "nuclear" => Metric::Nuclear,
        "gas" | "natural_gas" | "fossil_gas" => Metric::Gas,
        "hard_coal" | "lignite" | "coal" | "fossil_hard_coal" | "fossil_brown_coal_lignite" => {
            Metric::Coal
        }
        s if s.starts_with("hydro") => Metric::Hydro,
        _ => return None,
    };
    Some((country.to_ascii_uppercase(), metric))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_fixture(content: &str) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(content.as_bytes()).unwrap();
        f
    }

    #[test]
    fn parses_minimal_csv() {
        let csv = "utc_timestamp,DE_solar_generation_actual,DE_wind_onshore_generation_actual,FR_nuclear_generation_actual\n\
                   2020-01-01T00:00:00Z,100,500,40000\n\
                   2020-01-01T01:00:00Z,0,600,40500\n\
                   2020-01-02T00:00:00Z,200,700,41000\n";
        let f = write_fixture(csv);
        let ds = parse_singleindex(f.path(), "test").unwrap();
        assert!(ds.series.contains_key("DE"));
        assert!(ds.series.contains_key("FR"));
        let de = &ds.series["DE"];
        assert_eq!(de.len(), 2);
        assert!((de[0].solar - 100.0).abs() < f64::EPSILON);
        assert!((de[0].wind - 1100.0).abs() < f64::EPSILON);
        assert!((de[1].solar - 200.0).abs() < f64::EPSILON);
        let fr = &ds.series["FR"];
        assert!((fr[0].nuclear - 80500.0).abs() < f64::EPSILON);
    }

    #[test]
    fn skips_unknown_columns() {
        let csv = "utc_timestamp,DE_load_actual,DE_solar_generation_actual\n\
                   2020-01-01T00:00:00Z,40000,100\n";
        let f = write_fixture(csv);
        let ds = parse_singleindex(f.path(), "test").unwrap();
        assert_eq!(ds.series["DE"][0].solar, 100.0);
    }

    #[test]
    fn handles_empty_cells() {
        let csv = "utc_timestamp,DE_solar_generation_actual\n\
                   2020-01-01T00:00:00Z,\n\
                   2020-01-01T01:00:00Z,42\n";
        let f = write_fixture(csv);
        let ds = parse_singleindex(f.path(), "test").unwrap();
        assert!((ds.series["DE"][0].solar - 42.0).abs() < f64::EPSILON);
    }

    #[test]
    fn maps_coal_variants_together() {
        let csv = "utc_timestamp,DE_hard_coal_generation_actual,DE_lignite_generation_actual\n\
                   2020-01-01T00:00:00Z,1000,2000\n";
        let f = write_fixture(csv);
        let ds = parse_singleindex(f.path(), "test").unwrap();
        assert!((ds.series["DE"][0].coal - 3000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn parses_hydro_variants() {
        assert_eq!(
            parse_column_name("DE_hydro_run_of_river_and_poundage_generation_actual"),
            Some(("DE".into(), Metric::Hydro))
        );
        assert_eq!(
            parse_column_name("AT_hydro_water_reservoir_generation_actual"),
            Some(("AT".into(), Metric::Hydro))
        );
    }

    #[test]
    fn rejects_non_two_letter_country() {
        assert!(parse_column_name("DEU_solar_generation_actual").is_none());
        assert!(parse_column_name("solar_generation_actual").is_none());
    }
}
