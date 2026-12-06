use std::rc::Rc;

use yew::prelude::*;

mod chart;
mod countries;
mod data;

use chart::{SeriesPoints, UsageChart};
use countries::CountryBreakdownSection;
use data::*;

use crate::results::{ErrorMessage, Spinner};

enum PageState {
    Loading,
    Loaded(UsageData),
    Error(String),
}

#[function_component]
pub fn UsageResultsPage() -> Html {
    let page_state: UseStateHandle<PageState> = use_state(|| PageState::Loading);

    {
        let page_state = page_state.clone();
        use_effect_with((), move |_| {
            yew::platform::spawn_local(async move {
                let result = fetch_usage_data().await;
                match result {
                    Ok(data) => page_state.set(PageState::Loaded(data)),
                    Err(err) => page_state.set(PageState::Error(err.to_string())),
                }
            });
        });
    }

    match &*page_state {
        PageState::Loading => html! { <Spinner /> },
        PageState::Error(msg) => html! { <ErrorMessage msg={msg.clone()} /> },
        PageState::Loaded(usage_data) => {
            html! { <UsageContainer data={usage_data.clone()} /> }
        }
    }
}

#[derive(Properties, PartialEq, Clone)]
struct UsageProps {
    pub data: UsageData,
}

#[function_component]
fn UsageContainer(UsageProps { data }: &UsageProps) -> Html {
    let range = use_state(|| TimeRange::Month);
    let bin_override = use_state(|| None::<BinSize>);
    let mode = use_state(|| ChartMode::Activity);
    let show_moving_avg = use_state(|| true);
    let hovered_idx = use_state(|| None::<usize>);
    let drag_range = use_state(|| None::<(usize, usize)>);
    let show_table = use_state(|| false);

    let today = time::OffsetDateTime::now_utc().date();
    let total_history_days = data
        .get_first_date()
        .map(|first| (today.max(first) - first).whole_days() + 1)
        .unwrap_or(0);
    let active_bin = bin_override.unwrap_or_else(|| range.default_bin_size(total_history_days));

    let series = use_memo(
        (data.clone(), *range, active_bin, today),
        |(data, range, bin_size, today)| {
            let built = build_usage_series(data, *range, *bin_size, *today);
            (SeriesPoints(Rc::new(built.points)), built.summary)
        },
    );

    let points = &series.0;
    let summary = &series.1;

    if points.0.is_empty() {
        return html! {
            <div class="container usage-page py-4">
                <div class="usage-surface p-5 text-center">
                    <i class="bi bi-graph-up fs-1 text-body-secondary mb-3 d-block"></i>
                    <h2 class="h4 mb-2">{"No Usage Data Yet"}</h2>
                    <p class="text-body-secondary mb-0">
                        {"Successful BibliZap searches will appear here once recorded."}
                    </p>
                </div>
            </div>
        };
    }

    let on_select_range = {
        let range = range.clone();
        let bin_override = bin_override.clone();
        let hovered_idx = hovered_idx.clone();
        let drag_range = drag_range.clone();
        Callback::from(move |next_range: TimeRange| {
            range.set(next_range);
            bin_override.set(None);
            hovered_idx.set(None);
            drag_range.set(None);
        })
    };

    let on_select_bin = {
        let bin_override = bin_override.clone();
        let hovered_idx = hovered_idx.clone();
        let drag_range = drag_range.clone();
        Callback::from(move |next_bin: BinSize| {
            bin_override.set(Some(next_bin));
            hovered_idx.set(None);
            drag_range.set(None);
        })
    };

    let on_select_mode = {
        let mode = mode.clone();
        Callback::from(move |next_mode: ChartMode| {
            mode.set(next_mode);
        })
    };

    let on_toggle_ma = {
        let show_moving_avg = show_moving_avg.clone();
        Callback::from(move |_: MouseEvent| {
            show_moving_avg.set(!*show_moving_avg);
        })
    };

    let on_toggle_table = {
        let show_table = show_table.clone();
        Callback::from(move |_: MouseEvent| {
            show_table.set(!*show_table);
        })
    };

    let on_hover = {
        let hovered_idx = hovered_idx.clone();
        Callback::from(move |idx: Option<usize>| {
            hovered_idx.set(idx);
        })
    };

    let on_drag_change = {
        let drag_range = drag_range.clone();
        Callback::from(move |next: Option<(usize, usize)>| {
            drag_range.set(next);
        })
    };

    let on_clear_drag = {
        let drag_range = drag_range.clone();
        Callback::from(move |_: MouseEvent| {
            drag_range.set(None);
        })
    };

    let active_idx = (*hovered_idx).filter(|&i| i < points.0.len());
    let active_drag = (*drag_range).filter(|&(lo, hi)| lo < hi && hi < points.0.len());

    let (country_start, country_end, country_window_label) = if let Some((lo, hi)) = active_drag {
        let start = points.0[lo].start_date;
        let end = points.0[hi].end_date;
        (start, end, format!("Selected: {}", format_bin_range(start, end)))
    } else {
        let start = points.0[0].start_date;
        let end = points.0[points.0.len() - 1].end_date;
        let label = if *range == TimeRange::All {
            format!("All time ({})", format_bin_range(start, end))
        } else {
            format!(
                "Last {} ({})",
                range.description(),
                format_bin_range(start, end)
            )
        };
        (start, end, label)
    };

    let country_breakdown = use_memo(
        (data.clone(), country_start, country_end),
        |(data, start, end)| build_country_breakdown(data, *start, *end),
    );

    let (ticker_value, ticker_sub, ticker_badge) = if let Some((lo, hi)) = active_drag {
        let slice = &points.0[lo..=hi];
        let sel_total: i64 = slice.iter().map(|p| p.count).sum();
        let sel_days = (slice[slice.len() - 1].end_date - slice[0].start_date)
            .whole_days()
            .max(1);
        let sel_avg = sel_total as f64 / sel_days as f64;
        let span_label = format_bin_range(slice[0].start_date, slice[slice.len() - 1].end_date);
        let pct_badge = if *mode == ChartMode::Activity && slice[0].count > 0 {
            let pct = ((slice[slice.len() - 1].count - slice[0].count) as f64
                / slice[0].count as f64)
                * 100.0;
            render_delta_badge(pct, "start to end")
        } else {
            html! {
                <span class="usage-delta-badge is-up">
                    { format!("+{:.1} / day", sel_avg) }
                </span>
            }
        };
        (
            format_int(sel_total),
            format!(
                "Selected: {} · {:.1} searches/day ({} days)",
                span_label, sel_avg, sel_days
            ),
            html! {
                <div class="d-flex align-items-center gap-2 flex-wrap">
                    { pct_badge }
                    <button
                        type="button"
                        class="btn btn-sm btn-outline-secondary py-0 px-2"
                        onclick={on_clear_drag.clone()}
                    >
                        {"Clear"}
                    </button>
                </div>
            },
        )
    } else if let Some(idx) = active_idx {
        let pt = &points.0[idx];
        let val = if *mode == ChartMode::Cumulative {
            pt.cumulative
        } else {
            pt.count
        };
        let mut sub = format_bin_range(pt.start_date, pt.end_date);
        if pt.is_partial {
            sub.push_str(" · in progress");
        }
        if *mode == ChartMode::Activity {
            if let Some(ma) = pt.moving_avg {
                if *show_moving_avg {
                    sub.push_str(&format!(" · {}: {:.1}", active_bin.moving_avg_label(), ma));
                }
            }
        } else {
            sub.push_str(&format!(" · {} in period", format_int(pt.count)));
        }
        let badge = if *mode == ChartMode::Activity {
            html! {
                <span class="usage-delta-badge is-flat">
                    { format!("All-time: {}", format_int(pt.cumulative)) }
                </span>
            }
        } else {
            html! {
                <span class="usage-delta-badge is-up">
                    { format!("+{} in bucket", format_int(pt.count)) }
                </span>
            }
        };
        (format_int(val), sub, badge)
    } else {
        match *mode {
            ChartMode::Activity => {
                let sub = if *range == TimeRange::All {
                    format!(
                        "All-time successful searches ({} days)",
                        summary.covered_days
                    )
                } else {
                    format!(
                        "Successful searches in last {} ({:.1}/day)",
                        range.description(),
                        summary.daily_average
                    )
                };
                let badge = match summary.delta_pct {
                    Some(pct) => {
                        let cmp = format!("vs prior {}", range.description());
                        render_delta_badge(pct, &cmp)
                    }
                    None => html! {
                        <span class="usage-delta-badge is-flat">
                            { format!("{} buckets", points.0.len()) }
                        </span>
                    },
                };
                (format_int(summary.total_in_range), sub, badge)
            }
            ChartMode::Cumulative => {
                let sub = match data.get_first_date() {
                    Some(first) => format!(
                        "Cumulative searches since {}",
                        format_date_with_year(first)
                    ),
                    None => "Cumulative searches".to_string(),
                };
                let badge = html! {
                    <span class="usage-delta-badge is-up">
                        { format!("+{} in window", format_int(summary.total_in_range)) }
                    </span>
                };
                (format_int(summary.all_time_total), sub, badge)
            }
        }
    };

    let peak_meta = match (summary.peak_start, summary.peak_end) {
        (Some(s), Some(e)) => format_bin_range(s, e),
        _ => "—".to_string(),
    };
    let since_meta = data
        .get_first_date()
        .map(|d| format!("since {}", format_date_with_year(d)))
        .unwrap_or_else(|| "—".to_string());

    html! {
        <div class="container usage-page py-3">
            // Ticker header
            <div class="usage-surface p-3 p-md-4 mb-3">
                <div class="d-flex flex-wrap align-items-start justify-content-between gap-2 mb-2">
                    <div>
                        <div class="d-flex align-items-center gap-2 text-body-secondary small fw-semibold text-uppercase">
                            <i class="bi bi-activity text-primary"></i>
                            <span>{"BibliZap Search Volume"}</span>
                        </div>
                        <div class="d-flex flex-wrap align-items-baseline gap-3 mt-1">
                            <span class="usage-ticker-value usage-tabular">{ ticker_value }</span>
                            { ticker_badge }
                        </div>
                        <div class="usage-ticker-sub mt-1">{ ticker_sub }</div>
                    </div>
                </div>

                // Controls toolbar
                <div class="usage-toolbar pt-3 mt-3 border-top">
                    <div class="d-flex flex-wrap align-items-center gap-2">
                        <div class="usage-pill-group" role="group" aria-label="Time range">
                            { for TimeRange::ALL.into_iter().map(|r| {
                                let is_active = *range == r;
                                let cb = on_select_range.clone();
                                html! {
                                    <button
                                        key={r.label()}
                                        type="button"
                                        class={classes!("usage-pill", is_active.then_some("active"))}
                                        onclick={Callback::from(move |_| cb.emit(r))}
                                    >
                                        { r.label() }
                                    </button>
                                }
                            }) }
                        </div>

                        <div class="usage-pill-group" role="group" aria-label="Granularity">
                            { for BinSize::ALL.into_iter().map(|b| {
                                let is_active = active_bin == b;
                                let cb = on_select_bin.clone();
                                html! {
                                    <button
                                        key={b.label()}
                                        type="button"
                                        class={classes!("usage-pill", is_active.then_some("active"))}
                                        onclick={Callback::from(move |_| cb.emit(b))}
                                    >
                                        { b.label() }
                                    </button>
                                }
                            }) }
                        </div>
                    </div>

                    <div class="d-flex flex-wrap align-items-center gap-2">
                        if *mode == ChartMode::Activity {
                            <button
                                type="button"
                                class={classes!("usage-toggle-btn", (*show_moving_avg).then_some("active"))}
                                onclick={on_toggle_ma}
                            >
                                <i class="bi bi-bezier2 me-1"></i>
                                { active_bin.moving_avg_label() }
                            </button>
                        }

                        <div class="usage-pill-group" role="group" aria-label="Chart mode">
                            <button
                                type="button"
                                class={classes!("usage-pill", (*mode == ChartMode::Activity).then_some("active"))}
                                onclick={let cb = on_select_mode.clone(); Callback::from(move |_| cb.emit(ChartMode::Activity))}
                            >
                                {"Activity"}
                            </button>
                            <button
                                type="button"
                                class={classes!("usage-pill", (*mode == ChartMode::Cumulative).then_some("active"))}
                                onclick={let cb = on_select_mode.clone(); Callback::from(move |_| cb.emit(ChartMode::Cumulative))}
                            >
                                {"Cumulative"}
                            </button>
                        </div>
                    </div>
                </div>

                // Interactive SVG Chart
                <div class="mt-3">
                    <UsageChart
                        points={points.clone()}
                        mode={*mode}
                        bin_size={active_bin}
                        show_moving_avg={*show_moving_avg}
                        hovered_idx={*hovered_idx}
                        drag_range={*drag_range}
                        {on_hover}
                        {on_drag_change}
                    />
                </div>

                // Legend & interaction hint
                <div class="usage-legend pt-2 mt-2 border-top">
                    <div class="d-flex flex-wrap align-items-center gap-3">
                        <span>
                            <span class={classes!(
                                "usage-legend-swatch",
                                "primary",
                                if *mode == ChartMode::Cumulative { "usage-mode-cumulative" } else { "usage-mode-activity" }
                            )}></span>
                            { if *mode == ChartMode::Cumulative {
                                "Cumulative searches"
                            } else {
                                "Searches per bucket"
                            } }
                        </span>
                        if *mode == ChartMode::Activity && *show_moving_avg {
                            <span>
                                <span class="usage-legend-swatch ma"></span>
                                { active_bin.moving_avg_label() }
                            </span>
                        }
                    </div>
                    <div class="d-flex align-items-center gap-3">
                        <span class="d-none d-sm-inline">
                            {"Hover to inspect · Drag to compare a window · Dashed tail = in progress"}
                        </span>
                        <button
                            type="button"
                            class="btn btn-sm btn-outline-secondary py-0 px-2"
                            onclick={on_toggle_table}
                        >
                            <i class="bi bi-table me-1"></i>
                            { if *show_table { "Hide table" } else { "Table" } }
                        </button>
                    </div>
                </div>

                // Optional detailed table right beneath the chart controls
                if *show_table {
                    <div class="pt-3 mt-3 border-top">
                        <div class="d-flex justify-content-between align-items-center mb-2">
                            <h3 class="h6 mb-0">{ format!("{} Breakdown ({} buckets)", active_bin.label(), points.0.len()) }</h3>
                        </div>
                        <div class="table-responsive" style="max-height: 360px; overflow-y: auto;">
                            <table class="table table-sm table-hover align-middle mb-0 usage-tabular">
                                <thead class="sticky-top bg-body">
                                    <tr>
                                        <th>{"Period"}</th>
                                        <th class="text-end">{"Searches"}</th>
                                        <th class="text-end">{ active_bin.moving_avg_label() }</th>
                                        <th class="text-end">{"Cumulative"}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    { for points.0.iter().rev().map(|pt| {
                                        html! {
                                            <tr>
                                                <td>
                                                    { format_bin_range(pt.start_date, pt.end_date) }
                                                    if pt.is_partial {
                                                        <span class="badge text-bg-secondary ms-2">{"in progress"}</span>
                                                    }
                                                </td>
                                                <td class="text-end fw-semibold">{ format_int(pt.count) }</td>
                                                <td class="text-end text-body-secondary">
                                                    { pt.moving_avg.map(|v| format!("{:.1}", v)).unwrap_or_else(|| "—".to_string()) }
                                                </td>
                                                <td class="text-end text-body-secondary">{ format_int(pt.cumulative) }</td>
                                            </tr>
                                        }
                                    }) }
                                </tbody>
                            </table>
                        </div>
                    </div>
                }
            </div>

            // KPI Summary Strip
            <div class="row row-cols-2 row-cols-md-4 g-3 mb-3">
                <div class="col">
                    <div class="usage-kpi-card">
                        <div class="usage-kpi-label">{"Window Total"}</div>
                        <div class="usage-kpi-number usage-tabular">{ format_int(summary.total_in_range) }</div>
                        <div class="usage-kpi-meta">{ format!("{} days shown", summary.covered_days) }</div>
                    </div>
                </div>
                <div class="col">
                    <div class="usage-kpi-card">
                        <div class="usage-kpi-label">{"Daily Average"}</div>
                        <div class="usage-kpi-number usage-tabular">{ format!("{:.1}", summary.daily_average) }</div>
                        <div class="usage-kpi-meta">{"searches / day"}</div>
                    </div>
                </div>
                <div class="col">
                    <div class="usage-kpi-card">
                        <div class="usage-kpi-label">{ format!("Peak ({})", active_bin.label()) }</div>
                        <div class="usage-kpi-number usage-tabular">{ format_int(summary.peak_count) }</div>
                        <div class="usage-kpi-meta">{ peak_meta }</div>
                    </div>
                </div>
                <div class="col">
                    <div class="usage-kpi-card">
                        <div class="usage-kpi-label">{"All-Time Total"}</div>
                        <div class="usage-kpi-number usage-tabular">{ format_int(summary.all_time_total) }</div>
                        <div class="usage-kpi-meta">{ since_meta }</div>
                    </div>
                </div>
            </div>

            // Geographic Breakdown synced with active window / drag selection
            <CountryBreakdownSection
                breakdown={(*country_breakdown).clone()}
                window_label={country_window_label}
            />
        </div>
    }
}

fn render_delta_badge(pct: f64, suffix: &str) -> Html {
    if pct.abs() < 0.05 {
        html! {
            <span class="usage-delta-badge is-flat">
                <i class="bi bi-dash"></i>
                { format!("0.0% {}", suffix) }
            </span>
        }
    } else if pct > 0.0 {
        html! {
            <span class="usage-delta-badge is-up">
                <i class="bi bi-arrow-up-right"></i>
                { format!("+{:.1}% {}", pct, suffix) }
            </span>
        }
    } else {
        html! {
            <span class="usage-delta-badge is-down">
                <i class="bi bi-arrow-down-right"></i>
                { format!("{:.1}% {}", pct, suffix) }
            </span>
        }
    }
}
