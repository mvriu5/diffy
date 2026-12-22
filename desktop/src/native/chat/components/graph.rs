use super::*;
use gpui::{PathBuilder, canvas, fill, linear_color_stop, linear_gradient, point, relative};

pub(super) const COLORS: [u32; 8] = [
    0x65aaff, 0xb394ff, 0xffa65b, GREEN, 0xff83bc, 0xffde62, 0x79c0ff, 0xff7b72,
];
#[derive(Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Line,
    Area,
    Bar,
    Stacked,
    Waterfall,
    Step,
    Heatmap,
    Scatter,
    Pie,
    Donut,
}
#[derive(Deserialize, Clone)]
struct Series {
    label: String,
    values: Vec<f64>,
}
#[derive(Deserialize)]
pub(super) struct Graph {
    #[serde(default)]
    kind: Kind,
    labels: Vec<String>,
    series: Vec<Series>,
    #[serde(default)]
    unit: String,
}
fn number(v: f64) -> String {
    if v.abs() >= 1e6 || (v != 0. && v.abs() < 0.001) {
        format!("{v:.2e}")
    } else {
        format!("{v:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}
fn fade(c: u32, start: u8, end: u8) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(tinted(c, start), 0.),
        linear_color_stop(tinted(c, end), 1.),
    )
}
impl Graph {
    fn radial(&self) -> bool {
        matches!(self.kind, Kind::Pie | Kind::Donut)
    }
    pub(super) fn valid(&self) -> bool {
        let n = self.labels.len();
        (2..=64).contains(&n)
            && self.unit.len() <= 24
            && self.labels.iter().all(|l| named(l))
            && (1..=4).contains(&self.series.len())
            && (self.kind != Kind::Waterfall || self.series.len() == 1)
            && self.series.iter().all(|s| {
                named(&s.label)
                    && s.values.len() == n
                    && s.values
                        .iter()
                        .all(|v| v.abs() <= 1e15 && (*v == 0. || v.abs() >= 1e-15))
            })
            && (!self.radial()
                || (n <= 8
                    && self.series.len() == 1
                    && self.series[0].values.iter().all(|v| *v >= 0.)
                    && self.series[0].values.iter().sum::<f64>() > 0.))
    }
    fn range(&self) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        if self.kind == Kind::Waterfall {
            let mut total = 0.;
            for value in &self.series[0].values {
                total += value;
                lo = lo.min(total).min(0.);
                hi = hi.max(total).max(0.);
            }
            return if lo == hi { (0., 1.) } else { (lo, hi) };
        }
        for i in 0..self.labels.len() {
            let (mut neg, mut pos) = (0., 0.);
            for s in &self.series {
                let v = s.values[i];
                if self.kind == Kind::Stacked {
                    neg += v.min(0.);
                    pos += v.max(0.);
                } else {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            if self.kind == Kind::Stacked {
                lo = lo.min(neg);
                hi = hi.max(pos);
            }
        }
        if !matches!(
            self.kind,
            Kind::Line | Kind::Scatter | Kind::Step | Kind::Heatmap
        ) {
            lo = lo.min(0.);
            hi = hi.max(0.);
        }
        if hi == lo {
            if hi == 0. {
                return (0., 1.);
            }
            let margin = hi.abs() * 0.1;
            return (lo - margin, hi + margin);
        }
        (lo, hi)
    }
    fn pie(&self) -> Div {
        let s = &self.series[0];
        let total = s.values.iter().sum::<f64>();
        let mut legend = stack().flex_1().min_w(px(125.));
        let mut arcs = vec![];
        let mut a = -std::f32::consts::FRAC_PI_2;
        for (i, v) in s.values.iter().enumerate() {
            let part = v / total;
            legend = legend.child(
                line()
                    .child(dot(COLORS[i]))
                    .child(title(self.labels[i].clone()))
                    .child(label(format!("{}{}", number(*v), self.unit), FG, 12.))
                    .child(label(format!("{:.1}%", part * 100.), MUTED, 11.)),
            );
            let end = a + std::f32::consts::TAU * part as f32;
            if end > a {
                arcs.push((a, end, COLORS[i]));
            }
            a = end;
        }
        let ring = self.kind == Kind::Donut;
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let center = bounds.center();
                let r = f32::from(bounds.size.width.min(bounds.size.height)) * 0.49;
                for &(start, end, c) in &arcs {
                    let gap = if arcs.len() == 1 {
                        0.
                    } else {
                        0.014_f32.min((end - start) * 0.1)
                    };
                    let count = ((end - start) * 24.).ceil() as usize;
                    let at = |i: usize, r: f32| {
                        let a = start + gap + (end - start - 2. * gap) * i as f32 / count as f32;
                        center + point(px(a.cos() * r), px(a.sin() * r))
                    };
                    let mut path = PathBuilder::fill();
                    path.move_to(at(0, r));
                    for i in 1..=count {
                        path.line_to(at(i, r));
                    }
                    if ring {
                        for i in (0..=count).rev() {
                            path.line_to(at(i, r * 0.68));
                        }
                    } else {
                        path.line_to(center);
                    }
                    path.close();
                    if let Ok(p) = path.build() {
                        window.paint_path(p, rgb(c));
                    }
                }
            },
        )
        .size_full();
        tile()
            .child(
                line()
                    .child(title(s.label.clone()))
                    .child(badge(format!("Σ {}{}", number(total), self.unit), MUTED)),
            )
            .child(
                line()
                    .flex_wrap()
                    .justify_center()
                    .child(div().relative().size(px(152.)).child(plot).when(ring, |d| {
                        d.child(
                            row().absolute().inset_0().justify_center().child(
                                label(number(total), FG, 16.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .max_w(px(88.))
                                    .truncate(),
                            ),
                        )
                    }))
                    .child(legend),
            )
    }
    pub(super) fn render(&self, b: &Board, key: &str, cx: &mut Context<Board>) -> Div {
        if self.radial() {
            return self.pie();
        }
        let n = self.labels.len();
        let selected = b
            .conversation()
            .inspector
            .graph_cursor
            .as_ref()
            .filter(|(k, i)| k == key && *i < n)
            .map(|(_, i)| *i);
        let active = selected.unwrap_or(n - 1);
        // Keep the plot stationary as the hovered label and values change.
        let mut legend = line().flex_wrap().gap(px(12.));
        for (j, s) in self.series.iter().enumerate() {
            legend = legend.child(
                stack()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(106.))
                    .max_w_full()
                    .child(
                        line()
                            .child(dot(COLORS[j]))
                            .child(label(s.label.clone(), MUTED, 12.).min_w_0().truncate()),
                    )
                    .child(
                        label(format!("{}{}", s.values[active], self.unit), FG, 16.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
            );
        }
        let legend = stack()
            .child(label(self.labels[active].clone(), MUTED, 12.).truncate())
            .child(legend);
        let (lo, hi) = self.range();
        let mut axis = col()
            .items_end()
            .justify_between()
            .h(px(174.))
            .max_w(px(68.));
        if self.kind == Kind::Heatmap {
            axis = axis.justify_around();
            for (j, s) in self.series.iter().enumerate() {
                axis = axis.child(label(s.label.clone(), COLORS[j], 11.).truncate());
            }
        } else {
            for i in 0..=4 {
                axis = axis
                    .child(label(number(hi - (hi - lo) * i as f64 / 4.), MUTED, 11.).truncate());
            }
        }
        let series = self.series.clone();
        let kind = self.kind;
        let bars = matches!(
            kind,
            Kind::Bar | Kind::Stacked | Kind::Waterfall | Kind::Heatmap
        );
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                if w < 2. || h < 2. {
                    return;
                }
                let pos = |x, y| bounds.origin + point(px(x), px(y));
                let rect = |x, y, w, h| Bounds::new(pos(x, y), size(px(w), px(h)));
                let step = w / n as f32;
                let x = |i: usize| {
                    if bars {
                        step * (i as f32 + 0.5)
                    } else {
                        (w - 8.).max(0.) * i as f32 / (n - 1) as f32 + 4.
                    }
                };
                let y = |v: f64| ((hi - v) / (hi - lo)) as f32 * h;
                if kind == Kind::Heatmap {
                    let row_height = h / series.len() as f32;
                    let gap = (step * 0.1).min(3.);
                    for (j, s) in series.iter().enumerate() {
                        for (i, &v) in s.values.iter().enumerate() {
                            let alpha = 35. + 200. * ((v - lo) / (hi - lo));
                            let cell = rect(
                                i as f32 * step + gap / 2.,
                                j as f32 * row_height + 2.,
                                step - gap,
                                row_height - 4.,
                            );
                            window.paint_quad(
                                fill(cell, tinted(COLORS[j], alpha as u8))
                                    .corner_radii(px((step * 0.25).min(6.))),
                            );
                            if selected == Some(i) {
                                window.paint_quad(fill(
                                    rect(
                                        i as f32 * step + gap / 2.,
                                        j as f32 * row_height + 2.,
                                        step - gap,
                                        2.,
                                    ),
                                    rgb(FG),
                                ));
                            }
                        }
                    }
                    return;
                }
                for i in 0..=4 {
                    window.paint_quad(fill(rect(0., h * i as f32 / 4., w, 1.), rgb(LINE)));
                }
                if lo < 0. && hi > 0. {
                    window.paint_quad(fill(rect(0., y(0.), w, 1.), tinted(MUTED, 130)));
                }
                if let Some(i) = selected {
                    if bars {
                        window.paint_quad(
                            fill(rect(i as f32 * step, 0., step, h), tinted(MUTED, 18))
                                .corner_radii(px(5.)),
                        );
                    } else {
                        window.paint_quad(fill(rect(x(i), 0., 1., h), tinted(MUTED, 130)));
                    }
                }
                let mut stacks = vec![[0.; 2]; n];
                for (j, s) in series.iter().enumerate() {
                    let c = COLORS[j];
                    let at = |i: usize| pos(x(i), y(s.values[i]));
                    if bars {
                        let count = if kind == Kind::Bar { series.len() } else { 1 };
                        let width = (step * 0.76 / count as f32).min(42.);
                        let mut total = 0.;
                        for (i, &v) in s.values.iter().enumerate() {
                            let mut base = 0.;
                            let mut color = c;
                            let mut left = x(i) - width * count as f32 / 2.;
                            if kind == Kind::Waterfall {
                                base = total;
                                total += v;
                                color = if v < 0. { RED } else { GREEN };
                                if i + 1 < n {
                                    window.paint_quad(fill(
                                        rect(x(i), y(total), step, 1.),
                                        tinted(MUTED, 140),
                                    ));
                                }
                            } else if kind == Kind::Stacked {
                                let sum = &mut stacks[i][usize::from(v < 0.)];
                                base = *sum;
                                *sum += v;
                            } else {
                                left += width * j as f32;
                            }
                            if v == 0. {
                                continue;
                            }
                            let height = (y(base) - y(base + v)).abs();
                            let bw = width - (width * 0.12).min(2.);
                            window.paint_quad(
                                fill(
                                    rect(left, y(base).min(y(base + v)), bw, height),
                                    fade(color, 245, 155),
                                )
                                .corner_radii(px(4_f32.min(bw / 2.).min(height / 2.))),
                            );
                        }
                        continue;
                    }
                    if kind != Kind::Scatter {
                        if kind == Kind::Area {
                            let mut area = PathBuilder::fill();
                            area.move_to(pos(x(0), y(0.)));
                            for i in 0..n {
                                area.line_to(at(i));
                            }
                            area.line_to(pos(x(n - 1), y(0.)));
                            area.close();
                            if let Ok(p) = area.build() {
                                window.paint_path(p, fade(c, 60, 3));
                            }
                        }
                        let mut stroke = PathBuilder::stroke(px(2.4));
                        stroke.move_to(at(0));
                        for i in 1..n {
                            if kind == Kind::Step {
                                stroke.line_to(pos(x(i), y(s.values[i - 1])));
                            }
                            stroke.line_to(at(i));
                        }
                        if let Ok(p) = stroke.build() {
                            window.paint_path(p, rgb(c));
                        }
                    }
                    for (i, &value) in s.values.iter().take(n).enumerate() {
                        if kind == Kind::Scatter || i == active || n <= 6 {
                            let radius = if i == active { 4. } else { 2.6 };
                            for (r, color) in [(radius + 1.5, SURFACE), (radius, c)] {
                                window.paint_quad(
                                    fill(rect(x(i) - r, y(value) - r, r * 2., r * 2.), rgb(color))
                                        .corner_radii(px(r)),
                                );
                            }
                        }
                    }
                }
            },
        )
        .size_full();
        let mut hits = row().absolute().inset_0();
        for i in 0..n {
            let k = key.to_owned();
            let fraction = if bars {
                1. / n as f32
            } else {
                (if i == 0 || i == n - 1 { 0.5 } else { 1. }) / (n - 1) as f32
            };
            hits = hits.child(
                div()
                    .id(element_id(&format!("{key}-point-{i}")))
                    .h_full()
                    .w(relative(fraction))
                    .on_hover(cx.listener(move |b, inside: &bool, _, cx| {
                        let cursor = &mut b.chat_mut().inspector.graph_cursor;
                        if *inside {
                            *cursor = Some((k.clone(), i));
                        } else if cursor.as_ref() == Some(&(k.clone(), i)) {
                            *cursor = None;
                        }
                        cx.notify();
                    })),
            );
        }
        let mut ticks = div().relative().h(px(20.));
        for (i, text) in self.labels.iter().take(n).enumerate() {
            if n <= 5 || i == 0 || i == n - 1 || i == n / 2 {
                let center = if bars {
                    (i as f32 + 0.5) / n as f32
                } else {
                    i as f32 / (n - 1) as f32
                };
                let width = if n <= 5 { 1. / n as f32 } else { 0.29 };
                let left = (center - width * 0.5).clamp(0., 1. - width);
                let tick = label(text.clone(), MUTED, 11.)
                    .truncate()
                    .absolute()
                    .left(relative(left))
                    .w(relative(width));
                ticks = ticks.child(if center < width * 0.5 {
                    tick
                } else if center > 1. - width * 0.5 {
                    tick.text_right()
                } else {
                    tick.text_center()
                });
            }
        }
        tile().gap(px(12.)).child(legend).child(
            line().items_start().child(axis).child(
                stack()
                    .flex_1()
                    .pt(px(7.))
                    .child(
                        div()
                            .relative()
                            .h(px(160.))
                            .child(plot)
                            .when(!cx.reduce_motion(), |el| {
                                use gpui::AnimationExt;
                                let at = motion::entrance();
                                el.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .top_0()
                                        .bottom_0()
                                        .bg(rgb(SURFACE))
                                        .with_animation(
                                            element_id(&format!("plot-{key}")),
                                            gpui::Animation::new(std::time::Duration::from_millis(
                                                440,
                                            )),
                                            move |el, t| el.w(relative((1. - at(t)).powi(3))),
                                        ),
                                )
                            })
                            .child(hits),
                    )
                    .child(ticks),
            ),
        )
    }
}

#[test]
fn domains_include_signed_stacks_and_intermediate_totals() {
    let mut g:Graph=serde_json::from_value(json!({"kind":"stacked","labels":["A","B","C"],"series":[{"label":"A","values":[5,-9,6]},{"label":"B","values":[2,-3,-4]}]})).unwrap();
    assert_eq!(g.range(), (-12., 7.));
    g.kind = Kind::Waterfall;
    assert!(!g.valid());
    g.series.pop();
    assert_eq!(g.range(), (-4., 5.));
    g.kind = Kind::Line;
    for v in [-7., 0., 12.] {
        g.series[0].values.fill(v);
        let (lo, hi) = g.range();
        assert!(lo <= v && hi >= v && hi > lo);
    }
}
