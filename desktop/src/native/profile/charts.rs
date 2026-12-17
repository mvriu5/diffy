use super::*;
use gpui::{
    Animation, AnimationExt, PathBuilder, canvas, fill, linear_color_stop, linear_gradient, point,
};
use time::Duration;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEK: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
fn month(date: Date) -> &'static str {
    MONTHS[date.month() as usize - 1]
}
fn short(date: Date) -> String {
    format!("{} {}", month(date), date.day())
}
fn number(n: u64) -> String {
    let mut out = String::new();
    let digits = n.to_string();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}
fn fade(color: u32, top: u8, bottom: u8) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(tinted(color, top), 0.),
        linear_color_stop(tinted(color, bottom), 1.),
    )
}
fn streaks(days: &BTreeMap<String, u64>) -> (usize, usize) {
    let (mut current, mut best) = (0, 0);
    for &count in days.values() {
        current = if count > 0 { current + 1 } else { 0 };
        best = best.max(current)
    }
    (current, best)
}
fn heat_level(count: u64) -> usize {
    match count {
        0 => 0,
        1..=3 => 1,
        4..=8 => 2,
        9..=14 => 3,
        _ => 4,
    }
}
fn calendar(data: &Snapshot, width: f32, accent: settings::Accent, cx: &mut Context<Board>) -> Div {
    let offset = data.first_weekday();
    let columns = (data.days.len() + offset).div_ceil(7);
    let pitch = ((width - 37.) / columns as f32).clamp(10., 17.);
    let side = pitch - if pitch > 12. { 2.5 } else { 2. };
    let mut axis = col().w(px(35.)).pt(px(21.));
    for name in ["", "Mon", "", "Wed", "", "Fri", ""] {
        axis = axis.child(label(name, DIM, 10.).line_height(px(pitch)).h(px(pitch)))
    }
    let mut grid = row().items_start().child(axis);
    let mut days = data.days.iter().enumerate();
    let first = start(
        data.date()
            .unwrap_or_else(|| OffsetDateTime::now_utc().date()),
    ) - Duration::days(offset as i64);
    let color = |level: usize| {
        if level == 0 {
            rgb(ACTIVE)
        } else {
            motion::blend(ACTIVE, accent.light, [0., 0.24, 0.46, 0.72, 1.][level])
        }
    };
    for w in 0..columns {
        let last = first + Duration::days((w * 7 + 6) as i64);
        let tag = if last.day() <= 7 && w + 2 < columns {
            month(last)
        } else {
            ""
        };
        let mut column = col()
            .w(px(pitch))
            .flex_none()
            .child(label(tag, DIM, 11.).w(px(30.)).h(px(21.)));
        for d in 0..7 {
            if w == 0 && d < offset {
                column = column.child(div().h(px(pitch)));
                continue;
            }
            let Some((i, (date, &count))) = days.next() else {
                break;
            };
            let owner = cx.weak_entity();
            let date = date.clone();
            column = column.child(
                div().h(px(pitch)).child(
                    div()
                        .id(("contribution-day", i))
                        .size(px(side))
                        .rounded(px((side * 0.22).min(3.)))
                        .bg(color(heat_level(count)))
                        .hover(|s| s.border_1().border_color(rgb(FG)))
                        .tooltip(move |_, cx| day_tip(&owner, date.clone(), count, cx)),
                ),
            );
        }
        grid = grid.child(column);
    }
    let mut legend = row().gap(px(4.)).child(label("Less", DIM, 11.));
    for i in 0..5 {
        legend = legend.child(div().size(px(10.)).rounded(px(2.)).bg(color(i)))
    }
    col()
        .gap(px(9.))
        .child(
            div()
                .id("profile-calendar")
                .overflow_x_scroll()
                .child(grid.flex_none().w(px(36. + columns as f32 * pitch))),
        )
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .child(label("Hover a day for commits", DIM, 12.))
                .child(legend.child(label("More", DIM, 11.))),
        )
}
#[derive(Debug)]
struct Sample {
    label: String,
    period: String,
    value: u64,
}
fn weekdays(days: &[(Date, u64)]) -> Vec<Sample> {
    let mut sums = [0; 7];
    for (date, n) in days {
        sums[date.weekday().number_days_from_monday() as usize] += n
    }
    sums.into_iter()
        .enumerate()
        .map(|(i, value)| Sample {
            label: WEEK[i].into(),
            period: format!("{} · 12 weeks", WEEK[i]),
            value,
        })
        .collect()
}
fn weeks(days: &[(Date, u64)]) -> Vec<Sample> {
    days.chunks(7)
        .map(|w| Sample {
            label: short(w[0].0),
            period: format!("{} – {}", short(w[0].0), short(w.last().unwrap().0)),
            value: w.iter().map(|(_, n)| n).sum(),
        })
        .collect()
}
fn months(data: &Snapshot) -> Vec<Sample> {
    let mut sums = BTreeMap::new();
    for (day, n) in &data.days {
        if let Some(key) = day.get(..7) {
            *sums.entry(key).or_insert(0u64) += n
        }
    }
    sums.into_iter()
        .rev()
        .take(12)
        .rev()
        .filter_map(|(key, value)| {
            let name = MONTHS.get(key.get(5..)?.parse::<usize>().ok()?.checked_sub(1)?)?;
            Some(Sample {
                label: name.to_string(),
                period: format!("{name} {}", &key[..4]),
                value,
            })
        })
        .collect()
}
fn metric(value: u64, caption: &str, detail: String, accent: settings::Accent) -> Div {
    row()
        .flex_wrap()
        .gap(px(10.))
        .child(
            label(number(value), FG, 27.)
                .line_height(px(34.))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(label(caption.to_owned(), MUTED, 13.))
        .child(div().flex_1())
        .when(!detail.is_empty(), |el| {
            el.child(label(detail, accent.light, 12.).font_weight(FontWeight::MEDIUM))
        })
}
fn plot(
    samples: Vec<Sample>,
    mode: Chart,
    width: f32,
    accent: settings::Accent,
    reduced: bool,
) -> Div {
    let line = mode == Chart::Trend;
    let unit = if mode == Chart::Months {
        "contributions"
    } else {
        "commits"
    };
    let values = samples.iter().map(|s| s.value).collect::<Vec<_>>();
    let total = values.iter().sum::<u64>();
    let peak = values.iter().copied().max().unwrap_or(0);
    let best = samples.iter().find(|s| s.value == peak);
    let headline = if total == 0 {
        "No activity in this period".to_owned()
    } else {
        let s = best.unwrap();
        format!(
            "Peak   {}   ·   {}",
            if mode == Chart::Weekdays {
                &s.label
            } else {
                &s.period
            },
            number(peak)
        )
    };
    let caption = match mode {
        Chart::Months => "contributions · 12 months",
        Chart::Weekdays => "commits · 12 weeks",
        _ => "commits · 12 weeks",
    };
    let mut labels = row();
    let mut targets = row().absolute().inset_0();
    let compact = width < 570.;
    for (i, s) in samples.iter().enumerate() {
        let is_peak = peak > 0 && s.value == peak;
        let show = !compact || samples.len() < 9 || i % 2 == 0;
        labels = labels.child(
            label(
                if show { s.label.clone() } else { String::new() },
                if is_peak { accent.light } else { DIM },
                11.,
            )
            .flex_1()
            .min_w_0()
            .text_center(),
        );
        let title = format!("{} · {} {unit}", s.period, number(s.value));
        let subtitle = if total > 0 {
            format!("{:.1}% of the period", 100. * s.value as f64 / total as f64)
        } else {
            String::new()
        };
        targets = targets.child(
            div()
                .id(("profile-sample", i))
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(6.))
                .hover(move |style| style.bg(tinted(accent.light, 17)))
                .tooltip(move |_, cx| {
                    cx.new(|_| ReviewTip(title.clone(), subtitle.clone(), FG))
                        .into()
                }),
        );
    }
    let mut graph = div().h(px(152.)).flex_none().relative();
    for i in 0..=4 {
        graph = graph.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(i as f32 * 31.))
                .h(px(1.))
                .bg(tinted(MUTED, if i == 0 { 54 } else { 23 })),
        )
    }
    let mut amounts = row().absolute().inset_0();
    for value in &values {
        let y = 124. * (*value as f32 / peak.max(1) as f32);
        amounts = amounts.child(
            div().relative().flex_1().min_w_0().h_full().child(
                label(
                    number(*value),
                    if peak == *value && peak > 0 {
                        accent.light
                    } else {
                        MUTED
                    },
                    11.,
                )
                .absolute()
                .bottom(px(y + 5.))
                .w_full()
                .text_center()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD),
            ),
        )
    }
    let ink = accent.light;
    let draw = div().absolute().inset_0().with_animation(
        ("profile-plot", mode as usize),
        Animation::new(std::time::Duration::from_millis(if reduced {
            1
        } else {
            240
        })),
        move |el, t| {
            let p = if reduced { 1. } else { t };
            let values = values.clone();
            el.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        if values.is_empty() || bounds.size.width < px(144.) {
                            return;
                        }
                        let step = f32::from(bounds.size.width) / values.len() as f32;
                        let h = f32::from(bounds.size.height);
                        let xy = |x, y| bounds.origin + point(px(x), px(y));
                        let rect = |x, y, w, h| Bounds::new(xy(x, y), size(px(w), px(h)));
                        let x = |i: usize| (i as f32 + 0.5) * step;
                        let y = |i: usize| {
                            let delay = i as f32 / values.len() as f32 * 0.24;
                            let rise =
                                1. - (1. - ((p - delay) / (1. - delay)).clamp(0., 1.)).powi(3);
                            h - 124. * rise * values[i] as f32 / peak.max(1) as f32
                        };
                        if line {
                            for area in [true, false] {
                                let mut path = if area {
                                    PathBuilder::fill()
                                } else {
                                    PathBuilder::stroke(px(2.2))
                                };
                                path.move_to(xy(x(0), y(0)));
                                for i in 1..values.len() {
                                    let mid = x(i) - step * 0.5;
                                    path.cubic_bezier_to(
                                        xy(x(i), y(i)),
                                        xy(mid, y(i - 1)),
                                        xy(mid, y(i)),
                                    )
                                }
                                if area {
                                    path.line_to(xy(x(values.len() - 1), h));
                                    path.line_to(xy(x(0), h));
                                    path.close()
                                }
                                if let Ok(path) = path.build() {
                                    if area {
                                        window.paint_path(path, fade(ink, 86, 2))
                                    } else {
                                        window.paint_path(path, rgb(ink))
                                    }
                                }
                            }
                        }
                        for (i, &v) in values.iter().enumerate() {
                            let best = peak == v && v > 0;
                            let (x, y) = (x(i), y(i));
                            if line {
                                if best {
                                    window.paint_quad(
                                        fill(rect(x - 9., y - 9., 18., 18.), tinted(ink, 42))
                                            .corner_radii(px(9.)),
                                    )
                                }
                                window.paint_quad(
                                    fill(rect(x - 4., y - 4., 8., 8.), rgb(ink))
                                        .corner_radii(px(4.)),
                                );
                                if !best {
                                    window.paint_quad(
                                        fill(rect(x - 2., y - 2., 4., 4.), rgb(BG))
                                            .corner_radii(px(2.)),
                                    )
                                }
                            } else if h - y > 0.1 {
                                let w = (step * 0.60).min(67.);
                                let left = x - w / 2.;
                                let radius = px(7f32.min((h - y) * 0.45));
                                window.paint_quad(
                                    fill(
                                        rect(left, y, w, h - y),
                                        if best {
                                            fade(ink, 255, 110)
                                        } else {
                                            fade(ink, 162, 28)
                                        },
                                    )
                                    .corner_radii(radius),
                                );
                                if h - y > 6. {
                                    window.paint_quad(
                                        fill(
                                            rect(left + 3., y, w - 6., 2.),
                                            tinted(ink, if best { 255 } else { 190 }),
                                        )
                                        .corner_radii(px(1.)),
                                    );
                                }
                            }
                        }
                    },
                )
                .size_full(),
            )
        },
    );
    let graph = graph
        .child(draw)
        .child(amounts.with_animation(
            ("profile-values", mode as usize),
            Animation::new(std::time::Duration::from_millis(if reduced {
                1
            } else {
                240
            })),
            |el, t| el.opacity(((t - 0.60) * 2.5).clamp(0., 1.)),
        ))
        .child(targets);
    col()
        .gap(px(10.))
        .child(metric(total, caption, headline, accent))
        .child(graph)
        .child(labels)
}

impl Board {
    pub(super) fn statistics(&self, room: f32, cx: &mut Context<Self>) -> Div {
        let state = &self.profile;
        let mode = state.chart;
        let accent = self.accent;
        let width = (room - 42.).max(200.);
        let commits = matches!(mode, Chart::Trend | Chart::Weekdays);
        let mut tabs = row().flex_wrap().gap(px(2.));
        for (kind, name) in [
            (Chart::Calendar, "Heatmap"),
            (Chart::Weekdays, "Weekdays"),
            (Chart::Trend, "Weekly trend"),
            (Chart::Months, "Months"),
        ] {
            let active = mode == kind;
            tabs = tabs.child(
                page_filter(name, active, accent)
                    .id(("stat-tab", kind as usize))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.profile.chart = kind;
                        if matches!(kind, Chart::Trend | Chart::Weekdays) {
                            b.load_profile_commits(false, cx)
                        }
                        cx.notify()
                    })),
            );
        }
        let busy = if commits {
            state.commits.loading
        } else {
            state.loading
        };
        let error = if commits {
            state.commits.error
        } else {
            state.error
        };
        let header = row()
            .flex_wrap()
            .justify_between()
            .gap(px(8.))
            .child(
                row().gap(px(6.)).child(heading("Activity")).child(
                    ghost()
                        .id("refresh-profile")
                        .px(px(6.))
                        .child(Refresh::new(busy))
                        .side_tip("profile-refresh", self, cx, || {
                            tooltip_label("Refresh profile", FG)
                        })
                        .on_click(cx.listener(|b, _, _, cx| b.load_profile(true, cx))),
                ),
            )
            .child(tabs);
        let mut panel = card().min_h(px(352.)).p(px(20.)).gap(px(16.)).child(header);
        if let Some(e) = error {
            panel = panel.child(retry_row("profile-retry", e, cx, |b, cx| {
                b.load_profile(true, cx)
            }))
        }
        let loading = || {
            col()
                .h(px(206.))
                .justify_center()
                .items_center()
                .when(busy, |el| el.child(motion::activity("Loading activity…")))
        };
        if commits {
            let days = &state.commits.days;
            if days.is_empty() {
                return panel.child(loading());
            }
            let samples = if mode == Chart::Trend {
                weeks(days)
            } else {
                weekdays(days)
            };
            let first = days.first().unwrap().0;
            let last = days.last().unwrap().0;
            return panel
                .child(plot(samples, mode, width, accent, cx.reduce_motion()))
                .child(
                    row()
                        .justify_between()
                        .flex_wrap()
                        .child(label(
                            format!("{} – {} · UTC", short(first), short(last)),
                            DIM,
                            11.,
                        ))
                        .child(label(
                            if mode == Chart::Trend {
                                "Each point covers seven days"
                            } else {
                                "Each weekday occurs 12 times"
                            },
                            DIM,
                            11.,
                        )),
                );
        }
        let Some(data) = &state.snapshot else {
            return panel.child(loading());
        };
        if mode == Chart::Months {
            return panel
                .child(plot(months(data), mode, width, accent, cx.reduce_motion()))
                .child(label(
                    "The latest month includes contributions through today.",
                    DIM,
                    11.,
                ));
        }
        let (current, best) = streaks(&data.days);
        let active = data.days.values().filter(|n| **n > 0).count();
        let body = col()
            .gap(px(15.))
            .child(metric(
                data.days.values().sum(),
                "contributions · 365 days",
                format!("{active} active days"),
                accent,
            ))
            .child(calendar(data, width, accent, cx))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(10.))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt(px(12.))
                    .child(label("Current streak", MUTED, 12.))
                    .child(label(format!("{current}d"), FG, 13.).font_weight(FontWeight::SEMIBOLD))
                    .child(div().w(px(1.)).h(px(12.)).bg(rgb(CONTROL_LINE)))
                    .child(label("Longest streak", MUTED, 12.))
                    .child(label(format!("{best}d"), FG, 13.).font_weight(FontWeight::SEMIBOLD)),
            );
        panel.child(motion::reveal(body))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weekdays_are_monday_first_and_weekly_totals_match() {
        let start = OffsetDateTime::UNIX_EPOCH.date();
        let days = (0..84)
            .map(|i| (start + Duration::days(i), if i % 7 == 0 { 3 } else { 0 }))
            .collect::<Vec<_>>();
        let w = weekdays(&days);
        assert_eq!(w[3].label, "Thu");
        assert_eq!(w[3].value, 36);
        assert_eq!(weeks(&days).len(), 12);
        assert!(weeks(&days).iter().all(|s| s.value == 3));
    }
    #[test]
    fn months_are_chronological_and_streaks_reset() {
        let today = OffsetDateTime::UNIX_EPOCH;
        let mut data = Snapshot {
            days: BTreeMap::new(),
            updated: 0,
            login: "me".into(),
        };
        for i in 0..365 {
            data.days.insert(
                (start(today.date()) + Duration::days(i)).to_string(),
                if i == 362 { 0 } else { 1 },
            );
        }
        assert_eq!(streaks(&data.days), (2, 362));
        let m = months(&data);
        assert_eq!(m.len(), 12);
        assert_eq!(m[0].period, "Feb 1969");
        assert_eq!(m[11].value, 1);
    }
}
