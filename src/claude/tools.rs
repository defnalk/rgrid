use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::data::model::{Dataset, Metric};

#[derive(Debug, Clone, Serialize)]
pub struct ToolSchema {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

pub fn query_grid_schema() -> ToolSchema {
    ToolSchema {
        name: "query_grid",
        description: "Return daily generation in MWh for one country and metric since the given \
                      ISO date. Metrics are: solar, wind, nuclear, gas, coal, hydro, total. \
                      Country codes are ISO-3166 alpha-2 (DE, FR, ES, ...). Returns up to 365 \
                      days. Use this for any data question.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "country": {"type": "string", "description": "ISO-3166 alpha-2 code, e.g. DE"},
                "metric":  {"type": "string", "enum": ["solar","wind","nuclear","gas","coal","hydro","total"]},
                "since":   {"type": "string", "description": "ISO date, e.g. 2020-09-01"}
            },
            "required": ["country","metric","since"]
        }),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueryGridArgs {
    pub country: String,
    pub metric: String,
    pub since: String,
}

pub fn query_grid(ds: &Dataset, args: &QueryGridArgs) -> Value {
    let country = args.country.to_ascii_uppercase();
    let since = NaiveDate::parse_from_str(&args.since, "%Y-%m-%d");
    let Ok(since) = since else {
        return json!({
            "error": format!("could not parse 'since' as YYYY-MM-DD: {}", args.since),
        });
    };

    let metric_norm = args.metric.trim().to_ascii_lowercase();
    let rows = ds.since(&country, since);
    if rows.is_empty() {
        return json!({
            "country": country,
            "metric": metric_norm,
            "since": since.to_string(),
            "rows": [],
            "note": "no data for this country/date range",
        });
    }
    if metric_norm == "total" {
        let series: Vec<_> = rows
            .iter()
            .map(|d| json!({"date": d.date.to_string(), "mwh": d.total()}))
            .collect();
        return json!({
            "country": country,
            "metric": "total",
            "since": since.to_string(),
            "unit": "MWh",
            "rows": series,
        });
    }

    let metric: Metric = match metric_norm.parse() {
        Ok(m) => m,
        Err(_) => {
            return json!({
                "error": format!("unknown metric '{}': use solar|wind|nuclear|gas|coal|hydro|total", args.metric),
            });
        }
    };

    let series: Vec<_> = rows
        .iter()
        .map(|d| json!({"date": d.date.to_string(), "mwh": d.metric(metric)}))
        .collect();
    json!({
        "country": country,
        "metric": metric_norm,
        "since": since.to_string(),
        "unit": "MWh",
        "rows": series,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::DayMix;
    use std::collections::BTreeMap;

    fn fixture() -> Dataset {
        let mut ds = Dataset {
            source: "test".into(),
            fetched_at: chrono::Utc::now(),
            series: BTreeMap::new(),
        };
        ds.series.insert(
            "DE".into(),
            vec![
                DayMix {
                    date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
                    solar: 10.0,
                    wind: 100.0,
                    ..DayMix::default()
                },
                DayMix {
                    date: NaiveDate::from_ymd_opt(2020, 1, 2).unwrap(),
                    solar: 20.0,
                    wind: 200.0,
                    ..DayMix::default()
                },
            ],
        );
        ds
    }

    #[test]
    fn returns_solar_series() {
        let ds = fixture();
        let v = query_grid(
            &ds,
            &QueryGridArgs {
                country: "de".into(),
                metric: "solar".into(),
                since: "2020-01-01".into(),
            },
        );
        assert_eq!(v["country"], "DE");
        assert_eq!(v["rows"].as_array().unwrap().len(), 2);
        assert!((v["rows"][0]["mwh"].as_f64().unwrap() - 10.0).abs() < f64::EPSILON);
    }

    #[test]
    fn total_sums_metrics() {
        let ds = fixture();
        let v = query_grid(
            &ds,
            &QueryGridArgs {
                country: "DE".into(),
                metric: "total".into(),
                since: "2020-01-02".into(),
            },
        );
        assert!((v["rows"][0]["mwh"].as_f64().unwrap() - 220.0).abs() < f64::EPSILON);
    }

    #[test]
    fn unknown_metric_errors() {
        let ds = fixture();
        let v = query_grid(
            &ds,
            &QueryGridArgs {
                country: "DE".into(),
                metric: "unobtainium".into(),
                since: "2020-01-01".into(),
            },
        );
        assert!(v["error"].is_string());
    }

    #[test]
    fn bad_date_errors() {
        let ds = fixture();
        let v = query_grid(
            &ds,
            &QueryGridArgs {
                country: "DE".into(),
                metric: "solar".into(),
                since: "yesterday".into(),
            },
        );
        assert!(v["error"].is_string());
    }

    #[test]
    fn missing_country_returns_empty_rows() {
        let ds = fixture();
        let v = query_grid(
            &ds,
            &QueryGridArgs {
                country: "ZZ".into(),
                metric: "solar".into(),
                since: "2020-01-01".into(),
            },
        );
        assert!(v["rows"].as_array().unwrap().is_empty());
    }
}
