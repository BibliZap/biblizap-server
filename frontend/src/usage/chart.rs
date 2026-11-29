use std::rc::Rc;

use web_sys::TouchEvent;
use yew::prelude::*;

use super::data::{
    format_bin_range, format_compact_int, format_date_short, format_int, nice_y_ticks, BinSize,
    ChartMode, ChartPoint,
};

const VIEW_W: f64 = 920.0;
const VIEW_H: f64 = 330.0;
const PAD_LEFT: f64 = 54.0;
const PAD_RIGHT: f64 = 18.0;
const PAD_TOP: f64 = 18.0;
const PAD_BOTTOM: f64 = 34.0;
const PLOT_W: f64 = VIEW_W - PAD_LEFT - PAD_RIGHT;
const PLOT_H: f64 = VIEW_H - PAD_TOP - PAD_BOTTOM;
const BASE_Y: f64 = PAD_TOP + PLOT_H;

/// Wrapper allowing `O(1)` pointer-equality short-circuiting in Yew `PartialEq` props/memos.
#[derive(Clone, Debug)]
pub struct SeriesPoints(pub Rc<Vec<ChartPoint>>);

impl PartialEq for SeriesPoints {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

#[derive(Clone, PartialEq, Debug)]
struct PlottedPoint {
    x: f64,
    y: f64,
    value: i64,
}

#[derive(Clone, PartialEq, Debug)]
struct YTick {
    value: i64,
    y: f64,
    label: String,
}

#[derive(Clone, PartialEq, Debug)]
struct XTick {
    x: f64,
    label: String,
    anchor: &'static str,
}

#[derive(Clone, PartialEq, Debug)]
struct ChartGeometry {
    plotted: Vec<PlottedPoint>,
    solid_line_path: String,
    partial_line_path: Option<String>,
    area_path: String,
    moving_avg_path: Option<String>,
    y_ticks: Vec<YTick>,
    x_ticks: Vec<XTick>,
}

fn value_for_mode(point: &ChartPoint, mode: ChartMode) -> i64 {
    match mode {
        ChartMode::Activity => point.count,
        ChartMode::Cumulative => point.cumulative,
    }
}

fn x_coord(idx: usize, count: usize) -> f64 {
    if count <= 1 {
        PAD_LEFT + PLOT_W * 0.5
    } else {
        PAD_LEFT + (idx as f64 / (count - 1) as f64) * PLOT_W
    }
}

fn y_coord(val: f64, y_max: f64) -> f64 {
    let clamped = (val / y_max).clamp(0.0, 1.0);
    BASE_Y - clamped * PLOT_H
}

fn build_x_ticks(points: &[ChartPoint], bin_size: BinSize) -> Vec<XTick> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![XTick {
            x: x_coord(0, 1),
            label: format_date_short(points[0].start_date),
            anchor: "middle",
        }];
    }

    let spans_multiple_years =
        points.first().map(|p| p.start_date.year()) != points.last().map(|p| p.start_date.year());

    let max_ticks = 6usize.min(n);
    let mut indices = Vec::with_capacity(max_ticks);
    for step in 0..max_ticks {
        let idx = (step * (n - 1) + (max_ticks - 1) / 2) / (max_ticks - 1);
        if indices.last().copied() != Some(idx) {
            indices.push(idx);
        }
    }

    indices
        .into_iter()
        .enumerate()
        .map(|(pos, idx)| {
            let d = points[idx].start_date;
            let label = match (bin_size, spans_multiple_years) {
                (BinSize::Monthly, _) | (_, true) => {
                    format!("{} '{:02}", format_short_month(d.month()), d.year() % 100)
                }
                _ => format_date_short(d),
            };
            let anchor = if pos == 0 {
                "start"
            } else if idx == n - 1 {
                "end"
            } else {
                "middle"
            };
            XTick {
                x: x_coord(idx, n),
                label,
                anchor,
            }
        })
        .collect()
}

fn format_short_month(month: time::Month) -> &'static str {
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

fn build_chart_geometry(
    points: &[ChartPoint],
    mode: ChartMode,
    bin_size: BinSize,
    show_moving_avg: bool,
) -> ChartGeometry {
    let n = points.len();
    if n == 0 {
        return ChartGeometry {
            plotted: Vec::new(),
            solid_line_path: String::new(),
            partial_line_path: None,
            area_path: String::new(),
            moving_avg_path: None,
            y_ticks: Vec::new(),
            x_ticks: Vec::new(),
        };
    }

    let max_val = points
        .iter()
        .map(|p| value_for_mode(p, mode))
        .max()
        .unwrap_or(0);
    let (y_top, raw_ticks) = nice_y_ticks(max_val);
    let y_max = y_top.max(1) as f64;

    let y_ticks = raw_ticks
        .into_iter()
        .map(|v| YTick {
            value: v,
            y: y_coord(v as f64, y_max),
            label: format_compact_int(v),
        })
        .collect();

    let plotted: Vec<PlottedPoint> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let value = value_for_mode(p, mode);
            PlottedPoint {
                x: x_coord(i, n),
                y: y_coord(value as f64, y_max),
                value,
            }
        })
        .collect();

    let mut solid_line_path = String::new();
    let mut partial_line_path = None;
    let mut area_path = String::new();

    if n >= 2 {
        let has_partial_tail = points[n - 1].is_partial;
        let solid_end = if has_partial_tail { n - 1 } else { n };

        for (i, pt) in plotted.iter().take(solid_end).enumerate() {
            if i == 0 {
                solid_line_path.push_str(&format!("M {:.2} {:.2}", pt.x, pt.y));
            } else {
                solid_line_path.push_str(&format!(" L {:.2} {:.2}", pt.x, pt.y));
            }
        }

        if has_partial_tail {
            let prev = &plotted[n - 2];
            let last = &plotted[n - 1];
            partial_line_path = Some(format!(
                "M {:.2} {:.2} L {:.2} {:.2}",
                prev.x, prev.y, last.x, last.y
            ));
        }

        for (i, pt) in plotted.iter().enumerate() {
            if i == 0 {
                area_path.push_str(&format!("M {:.2} {:.2}", pt.x, pt.y));
            } else {
                area_path.push_str(&format!(" L {:.2} {:.2}", pt.x, pt.y));
            }
        }
        let first_x = plotted[0].x;
        let last_x = plotted[n - 1].x;
        area_path.push_str(&format!(
            " L {:.2} {:.2} L {:.2} {:.2} Z",
            last_x, BASE_Y, first_x, BASE_Y
        ));
    }

    let moving_avg_path = if mode == ChartMode::Activity && show_moving_avg {
        let mut ma_path = String::new();
        let mut started = false;
        for (i, p) in points.iter().enumerate() {
            if let Some(ma) = p.moving_avg {
                let x = plotted[i].x;
                let y = y_coord(ma, y_max);
                if !started {
                    ma_path.push_str(&format!("M {:.2} {:.2}", x, y));
                    started = true;
                } else {
                    ma_path.push_str(&format!(" L {:.2} {:.2}", x, y));
                }
            }
        }
        if started && ma_path.contains('L') {
            Some(ma_path)
        } else {
            None
        }
    } else {
        None
    };

    ChartGeometry {
        plotted,
        solid_line_path,
        partial_line_path,
        area_path,
        moving_avg_path,
        y_ticks,
        x_ticks: build_x_ticks(points, bin_size),
    }
}

fn client_x_to_index(client_x: i32, svg_ref: &NodeRef, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    if count == 1 {
        return Some(0);
    }
    let element = svg_ref.cast::<web_sys::Element>()?;
    let rect = element.get_bounding_client_rect();
    if rect.width() <= 0.0 {
        return None;
    }
    let svg_x = ((client_x as f64 - rect.left()) / rect.width()) * VIEW_W;
    let t = ((svg_x - PAD_LEFT) / PLOT_W).clamp(0.0, 1.0);
    Some((t * (count - 1) as f64).round() as usize)
}

#[derive(Properties, PartialEq)]
pub struct UsageChartProps {
    pub points: SeriesPoints,
    pub mode: ChartMode,
    pub bin_size: BinSize,
    pub show_moving_avg: bool,
    pub hovered_idx: Option<usize>,
    pub drag_range: Option<(usize, usize)>,
    pub on_hover: Callback<Option<usize>>,
    pub on_drag_change: Callback<Option<(usize, usize)>>,
}

#[function_component]
pub fn UsageChart(props: &UsageChartProps) -> Html {
    let svg_ref = use_node_ref();
    let drag_anchor = use_state(|| None::<usize>);
    let is_dragging = use_state(|| false);

    let geometry = use_memo(
        (
            props.points.clone(),
            props.mode,
            props.bin_size,
            props.show_moving_avg,
        ),
        |(points, mode, bin_size, show_moving_avg)| {
            build_chart_geometry(&points.0, *mode, *bin_size, *show_moving_avg)
        },
    );

    let point_count = props.points.0.len();

    let onmousedown = {
        let svg_ref = svg_ref.clone();
        let drag_anchor = drag_anchor.clone();
        let is_dragging = is_dragging.clone();
        let on_hover = props.on_hover.clone();
        let on_drag_change = props.on_drag_change.clone();
        Callback::from(move |e: MouseEvent| {
            if e.button() != 0 {
                return;
            }
            if let Some(idx) = client_x_to_index(e.client_x(), &svg_ref, point_count) {
                drag_anchor.set(Some(idx));
                is_dragging.set(true);
                on_hover.emit(Some(idx));
                on_drag_change.emit(None);
            }
        })
    };

    let onmousemove = {
        let svg_ref = svg_ref.clone();
        let drag_anchor = drag_anchor.clone();
        let is_dragging = is_dragging.clone();
        let hovered_idx = props.hovered_idx;
        let drag_range = props.drag_range;
        let on_hover = props.on_hover.clone();
        let on_drag_change = props.on_drag_change.clone();
        Callback::from(move |e: MouseEvent| {
            let Some(idx) = client_x_to_index(e.client_x(), &svg_ref, point_count) else {
                return;
            };
            if hovered_idx != Some(idx) {
                on_hover.emit(Some(idx));
            }
            if *is_dragging {
                if let Some(anchor) = *drag_anchor {
                    let next_range = if anchor != idx {
                        Some((anchor.min(idx), anchor.max(idx)))
                    } else {
                        None
                    };
                    if drag_range != next_range {
                        on_drag_change.emit(next_range);
                    }
                }
            }
        })
    };

    let onmouseup = {
        let is_dragging = is_dragging.clone();
        Callback::from(move |_: MouseEvent| {
            if *is_dragging {
                is_dragging.set(false);
            }
        })
    };

    let onmouseleave = {
        let is_dragging = is_dragging.clone();
        let on_hover = props.on_hover.clone();
        Callback::from(move |_: MouseEvent| {
            if *is_dragging {
                is_dragging.set(false);
            }
            on_hover.emit(None);
        })
    };

    let ontouchstart = {
        let svg_ref = svg_ref.clone();
        let on_hover = props.on_hover.clone();
        Callback::from(move |e: TouchEvent| {
            if let Some(touch) = e.touches().get(0) {
                if let Some(idx) = client_x_to_index(touch.client_x(), &svg_ref, point_count) {
                    on_hover.emit(Some(idx));
                }
            }
        })
    };

    let ontouchmove = {
        let svg_ref = svg_ref.clone();
        let hovered_idx = props.hovered_idx;
        let on_hover = props.on_hover.clone();
        Callback::from(move |e: TouchEvent| {
            if let Some(touch) = e.touches().get(0) {
                if let Some(idx) = client_x_to_index(touch.client_x(), &svg_ref, point_count) {
                    if hovered_idx != Some(idx) {
                        on_hover.emit(Some(idx));
                    }
                }
            }
        })
    };

    let ontouchend = {
        let on_hover = props.on_hover.clone();
        Callback::from(move |_: TouchEvent| {
            on_hover.emit(None);
        })
    };

    let onkeydown = {
        let hovered_idx = props.hovered_idx;
        let on_hover = props.on_hover.clone();
        let on_drag_change = props.on_drag_change.clone();
        Callback::from(move |e: KeyboardEvent| {
            if point_count == 0 {
                return;
            }
            match e.key().as_str() {
                "ArrowLeft" => {
                    e.prevent_default();
                    let next = match hovered_idx {
                        Some(idx) => idx.saturating_sub(1),
                        None => point_count - 1,
                    };
                    on_hover.emit(Some(next));
                }
                "ArrowRight" => {
                    e.prevent_default();
                    let next = match hovered_idx {
                        Some(idx) => (idx + 1).min(point_count - 1),
                        None => 0,
                    };
                    on_hover.emit(Some(next));
                }
                "Escape" => {
                    on_hover.emit(None);
                    on_drag_change.emit(None);
                }
                _ => {}
            }
        })
    };

    let mode_class = match props.mode {
        ChartMode::Activity => "usage-mode-activity",
        ChartMode::Cumulative => "usage-mode-cumulative",
    };

    let active_idx = props.hovered_idx.filter(|&i| i < point_count);
    let show_static_dots = point_count <= 45;

    let tooltip = active_idx.map(|idx| {
        let point = &props.points.0[idx];
        let plotted = &geometry.plotted[idx];
        let left_pct = (plotted.x / VIEW_W) * 100.0;
        let flip_class = if left_pct > 55.0 {
            "usage-tooltip flip-left"
        } else {
            "usage-tooltip"
        };
        let style = format!("left: {:.2}%;", left_pct);
        let range_label = format_bin_range(point.start_date, point.end_date);

        html! {
            <div class={flip_class} style={style}>
                <div class="fw-semibold mb-1">
                    { range_label }
                    if point.is_partial {
                        <span class="badge text-bg-secondary ms-1" style="font-size: 0.65rem;">{"in progress"}</span>
                    }
                </div>
                <div class="d-flex justify-content-between gap-3 usage-tabular">
                    <span class="text-body-secondary">
                        { if props.mode == ChartMode::Cumulative { "Cumulative" } else { "Searches" } }
                    </span>
                    <span class="fw-bold">{ format_int(plotted.value) }</span>
                </div>
                if props.mode == ChartMode::Cumulative {
                    <div class="d-flex justify-content-between gap-3 usage-tabular">
                        <span class="text-body-secondary">{"In period"}</span>
                        <span>{ format_int(point.count) }</span>
                    </div>
                } else {
                    if let Some(ma) = point.moving_avg {
                        if props.show_moving_avg {
                            <div class="d-flex justify-content-between gap-3 usage-tabular">
                                <span class="text-body-secondary">{ props.bin_size.moving_avg_label() }</span>
                                <span>{ format!("{:.1}", ma) }</span>
                            </div>
                        }
                    }
                    <div class="d-flex justify-content-between gap-3 usage-tabular">
                        <span class="text-body-secondary">{"All-time total"}</span>
                        <span>{ format_int(point.cumulative) }</span>
                    </div>
                }
            </div>
        }
    });

    let drag_overlay = props.drag_range.and_then(|(lo, hi)| {
        if lo >= point_count || hi >= point_count || lo == hi {
            return None;
        }
        let x0 = geometry.plotted[lo].x;
        let x1 = geometry.plotted[hi].x;
        let width = (x1 - x0).max(1.0);
        Some(html! {
            <g>
                <rect class="usage-drag-band" x={format!("{:.2}", x0)} y={format!("{:.2}", PAD_TOP)} width={format!("{:.2}", width)} height={format!("{:.2}", PLOT_H)} />
                <line class="usage-drag-edge" x1={format!("{:.2}", x0)} y1={format!("{:.2}", PAD_TOP)} x2={format!("{:.2}", x0)} y2={format!("{:.2}", BASE_Y)} />
                <line class="usage-drag-edge" x1={format!("{:.2}", x1)} y1={format!("{:.2}", PAD_TOP)} x2={format!("{:.2}", x1)} y2={format!("{:.2}", BASE_Y)} />
            </g>
        })
    });

    let crosshair_overlay = active_idx.map(|idx| {
        let pt = &geometry.plotted[idx];
        html! {
            <g>
                <line
                    class="usage-crosshair"
                    x1={format!("{:.2}", pt.x)}
                    y1={format!("{:.2}", PAD_TOP)}
                    x2={format!("{:.2}", pt.x)}
                    y2={format!("{:.2}", BASE_Y)}
                />
                <circle class="usage-point-halo" cx={format!("{:.2}", pt.x)} cy={format!("{:.2}", pt.y)} r="8" />
                <circle class="usage-point-dot" cx={format!("{:.2}", pt.x)} cy={format!("{:.2}", pt.y)} r="4.2" />
            </g>
        }
    });

    html! {
        <div class={classes!("usage-chart-wrap", mode_class)}>
            { tooltip }
            <svg
                ref={svg_ref}
                class="usage-svg"
                viewBox={format!("0 0 {} {}", VIEW_W, VIEW_H)}
                role="img"
                aria-label="BibliZap request activity chart"
                tabindex="0"
                {onmousedown}
                {onmousemove}
                {onmouseup}
                {onmouseleave}
                {ontouchstart}
                {ontouchmove}
                {ontouchend}
                {onkeydown}
            >
                <defs>
                    <linearGradient id="biblizap-usage-area-grad" x1="0" y1="0" x2="0" y2="1">
                        <stop offset="0%" style="stop-color: var(--usage-accent, var(--bs-primary)); stop-opacity: 0.28;" />
                        <stop offset="100%" style="stop-color: var(--usage-accent, var(--bs-primary)); stop-opacity: 0.01;" />
                    </linearGradient>
                </defs>

                // Horizontal gridlines and Y-axis ticks
                { for geometry.y_ticks.iter().map(|tick| {
                    html! {
                        <g key={tick.value}>
                            <line
                                class="usage-grid-line"
                                x1={format!("{:.2}", PAD_LEFT)}
                                y1={format!("{:.2}", tick.y)}
                                x2={format!("{:.2}", VIEW_W - PAD_RIGHT)}
                                y2={format!("{:.2}", tick.y)}
                            />
                            <text
                                class="usage-axis-label"
                                x={format!("{:.2}", PAD_LEFT - 10.0)}
                                y={format!("{:.2}", tick.y + 4.0)}
                                text-anchor="end"
                            >
                                { &tick.label }
                            </text>
                        </g>
                    }
                }) }

                // X-axis labels
                { for geometry.x_ticks.iter().map(|tick| {
                    html! {
                        <text
                            class="usage-axis-label"
                            x={format!("{:.2}", tick.x)}
                            y={format!("{:.2}", VIEW_H - 10.0)}
                            text-anchor={tick.anchor}
                        >
                            { &tick.label }
                        </text>
                    }
                }) }

                // Drag range highlight
                { drag_overlay }

                // Area fill and line paths
                if !geometry.area_path.is_empty() {
                    <path d={geometry.area_path.clone()} fill="url(#biblizap-usage-area-grad)" />
                }
                if !geometry.solid_line_path.is_empty() {
                    <path class="usage-line" d={geometry.solid_line_path.clone()} />
                }
                if let Some(partial) = &geometry.partial_line_path {
                    <path class="usage-line-partial" d={partial.clone()} />
                }
                if let Some(ma_path) = &geometry.moving_avg_path {
                    <path class="usage-ma-line" d={ma_path.clone()} />
                }

                // Point markers when series is small
                if show_static_dots {
                    { for geometry.plotted.iter().enumerate().map(|(i, pt)| {
                        html! {
                            <circle
                                key={i}
                                class="usage-dot-static"
                                cx={format!("{:.2}", pt.x)}
                                cy={format!("{:.2}", pt.y)}
                                r={if point_count == 1 { "5" } else { "2.4" }}
                            />
                        }
                    }) }
                }

                // Crosshair + hovered point highlight
                { crosshair_overlay }
            </svg>
        </div>
    }
}

#[cfg(test)]
mod tests {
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

        let cumulative =
            build_chart_geometry(&points, ChartMode::Cumulative, BinSize::Daily, true);
        assert!(cumulative.moving_avg_path.is_none());
        assert_eq!(cumulative.plotted[2].value, 35);
    }
}
