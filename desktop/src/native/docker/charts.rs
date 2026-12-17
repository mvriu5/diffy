use super::*;
use gpui::{PathBuilder, canvas, fill, linear_color_stop, linear_gradient, point};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct History {
    total: Series,
    containers: HashMap<String, Series>,
}
#[derive(Default)]
struct Series {
    current: VecDeque<(Instant, Metrics)>,
    previous: VecDeque<(Instant, Metrics)>,
}

#[derive(Clone, Copy)]
struct Metrics {
    cpu: Option<f64>,
    ram: Option<f64>,
    ram_limit: Option<f64>,
    cpu_limit: Option<f64>,
}

fn number(raw: &str) -> Option<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
}

fn memory(raw: &str) -> Option<f64> {
    let used = raw.split('/').next()?.trim();
    let (value, unit) = used.split_at(used.find(char::is_alphabetic)?);
    let factor = match unit {
        "B" => 1.,
        "KiB" => 1024.,
        "MiB" => 1048576.,
        "GiB" => 1073741824.,
        "TiB" => 1099511627776.,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some(number(value)? * factor)
}

fn record(series: &mut Series, at: Instant, value: Metrics) {
    let previous = &mut series.previous;
    let series = &mut series.current;
    // Avoid joining two sessions with an invented line across an inactive interval.
    if series
        .back()
        .is_some_and(|(last, _)| at.duration_since(*last) > Duration::from_secs(30))
    {
        series.clear();
    }
    previous.clone_from(series);
    series.push_back((at, value));
    while series.len() > 60
        || series
            .front()
            .is_some_and(|(first, _)| at.duration_since(*first) > Duration::from_secs(300))
    {
        series.pop_front();
    }
}

type Sample = (f32, f64, Option<f64>);

fn samples(series: &VecDeque<(Instant, Metrics)>, cpu: bool) -> Vec<Sample> {
    let Some((now, _)) = series.back() else {
        return Vec::new();
    };
    series
        .iter()
        .rev()
        .map_while(|(at, value)| {
            let age = now.duration_since(*at).as_secs_f32();
            Some(if cpu {
                (age, value.cpu?, value.cpu_limit)
            } else {
                (age, value.ram?, value.ram_limit)
            })
        })
        .collect()
}

fn peak(points: &[Sample]) -> f64 {
    points.iter().map(|p| p.1).fold(0., f64::max)
}

// Match each old reading to its new position. The new tip grows out of the
// last reading, while evicted samples collapse into the left edge.
fn interpolate(previous: &[Sample], current: &[Sample], cpu: bool, t: f32) -> Vec<(f32, f32)> {
    if current.is_empty() {
        return Vec::new();
    }
    let normalize = |points: &[Sample]| {
        let span = points.last().map_or(1., |p| p.0.max(1.));
        let scale = peak(points).max(if cpu { 1. } else { 1048576. });
        move |p: Sample| (1. - p.0 / span, (p.1 / scale) as f32)
    };
    let end = normalize(current);
    if previous.is_empty() || t >= 1. {
        return current.iter().copied().map(end).collect();
    }
    let start = normalize(previous);
    (0..current.len().max(previous.len() + 1))
        .map(|i| {
            let a = start(previous[i.saturating_sub(1).min(previous.len() - 1)]);
            let b = end(current[i.min(current.len() - 1)]);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect()
}

fn load_color(base: u32, pressure: f32) -> gpui::Rgba {
    if pressure < 0.85 {
        motion::blend(base, GOLD, ((pressure - 0.65) / 0.20).clamp(0., 1.))
    } else {
        motion::blend(GOLD, RED, ((pressure - 0.85) / 0.10).clamp(0., 1.))
    }
}

impl History {
    pub(super) fn sample(&mut self, data: &Snapshot) {
        let now = Instant::now();
        let mut total = Metrics {
            cpu: Some(0.),
            ram: Some(0.),
            cpu_limit: data.capacity.and_then(|c| c.cpu),
            ram_limit: data.capacity.and_then(|c| c.ram),
        };
        for item in data.items.iter().filter(|item| running(item)) {
            let stat = data.stats.get(text(item, "Names"));
            let value = Metrics {
                cpu: stat.and_then(|s| number(text(s, "CPUPerc").strip_suffix('%')?)),
                ram: stat.and_then(|s| memory(text(s, "MemUsage"))),
                ram_limit: stat.and_then(|s| memory(text(s, "MemUsage").split_once('/')?.1)),
                cpu_limit: total.cpu_limit,
            };
            // Only display totals for complete measurements.
            total.cpu = total.cpu.zip(value.cpu).map(|(a, b)| a + b);
            total.ram = total.ram.zip(value.ram).map(|(a, b)| a + b);
            record(
                self.containers.entry(text(item, "ID").into()).or_default(),
                now,
                value,
            );
        }
        self.containers
            .retain(|_, s| s.current.back().is_some_and(|(at, _)| *at == now));
        if data.items.is_empty() {
            self.total = Series::default()
        } else {
            record(&mut self.total, now, total)
        }
    }

    pub(super) fn charts(&self, id: Option<&str>, accent: u32, reduced: bool) -> Option<Div> {
        let series = match id {
            Some(id) => self.containers.get(id)?,
            None => &self.total,
        };
        let now = series.current.back()?.0;
        let progress = if reduced || series.previous.is_empty() {
            1.
        } else {
            let t = (now.elapsed().as_secs_f32() / 0.65).min(1.);
            t * t * (3. - 2. * t)
        };
        let compact = id.is_some();
        let mut plots = row().gap(px(12.)).flex_none();
        let ram_color = if accent == 0x65aaff {
            0xb394ff
        } else {
            0x65aaff
        };
        for (cpu, title, color) in [(true, "CPU", accent), (false, "RAM", ram_color)] {
            let points = samples(&series.current, cpu);
            let peak = peak(&points);
            let previous = if progress < 1. {
                samples(&series.previous, cpu)
            } else {
                Vec::new()
            };
            let load = |p: &[Sample]| {
                p.first()
                    .and_then(|(_, n, limit)| limit.filter(|v| *v > 0.).map(|v| (n / v) as f32))
            };
            let pressure = match (load(&previous), load(&points)) {
                (Some(a), Some(b)) => a + (b - a) * progress,
                (_, value) => value.unwrap_or_default(),
            };
            let ink = load_color(color, pressure);
            let tint = move |alpha: u8| gpui::Rgba {
                a: f32::from(alpha) / 255.,
                ..ink
            };
            let animating = !previous.is_empty() && !points.is_empty();
            let curve = interpolate(&previous, &points, cpu, progress);
            let format = |n: f64| {
                if cpu {
                    format!("{n:.1}%")
                } else if n >= 1073741824. {
                    format!("{:.2} GiB", n / 1073741824.)
                } else {
                    format!("{:.1} MiB", n / 1048576.)
                }
            };
            let current = points
                .first()
                .map_or_else(|| "—".into(), |(_, value, _)| format(*value));
            let span = points.last().map_or(0., |p| p.0);
            let meta = match points.len() {
                0 => "Unavailable".into(),
                1 => "First sample".into(),
                _ => format!("{span:.0}s · Peak {}", format(peak)),
            };
            plots = plots.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .p(px(if compact { 9. } else { 13. }))
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded(px(CARD_RADIUS))
                    .bg(rgb(SURFACE))
                    .gap(px(5.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(dot(color).bg(ink))
                            .child(label(title, MUTED, 12.))
                            .child(div().flex_1())
                            .child(
                                label(current, FG, if compact { 13. } else { 17. })
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            ),
                    )
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                let width = f32::from(bounds.size.width) - 14.;
                                let h = f32::from(bounds.size.height) - 14.;
                                if width <= 0. || h <= 0. {
                                    return;
                                }
                                let xy = |x, y| bounds.origin + point(px(7. + x), px(7. + y));
                                for i in 0..=2 {
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            xy(0., h * i as f32 / 2.),
                                            size(px(width), px(1.)),
                                        ),
                                        rgb(LINE),
                                    ));
                                }
                                if points.is_empty() {
                                    return;
                                }
                                if animating {
                                    window.request_animation_frame();
                                }
                                let x = |i: usize| width * curve[i].0;
                                let y = |i: usize| h * (1. - curve[i].1);
                                if curve.len() > 1 {
                                    for area in [true, false] {
                                        let mut path = if area {
                                            PathBuilder::fill()
                                        } else {
                                            PathBuilder::stroke(px(2.))
                                        };
                                        path.move_to(xy(x(0), y(0)));
                                        for i in 1..curve.len() {
                                            let mid = (x(i) + x(i - 1)) * 0.5;
                                            path.cubic_bezier_to(
                                                xy(x(i), y(i)),
                                                xy(mid, y(i - 1)),
                                                xy(mid, y(i)),
                                            );
                                        }
                                        if area {
                                            path.line_to(xy(x(curve.len() - 1), h));
                                            path.line_to(xy(width, h));
                                            path.close();
                                        }
                                        if let Ok(path) = path.build() {
                                            if area {
                                                window.paint_path(
                                                    path,
                                                    linear_gradient(
                                                        180.,
                                                        linear_color_stop(tint(90), 0.),
                                                        linear_color_stop(tint(4), 1.),
                                                    ),
                                                )
                                            } else {
                                                window.paint_path(path, ink)
                                            }
                                        }
                                    }
                                }
                                for (r, alpha) in [(7., 48), (3.5, 255)] {
                                    window.paint_quad(
                                        fill(
                                            Bounds::new(
                                                xy(width - r, y(0) - r),
                                                size(px(r * 2.), px(r * 2.)),
                                            ),
                                            tint(alpha),
                                        )
                                        .corner_radii(px(r)),
                                    );
                                }
                            },
                        )
                        .w_full()
                        .h(px(if compact { 40. } else { 66. })),
                    )
                    .child(label(meta, MUTED, 11.).truncate()),
            );
        }
        Some(plots)
    }
}

#[test]
fn chart_scrolls_and_rescales_without_jumping_when_peak_expires() {
    let old = [(0., 10., None), (6., 20., None)];
    let new = [(0., 5., None), (6., 10., None)];
    let middle = interpolate(&old, &new, true, 0.5);
    assert_eq!(middle, vec![(1., 0.5), (0.5, 0.75), (0., 1.)]);
    assert_eq!(interpolate(&old, &new, true, 1.), vec![(1., 0.5), (0., 1.)]);
    assert!(interpolate(&old, &[], true, 0.5).is_empty());
}

#[test]
fn chart_color_tracks_capacity_independently_of_chart_peak() {
    assert_eq!(load_color(GREEN, 0.5), rgb(GREEN));
    assert_ne!(load_color(GREEN, 0.8), rgb(GREEN));
    assert_eq!(load_color(GREEN, 1.), rgb(RED));
}

#[test]
fn memory_units_and_limits() {
    assert_eq!(memory("1.5GiB / 4GiB"), Some(1610612736.));
    assert_eq!(memory("0B / 0B"), Some(0.));
    assert_eq!(memory("10 MB"), Some(1e7));
    assert_eq!(memory("--"), None);
}

#[test]
fn partial_measurements_never_understate_total() {
    let mut history = History::default();
    let mut data = Snapshot {
        items: vec![
            json!({"State":"running","Names":"a","ID":"1"}),
            json!({"State":"running","Names":"b","ID":"2"}),
        ],
        ..Default::default()
    };
    data.stats.insert(
        "a".into(),
        json!({"CPUPerc":"125%","MemUsage":"2MiB / 1GiB"}),
    );
    history.sample(&data);
    assert_eq!(history.total.current.back().unwrap().1.cpu, None);
    data.items.pop();
    history.sample(&data);
    assert_eq!(history.total.current.back().unwrap().1.cpu, Some(125.));
    assert_eq!(history.containers.len(), 1);
}

#[test]
fn history_keeps_a_bounded_window_and_breaks_after_a_pause() {
    let start = Instant::now();
    let mut history = History::default();
    for i in 0..=90 {
        record(
            &mut history.total,
            start + Duration::from_secs(i * 6),
            Metrics {
                cpu: Some((i % 13) as f64 * 10.),
                ram_limit: None,
                cpu_limit: None,
                ram: Some((256 + i) as f64 * 1048576.),
            },
        );
    }
    assert_eq!(history.total.current.len(), 51);
    assert_eq!(
        history.total.current.front().unwrap().0,
        start + Duration::from_secs(240)
    );
    assert!(history.charts(None, GREEN, false).is_some());
    record(
        &mut history.total,
        start + Duration::from_secs(580),
        Metrics {
            cpu: None,
            ram_limit: None,
            cpu_limit: None,
            ram: None,
        },
    );
    assert_eq!(history.total.current.len(), 1);
    assert!(history.charts(None, GREEN, false).is_some());
    assert!(history.charts(Some("missing"), GREEN, false).is_none());
}
