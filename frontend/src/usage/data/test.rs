use super::*;
use time::macros::date;

fn sample_data(entries: &[(time::Date, i64)]) -> UsageData {
    let map = entries
        .iter()
        .map(|(d, count)| (d.to_julian_day(), BTreeMap::from([(None, *count)])))
        .collect();
    UsageData { data: map }
}

#[test]
fn daily_series_marks_only_today_as_partial_and_computes_cumulative() {
    let d1 = date!(2026 - 11 - 27);
    let d2 = date!(2026 - 11 - 28);
    let d3 = date!(2026 - 11 - 29);
    let data = sample_data(&[(d1, 10), (d2, 20), (d3, 5)]);

    let series = build_usage_series(&data, TimeRange::Week, BinSize::Daily, d3);
    assert_eq!(series.points.len(), 3);
    assert_eq!(series.points[0].count, 10);
    assert_eq!(series.points[0].cumulative, 10);
    assert!(!series.points[0].is_partial);

    assert_eq!(series.points[1].count, 20);
    assert_eq!(series.points[1].cumulative, 30);
    assert!(!series.points[1].is_partial);

    assert_eq!(series.points[2].count, 5);
    assert_eq!(series.points[2].cumulative, 35);
    assert!(series.points[2].is_partial);
    assert_eq!(series.points[2].moving_avg, None);

    assert_eq!(series.summary.total_in_range, 35);
    assert_eq!(series.summary.all_time_total, 35);
    assert_eq!(series.summary.peak_count, 20);
}

#[test]
fn weekly_series_aligns_bins_to_monday_and_keeps_cumulative() {
    // 2026-11-16 is Monday, 2026-11-23 is Monday, 2026-11-29 is Sunday.
    let data = sample_data(&[
        (date!(2026 - 11 - 18), 40),
        (date!(2026 - 11 - 24), 60),
        (date!(2026 - 11 - 29), 15),
    ]);
    let series = build_usage_series(
        &data,
        TimeRange::All,
        BinSize::Weekly,
        date!(2026 - 11 - 29),
    );
    assert_eq!(series.points.len(), 2);
    assert_eq!(series.points[0].start_date, date!(2026 - 11 - 18));
    assert_eq!(series.points[0].end_date, date!(2026 - 11 - 23));
    assert_eq!(series.points[0].count, 40);
    assert!(!series.points[0].is_partial);

    assert_eq!(series.points[1].start_date, date!(2026 - 11 - 23));
    assert_eq!(series.points[1].end_date, date!(2026 - 11 - 30));
    assert_eq!(series.points[1].count, 75);
    assert!(series.points[1].is_partial);
    assert_eq!(series.points[1].cumulative, 115);
}

#[test]
fn delta_pct_compares_against_preceding_equal_window() {
    let mut entries = Vec::new();
    let start = date!(2026 - 11 - 16);
    for i in 0..7 {
        entries.push((start + time::Duration::days(i), 10));
    }
    for i in 7..14 {
        entries.push((start + time::Duration::days(i), 15));
    }
    let data = sample_data(&entries);
    let series = build_usage_series(
        &data,
        TimeRange::Week,
        BinSize::Daily,
        date!(2026 - 11 - 29),
    );
    let delta = series.summary.delta_pct.unwrap();
    assert!((delta - 50.0).abs() < 1e-6);
}

#[test]
fn nice_ticks_produce_clean_intervals() {
    let (top, ticks) = nice_y_ticks(0);
    assert_eq!(top, 4);
    assert_eq!(ticks, vec![0, 1, 2, 3, 4]);

    let (top, ticks) = nice_y_ticks(87);
    assert_eq!(top, 100);
    assert_eq!(ticks, vec![0, 25, 50, 75, 100]);

    let (top, ticks) = nice_y_ticks(9);
    assert_eq!(top, 10);
    assert_eq!(ticks, vec![0, 5, 10]);
}

#[test]
fn formatting_helpers_handle_commas_compact_and_ranges() {
    assert_eq!(format_int(0), "0");
    assert_eq!(format_int(1234567), "1,234,567");
    assert_eq!(format_compact_int(950), "950");
    assert_eq!(format_compact_int(1500), "1.5k");
    assert_eq!(format_compact_int(12000), "12k");
    assert_eq!(
        format_bin_range(date!(2026 - 11 - 23), date!(2026 - 11 - 30)),
        "Nov 23–29, 2026"
    );
    assert_eq!(
        format_bin_range(date!(2026 - 11 - 29), date!(2026 - 11 - 30)),
        "Nov 29, 2026"
    );
}

#[test]
fn country_breakdown_sums_totals_and_roundtrips_postcard() {
    let fr = CountryCode::parse("FR").unwrap();
    let us = CountryCode::parse("US").unwrap();
    let d1 = date!(2026 - 11 - 28);
    let d2 = date!(2026 - 11 - 29);

    let raw: UsageByDay = BTreeMap::from([
        (
            d1.to_julian_day(),
            BTreeMap::from([(None, 2), (Some(fr), 5)]),
        ),
        (d2.to_julian_day(), BTreeMap::from([(Some(us), 3)])),
    ]);

    let bytes = postcard::to_stdvec(&raw).unwrap();
    let decoded: UsageByDay = postcard::from_bytes(&bytes).unwrap();
    let data = UsageData::from(decoded);

    assert_eq!(data.get_first_date(), Some(d1));
    assert_eq!(data.get_last_date(), Some(d2));
    assert_eq!(data.get_requests_for_date(d1), 7);
    assert_eq!(data.get_requests_for_date(d2), 3);
    assert_eq!(data.get_total_requests(), 10);
}

#[test]
fn country_breakdown_aggregates_and_ranks_window() {
    let fr = CountryCode::parse("FR").unwrap();
    let us = CountryCode::parse("US").unwrap();
    let de = CountryCode::parse("DE").unwrap();
    let d1 = date!(2026 - 11 - 27);
    let d2 = date!(2026 - 11 - 28);
    let d3 = date!(2026 - 11 - 29);

    let data = UsageData::from(BTreeMap::from([
        (
            d1.to_julian_day(),
            BTreeMap::from([(Some(fr), 4), (Some(us), 4), (None, 3)]),
        ),
        (
            d2.to_julian_day(),
            BTreeMap::from([(Some(de), 2), (Some(fr), 1), (None, 1)]),
        ),
        (d3.to_julian_day(), BTreeMap::from([(Some(us), 10)])),
    ]));

    // Window [d1, d3) includes d1 and d2 but excludes d3.
    let breakdown = build_country_breakdown(&data, d1, d3);
    assert_eq!(breakdown.known_total, 11);
    assert_eq!(breakdown.unknown_total, 4);
    assert_eq!(breakdown.total(), 15);
    assert_eq!(
        breakdown.known,
        vec![
            CountryRow { code: fr, count: 5 },
            CountryRow { code: us, count: 4 },
            CountryRow { code: de, count: 2 },
        ]
    );

    // Matches series summary total over the same window.
    let series = build_usage_series(&data, TimeRange::Week, BinSize::Daily, d3);
    let full_breakdown = build_country_breakdown(
        &data,
        series.points.first().unwrap().start_date,
        series.points.last().unwrap().end_date,
    );
    assert_eq!(full_breakdown.total(), series.summary.total_in_range);
}
