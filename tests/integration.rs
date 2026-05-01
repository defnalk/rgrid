use rgrid::claude::tools::{query_grid, QueryGridArgs};
use rgrid::data::cache::CacheDir;
use rgrid::data::model::{DayMix, Dataset};
use rgrid::data::opsd::parse_singleindex;
use std::io::Write;

fn fixture_csv() -> tempfile::NamedTempFile {
    let csv = "utc_timestamp,DE_solar_generation_actual,DE_wind_onshore_generation_actual,FR_nuclear_generation_actual,DE_lignite_generation_actual,DE_hydro_run_of_river_and_poundage_generation_actual\n\
               2020-09-01T00:00:00Z,0,2000,40000,5000,500\n\
               2020-09-01T01:00:00Z,0,2100,40100,4900,510\n\
               2020-09-02T00:00:00Z,100,1800,41000,5200,520\n\
               2020-09-02T01:00:00Z,300,1700,41200,5100,530\n\
               2020-09-03T00:00:00Z,400,2500,40500,5000,540\n\
               2020-09-03T01:00:00Z,500,2600,40700,5100,545\n";
    let mut f = tempfile::NamedTempFile::new().unwrap();
    f.write_all(csv.as_bytes()).unwrap();
    f
}

#[test]
fn end_to_end_parse_then_query() {
    let f = fixture_csv();
    let ds = parse_singleindex(f.path(), "fixture").unwrap();
    assert!(ds.series.contains_key("DE"));
    assert!(ds.series.contains_key("FR"));
    let de = ds.series.get("DE").unwrap();
    assert_eq!(de.len(), 3);
    assert!((de[0].wind - 4100.0).abs() < f64::EPSILON);
    assert!((de[2].solar - 900.0).abs() < f64::EPSILON);

    let v = query_grid(
        &ds,
        &QueryGridArgs {
            country: "DE".into(),
            metric: "solar".into(),
            since: "2020-09-02".into(),
        },
    );
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!((rows[0]["mwh"].as_f64().unwrap() - 400.0).abs() < f64::EPSILON);
}

#[test]
fn cache_roundtrip_preserves_series() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = CacheDir::at(tmp.path()).unwrap();
    let f = fixture_csv();
    let ds = parse_singleindex(f.path(), "fixture").unwrap();
    cache.save_dataset(&ds).unwrap();
    let loaded = cache.load_dataset().unwrap().unwrap();
    assert_eq!(loaded.series.len(), ds.series.len());
    let de_orig = ds.series.get("DE").unwrap();
    let de_load = loaded.series.get("DE").unwrap();
    assert_eq!(de_orig.len(), de_load.len());
    for (a, b) in de_orig.iter().zip(de_load.iter()) {
        assert_eq!(a.date, b.date);
        assert!((a.solar - b.solar).abs() < f64::EPSILON);
    }
}

#[test]
fn dataset_last_n_returns_clamped_window() {
    let mut ds = Dataset::default();
    ds.series.insert(
        "DE".into(),
        (0..10)
            .map(|i| DayMix {
                date: chrono::NaiveDate::from_ymd_opt(2020, 1, i + 1).unwrap(),
                solar: f64::from(i),
                ..DayMix::default()
            })
            .collect(),
    );
    let last3 = ds.last_n_days("DE", 3);
    assert_eq!(last3.len(), 3);
    assert!((last3[0].solar - 7.0).abs() < f64::EPSILON);
    assert!((last3[2].solar - 9.0).abs() < f64::EPSILON);
}
