use super::*;
use time::macros::date;

#[test]
fn geometry_splits_partial_tail_and_skips_moving_avg_for_cumulative() {
    let points = vec![
        ChartPoint {
            start_date: date!(2026 - 11 - 27),
            end_date: date!(2026 - 11 - 28),
            count: 10,
            cumulative: 10,
            moving_avg: Some(10.0),
            is_partial: false,
        },
        ChartPoint {
            start_date: date!(2026 - 11 - 28),
            end_date: date!(2026 - 11 - 29),
            count: 20,
            cumulative: 30,
            moving_avg: Some(15.0),
            is_partial: false,
        },
        ChartPoint {
            start_date: date!(2026 - 11 - 29),
            end_date: date!(2026 - 11 - 30),
            count: 5,
            cumulative: 35,
            moving_avg: None,
            is_partial: true,
        },
    ];

    let activity = build_chart_geometry(&points, ChartMode::Activity, BinSize::Daily, true);
    assert_eq!(activity.plotted.len(), 3);
    assert!(!activity.solid_line_path.is_empty());
    assert!(activity.partial_line_path.is_some());
    assert!(activity.moving_avg_path.is_some());

    let cumulative = build_chart_geometry(&points, ChartMode::Cumulative, BinSize::Daily, true);
    assert!(cumulative.moving_avg_path.is_none());
    assert_eq!(cumulative.plotted[2].value, 35);
}
