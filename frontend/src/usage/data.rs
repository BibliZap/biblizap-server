use std::collections::BTreeMap;

use crate::country_code::CountryCode;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinSize {
    Daily,
    Weekly,
    Monthly,
}

impl BinSize {
    pub const ALL: [BinSize; 3] = [BinSize::Daily, BinSize::Weekly, BinSize::Monthly];

    pub fn label(self) -> &'static str {
        match self {
            BinSize::Daily => "Daily",
            BinSize::Weekly => "Weekly",
            BinSize::Monthly => "Monthly",
        }
    }

    pub fn moving_avg_window(self) -> usize {
        match self {
            BinSize::Daily => 7,
            BinSize::Weekly => 4,
            BinSize::Monthly => 3,
        }
    }

    pub fn moving_avg_label(self) -> &'static str {
        match self {
            BinSize::Daily => "7-day avg",
            BinSize::Weekly => "4-week avg",
            BinSize::Monthly => "3-month avg",
        }
    }

    pub fn align_start(self, date: time::Date) -> time::Date {
        match self {
            BinSize::Daily => date,
            BinSize::Weekly => {
                let offset = date.weekday().number_days_from_monday() as i64;
                date - time::Duration::days(offset)
            }
            BinSize::Monthly => {
                time::Date::from_calendar_date(date.year(), date.month(), 1).unwrap_or(date)
            }
        }
    }

    pub fn get_end_date(self, start: time::Date) -> time::Date {
        match self {
            BinSize::Daily => start + time::Duration::days(1),
            BinSize::Weekly => start + time::Duration::weeks(1),
            BinSize::Monthly => Self::get_end_day_monthly(start),
        }
    }

    fn get_end_day_monthly(start: time::Date) -> time::Date {
        let year = start.year();
        let month = start.month();
        let next_month = month.next();
        let next_year = if next_month == time::Month::January {
            year + 1
        } else {
            year
        };

        time::Date::from_calendar_date(next_year, next_month, 1).unwrap_or(start)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimeRange {
    Week,
    Month,
    ThreeMonths,
    SixMonths,
    Year,
    All,
}

impl TimeRange {
    pub const ALL: [TimeRange; 6] = [
        TimeRange::Week,
        TimeRange::Month,
        TimeRange::ThreeMonths,
        TimeRange::SixMonths,
        TimeRange::Year,
        TimeRange::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TimeRange::Week => "1W",
            TimeRange::Month => "1M",
            TimeRange::ThreeMonths => "3M",
            TimeRange::SixMonths => "6M",
            TimeRange::Year => "1Y",
            TimeRange::All => "ALL",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            TimeRange::Week => "7 days",
            TimeRange::Month => "30 days",
            TimeRange::ThreeMonths => "90 days",
            TimeRange::SixMonths => "180 days",
            TimeRange::Year => "365 days",
            TimeRange::All => "all time",
        }
    }

    pub fn days(self) -> Option<i64> {
        match self {
            TimeRange::Week => Some(7),
            TimeRange::Month => Some(30),
            TimeRange::ThreeMonths => Some(90),
            TimeRange::SixMonths => Some(180),
            TimeRange::Year => Some(365),
            TimeRange::All => None,
        }
    }

    pub fn default_bin_size(self, total_history_days: i64) -> BinSize {
        match self {
            TimeRange::Week | TimeRange::Month => BinSize::Daily,
            TimeRange::ThreeMonths | TimeRange::SixMonths => BinSize::Weekly,
            TimeRange::Year => BinSize::Weekly,
            TimeRange::All => {
                if total_history_days <= 60 {
                    BinSize::Daily
                } else if total_history_days <= 420 {
                    BinSize::Weekly
                } else {
                    BinSize::Monthly
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChartMode {
    Activity,
    Cumulative,
}

pub type DailyCountryCounts = BTreeMap<Option<CountryCode>, i64>;
pub type UsageByDay = BTreeMap<i32, DailyCountryCounts>;

#[derive(Clone, PartialEq, Debug)]
pub struct UsageData {
    pub data: UsageByDay,
}

impl From<UsageByDay> for UsageData {
    fn from(data: UsageByDay) -> Self {
        UsageData { data }
    }
}

impl UsageData {
    pub fn get_first_date(&self) -> Option<time::Date> {
        self.data
            .keys()
            .next()
            .copied()
            .and_then(|julian| time::Date::from_julian_day(julian).ok())
    }

    pub fn get_last_date(&self) -> Option<time::Date> {
        self.data
            .keys()
            .next_back()
            .copied()
            .and_then(|julian| time::Date::from_julian_day(julian).ok())
    }

    pub fn get_total_requests(&self) -> i64 {
        self.data
            .values()
            .flat_map(|by_country| by_country.values())
            .sum()
    }

    pub fn get_requests_for_julian_date(&self, julian_date: i32) -> i64 {
        self.data
            .get(&julian_date)
            .map(|by_country| by_country.values().sum())
            .unwrap_or(0)
    }

    pub fn get_requests_for_date(&self, date: time::Date) -> i64 {
        self.get_requests_for_julian_date(date.to_julian_day())
    }

    pub fn get_total_requests_for_date_until(
        &self,
        start_date: time::Date,
        end_date: time::Date,
    ) -> i64 {
        let mut total = 0;
        let mut current_date = start_date;
        while current_date < end_date {
            total += self.get_requests_for_date(current_date);
            current_date = current_date.next_day().unwrap_or(current_date);
        }
        total
    }
}

pub struct UsageBinIterator<'a> {
    usage_data: &'a UsageData,
    current_start_date: time::Date,
    bin_size: BinSize,
    end_date: time::Date,
}

impl<'a> UsageBinIterator<'a> {
    pub fn new(
        usage_data: &'a UsageData,
        start_date: time::Date,
        bin_size: BinSize,
        end_date: time::Date,
    ) -> UsageBinIterator<'a> {
        UsageBinIterator {
            usage_data,
            current_start_date: start_date,
            bin_size,
            end_date,
        }
    }
}

impl Iterator for UsageBinIterator<'_> {
    type Item = (time::Date, time::Date, i64);

    fn next(&mut self) -> Option<Self::Item> {
        if self.current_start_date >= self.end_date {
            return None;
        }

        let bin_end_date = self.bin_size.get_end_date(self.current_start_date);
        let effective_end = std::cmp::min(bin_end_date, self.end_date);
        let total_requests = self
            .usage_data
            .get_total_requests_for_date_until(self.current_start_date, effective_end);

        let current_bin_start = self.current_start_date;
        self.current_start_date = effective_end;

        Some((current_bin_start, effective_end, total_requests))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct ChartPoint {
    pub start_date: time::Date,
    pub end_date: time::Date,
    pub count: i64,
    pub cumulative: i64,
    pub moving_avg: Option<f64>,
    pub is_partial: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SeriesSummary {
    pub total_in_range: i64,
    pub all_time_total: i64,
    pub daily_average: f64,
    pub peak_count: i64,
    pub peak_start: Option<time::Date>,
    pub peak_end: Option<time::Date>,
    pub delta_pct: Option<f64>,
    pub covered_days: i64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct UsageSeries {
    pub points: Vec<ChartPoint>,
    pub summary: SeriesSummary,
}

/// Builds binned time-series points, cumulative totals, moving averages, and period KPIs.
pub fn build_usage_series(
    data: &UsageData,
    range: TimeRange,
    bin_size: BinSize,
    today: time::Date,
) -> UsageSeries {
    let all_time_total = data.get_total_requests();
    let Some(raw_first) = data.get_first_date() else {
        return UsageSeries {
            points: Vec::new(),
            summary: SeriesSummary {
                total_in_range: 0,
                all_time_total: 0,
                daily_average: 0.0,
                peak_count: 0,
                peak_start: None,
                peak_end: None,
                delta_pct: None,
                covered_days: 0,
            },
        };
    };

    let last_data_date = data.get_last_date().unwrap_or(today);
    let effective_today = today.max(last_data_date);
    let first_date = raw_first.min(effective_today);
    let end_exclusive = effective_today + time::Duration::days(1);

    let window_start = match range.days() {
        Some(days) => (effective_today - time::Duration::days(days - 1)).max(first_date),
        None => first_date,
    };
    let visible_start = bin_size.align_start(window_start).max(first_date);
    let full_start = bin_size.align_start(first_date);

    let ma_window = bin_size.moving_avg_window();
    let mut full_counts: Vec<i64> = Vec::new();
    let mut rolling_sum: i64 = 0;
    let mut running_cumulative: i64 = 0;
    let mut points: Vec<ChartPoint> = Vec::new();

    for (raw_start, raw_end, count) in UsageBinIterator::new(data, full_start, bin_size, end_exclusive)
    {
        let start_date = raw_start.max(first_date);
        let nominal_end = bin_size.get_end_date(raw_start);
        // Any bin whose calendar end extends past `effective_today` is still in progress.
        let is_partial = nominal_end > effective_today;

        running_cumulative += count;

        let moving_avg = if is_partial && !full_counts.is_empty() {
            // Exclude the incomplete trailing bucket so an early-morning count doesn't pull the trend down.
            None
        } else {
            let idx = full_counts.len();
            full_counts.push(count);
            rolling_sum += count;
            if idx >= ma_window {
                rolling_sum -= full_counts[idx - ma_window];
            }
            let len = full_counts.len().min(ma_window) as f64;
            Some(rolling_sum as f64 / len)
        };

        if raw_end > visible_start {
            points.push(ChartPoint {
                start_date: start_date.max(visible_start),
                end_date: raw_end,
                count,
                cumulative: running_cumulative,
                moving_avg,
                is_partial,
            });
        }
    }

    let mut total_in_range: i64 = 0;
    let mut peak_count: i64 = -1;
    let mut peak_start = None;
    let mut peak_end = None;

    for point in &points {
        total_in_range += point.count;
        if point.count > peak_count {
            peak_count = point.count;
            peak_start = Some(point.start_date);
            peak_end = Some(point.end_date);
        }
    }

    let covered_days = match (points.first(), points.last()) {
        (Some(first), Some(last)) => (last.end_date - first.start_date).whole_days().max(1),
        _ => 0,
    };

    let daily_average = if covered_days > 0 {
        total_in_range as f64 / covered_days as f64
    } else {
        0.0
    };

    let delta_pct = range.days().and_then(|days| {
        let current_end = effective_today + time::Duration::days(1);
        let current_start = effective_today - time::Duration::days(days - 1);
        let prev_start = current_start - time::Duration::days(days);
        if prev_start < first_date {
            return None;
        }
        let prev_total = data.get_total_requests_for_date_until(prev_start, current_start);
        if prev_total <= 0 {
            return None;
        }
        let curr_total = data.get_total_requests_for_date_until(current_start, current_end);
        Some(((curr_total - prev_total) as f64 / prev_total as f64) * 100.0)
    });

    UsageSeries {
        points,
        summary: SeriesSummary {
            total_in_range,
            all_time_total,
            daily_average,
            peak_count: peak_count.max(0),
            peak_start,
            peak_end,
            delta_pct,
            covered_days,
        },
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CountryRow {
    pub code: CountryCode,
    pub count: i64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CountryBreakdown {
    pub known: Vec<CountryRow>,
    pub known_total: i64,
    pub unknown_total: i64,
}

impl CountryBreakdown {
    pub fn total(&self) -> i64 {
        self.known_total + self.unknown_total
    }
}

/// Aggregates country counts across `[start_inclusive, end_exclusive)`, sorted descending by count.
pub fn build_country_breakdown(
    data: &UsageData,
    start_inclusive: time::Date,
    end_exclusive: time::Date,
) -> CountryBreakdown {
    let start_julian = start_inclusive.to_julian_day();
    let end_julian = end_exclusive.to_julian_day();
    if start_julian >= end_julian {
        return CountryBreakdown {
            known: Vec::new(),
            known_total: 0,
            unknown_total: 0,
        };
    }

    let mut counts: BTreeMap<CountryCode, i64> = BTreeMap::new();
    let mut known_total: i64 = 0;
    let mut unknown_total: i64 = 0;

    for (_, by_country) in data.data.range(start_julian..end_julian) {
        for (country_opt, &count) in by_country {
            if count <= 0 {
                continue;
            }
            match country_opt {
                Some(code) => {
                    *counts.entry(*code).or_insert(0) += count;
                    known_total += count;
                }
                None => unknown_total += count,
            }
        }
    }

    let mut known: Vec<CountryRow> = counts
        .into_iter()
        .map(|(code, count)| CountryRow { code, count })
        .collect();
    known.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));

    CountryBreakdown {
        known,
        known_total,
        unknown_total,
    }
}

/// Computes a clean upper bound and evenly spaced Y-axis ticks for `[0, max_val]`.
pub fn nice_y_ticks(max_val: i64) -> (i64, Vec<i64>) {
    if max_val <= 0 {
        return (4, vec![0, 1, 2, 3, 4]);
    }
    if max_val <= 4 {
        return (max_val, (0..=max_val).collect());
    }

    let raw_step = max_val as f64 / 4.0;
    let pow10 = 10f64.powi(raw_step.log10().floor() as i32);
    let frac = raw_step / pow10;
    let mult = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if pow10 >= 10.0 && frac <= 2.5 {
        2.5
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = ((mult * pow10).round() as i64).max(1);

    let mut ticks = Vec::new();
    let mut val = 0;
    while val < max_val {
        ticks.push(val);
        val += step;
    }
    ticks.push(val);

    (val, ticks)
}

pub fn format_int(n: i64) -> String {
    let negative = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if negative {
        out.push('-');
    }
    out.chars().rev().collect()
}

pub fn format_compact_int(n: i64) -> String {
    let abs = n.abs();
    if abs >= 1_000_000 {
        let v = n as f64 / 1_000_000.0;
        if (v.fract()).abs() < 0.05 {
            format!("{:.0}M", v)
        } else {
            format!("{:.1}M", v)
        }
    } else if abs >= 1_000 {
        let v = n as f64 / 1_000.0;
        if abs >= 10_000 || (v.fract()).abs() < 0.05 {
            format!("{:.0}k", v)
        } else {
            format!("{:.1}k", v)
        }
    } else {
        n.to_string()
    }
}

fn month_abbr(month: time::Month) -> &'static str {
    match month {
        time::Month::January => "Jan",
        time::Month::February => "Feb",
        time::Month::March => "Mar",
        time::Month::April => "Apr",
        time::Month::May => "May",
        time::Month::June => "Jun",
        time::Month::July => "Jul",
        time::Month::August => "Aug",
        time::Month::September => "Sep",
        time::Month::October => "Oct",
        time::Month::November => "Nov",
        time::Month::December => "Dec",
    }
}

pub fn format_date_short(d: time::Date) -> String {
    format!("{} {}", month_abbr(d.month()), d.day())
}

pub fn format_date_with_year(d: time::Date) -> String {
    format!("{} {}, {}", month_abbr(d.month()), d.day(), d.year())
}

pub fn format_bin_range(start: time::Date, end_exclusive: time::Date) -> String {
    let end_inclusive = (end_exclusive - time::Duration::days(1)).max(start);
    if start == end_inclusive {
        return format_date_with_year(start);
    }
    if start.year() == end_inclusive.year() && start.month() == end_inclusive.month() {
        return format!(
            "{} {}–{}, {}",
            month_abbr(start.month()),
            start.day(),
            end_inclusive.day(),
            start.year()
        );
    }
    if start.year() == end_inclusive.year() {
        return format!(
            "{} – {}, {}",
            format_date_short(start),
            format_date_short(end_inclusive),
            start.year()
        );
    }
    format!(
        "{} – {}",
        format_date_with_year(start),
        format_date_with_year(end_inclusive)
    )
}

pub async fn fetch_usage_data() -> Result<UsageData, Box<dyn std::error::Error>> {
    let response = gloo_net::http::Request::post("/api/usage_info/")
        .send()
        .await?;
    if !response.ok() {
        return Err(format!("Server returned HTTP {}", response.status()).into());
    }
    let bytes = response.binary().await?;
    let data: UsageByDay = postcard::from_bytes(&bytes)?;
    Ok(data.into())
}

#[cfg(test)]
mod tests {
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
        let series =
            build_usage_series(&data, TimeRange::All, BinSize::Weekly, date!(2026 - 11 - 29));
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
        let series =
            build_usage_series(&data, TimeRange::Week, BinSize::Daily, date!(2026 - 11 - 29));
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
                CountryRow {
                    code: fr,
                    count: 5
                },
                CountryRow {
                    code: us,
                    count: 4
                },
                CountryRow {
                    code: de,
                    count: 2
                },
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
}
