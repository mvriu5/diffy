use super::*;
use api::media_fetch::{self, Source};
use image::{AnimationDecoder, Frame, ImageFormat, ImageReader};
use std::{
    io::Cursor,
    sync::atomic::{AtomicU64, Ordering},
};
static FRAME: AtomicU64 = AtomicU64::new(1);
type Gallery = Arc<Vec<Source>>;
const MEMORY: usize = 64 * 1024 * 1024;
const INVALID: &str = "Unsupported or damaged image";
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_and_full_image() {
        let img = image::DynamicImage::new_rgba8(1400, 800);
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        let data = encoded(buf.into_inner()).unwrap();
        let preview = decode(data.clone(), false, false).unwrap();
        let full = decode(data, true, false).unwrap();
        assert!(preview.cost < full.cost);
        assert_eq!(full.image.as_bytes(0).unwrap().len(), 1400 * 800 * 4);
        assert!(encoded(b"<svg></svg>".to_vec()).is_err());
    }
    #[test]
    fn gif_animation_is_opt_in() {
        let mut bytes = Vec::new();
        let frame = Frame::new(image::RgbaImage::new(4, 4));
        image::codecs::gif::GifEncoder::new(&mut bytes)
            .encode_frames([frame.clone(), frame])
            .unwrap();
        let data = encoded(bytes).unwrap();
        assert_eq!(
            decode(data.clone(), false, false)
                .unwrap()
                .image
                .frame_count(),
            1
        );
        assert_eq!(decode(data, false, true).unwrap().image.frame_count(), 2);
    }
    #[test]
    fn external_download_requires_consent() {
        let mut state = State::default();
        let prefs = preferences::Preferences::default();
        let src = Source::parse("https://cdn.example.org/file.png", "a/b", "").unwrap();
        assert!(!state.permitted(&src, &prefs));
        let local = Source::parse("img.png", "a/b", "main").unwrap();
        let gallery = Arc::new(vec![local, src.clone()]);
        let viewer = Viewer::new(gallery, 1);
        assert!(!state.permitted(viewer.source(), &prefs));
        state.allowed.insert(src.clone());
        assert!(state.permitted(&src, &prefs));
        assert!(
            state.permitted(
                &Source::parse(
                    "https://github.com/user-attachments/assets/1234-abcd",
                    "",
                    ""
                )
                .unwrap(),
                &prefs
            )
        );
    }
}

struct Picture {
    image: Arc<gpui::RenderImage>,
    mist: Option<Arc<gpui::RenderImage>>,
    original: Arc<gpui::Image>,
    width: f32,
    height: f32,
    cost: usize,
    last: Arc<AtomicU64>,
}
fn decode(original: Arc<gpui::Image>, full: bool, animate: bool) -> Result<Picture> {
    let bytes = original.bytes();
    let fmt = image::guess_format(bytes).map_err(|_| INVALID)?;
    if !matches!(
        fmt,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return Err(INVALID);
    }
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), fmt)
        .into_dimensions()
        .map_err(|_| INVALID)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w as u64 * h as u64 > 16_000_000 {
        return Err("Image resolution too large");
    }
    let mut frames = vec![];
    let mut cost = bytes.len();
    let mut append = |frame: Frame| {
        let delay = frame.delay();
        let mut pixels = if !full && (w > 1200 || h > 720) {
            image::DynamicImage::ImageRgba8(frame.into_buffer())
                .thumbnail(1200, 720)
                .into_rgba8()
        } else {
            frame.into_buffer()
        };
        cost += pixels.len();
        for px in pixels.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        frames.push(Frame::from_parts(pixels, 0, 0, delay));
    };
    if fmt == ImageFormat::Gif && animate {
        let pixels = w as usize * h as usize;
        let max = (12_000_000 / pixels).clamp(1, 150);
        let mut iter = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(|_| INVALID)?
            .into_frames();
        for frame in iter.by_ref().take(max) {
            append(frame.map_err(|_| INVALID)?);
        }
        if iter.next().is_some() {
            frames.truncate(1);
        }
    } else {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), fmt);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        append(Frame::new(
            reader.decode().map_err(|_| INVALID)?.into_rgba8(),
        ));
    }
    if frames.is_empty() {
        return Err(INVALID);
    }
    let mist = if !full && frames.len() == 1 {
        let small = image::imageops::thumbnail(
            frames[0].buffer(),
            (w / 8).clamp(1, 72),
            (h / 8).clamp(1, 72),
        );
        cost += small.len();
        Some(Arc::new(gpui::RenderImage::new([Frame::new(small)])))
    } else {
        None
    };
    Ok(Picture {
        mist,
        image: Arc::new(gpui::RenderImage::new(frames)),
        original,
        width: w as f32,
        height: h as f32,
        cost,
        last: Arc::new(AtomicU64::new(FRAME.load(Ordering::Relaxed))),
    })
}
fn encoded(bytes: Vec<u8>) -> Result<Arc<gpui::Image>> {
    let format = match image::guess_format(&bytes) {
        Ok(ImageFormat::Png) => gpui::ImageFormat::Png,
        Ok(ImageFormat::Jpeg) => gpui::ImageFormat::Jpeg,
        Ok(ImageFormat::WebP) => gpui::ImageFormat::Webp,
        Ok(ImageFormat::Gif) => gpui::ImageFormat::Gif,
        _ => return Err(INVALID),
    };
    Ok(Arc::new(gpui::Image::from_bytes(format, bytes)))
}

pub(super) struct Viewer {
    gallery: Gallery,
    index: usize,
    zoom: f32,
    offset: gpui::Point<gpui::Pixels>,
    drag: Option<gpui::Point<gpui::Pixels>>,
    message: String,
}
impl Viewer {
    fn source(&self) -> &Source {
        &self.gallery[self.index]
    }
    fn new(gallery: Gallery, index: usize) -> Self {
        Self {
            gallery,
            index,
            zoom: 1.,
            offset: Default::default(),
            drag: None,
            message: String::new(),
        }
    }
}
#[derive(Default)]
pub(super) struct State {
    previews: HashMap<Source, Result<Picture>>,
    full: Option<(Source, Result<Picture>)>,
    pending: HashSet<(Source, bool)>,
    allowed: HashSet<Source>,
    pub viewer: Option<Viewer>,
    generation: usize,
    disk: Option<u64>,
    clearing: bool,
}
impl State {
    pub fn next_frame(&self) {
        FRAME.fetch_add(1, Ordering::Relaxed);
    }
    fn permitted(&self, s: &Source, p: &preferences::Preferences) -> bool {
        self.allowed.contains(s)
            || if s.github {
                p.github_images
            } else {
                p.external_images
            }
    }
    fn insert(&mut self, source: Source, picture: Result<Picture>, cx: &mut Context<Board>) {
        let mut size = self
            .previews
            .values()
            .filter_map(|v| v.as_ref().ok())
            .map(|p| p.cost)
            .sum::<usize>()
            + picture.as_ref().map_or(0, |p| p.cost);
        while size > MEMORY {
            let Some(old) = self
                .previews
                .iter()
                .filter_map(|(s, p)| p.as_ref().ok().map(|p| (s, p.last.load(Ordering::Relaxed))))
                .min_by_key(|(_, t)| *t)
                .map(|(s, _)| s.clone())
            else {
                break;
            };
            // Keep visible previews resident. Avoid cycling through a gallery larger than the budget.
            if self.previews[&old]
                .as_ref()
                .is_ok_and(|p| p.last.load(Ordering::Relaxed) == FRAME.load(Ordering::Relaxed))
            {
                self.previews.insert(source, Err("Preview cache full"));
                return;
            }
            if let Some(Ok(p)) = self.previews.remove(&old) {
                size -= p.cost;
                cx.drop_image(p.image, None);
            }
        }
        self.previews.insert(source, picture);
    }
    fn close(&mut self, cx: &mut Context<Board>) {
        self.viewer = None;
        if let Some((_, Ok(p))) = self.full.take() {
            cx.drop_image(p.image, None);
        }
    }
}

impl Board {
    pub(super) fn reset_media(&mut self, cx: &mut Context<Self>) {
        self.media.close(cx);
        for p in self.media.previews.drain().filter_map(|(_, p)| p.ok()) {
            cx.drop_image(p.image, None);
        }
        self.media.allowed.clear();
        self.media.pending.clear();
        self.media.generation += 1;
    }
    pub(super) fn check_disk(&mut self, clear: bool, cx: &mut Context<Self>) {
        if self.media.clearing {
            return;
        }
        if clear {
            self.reset_media(cx);
            self.media.clearing = true;
        }
        let generation = self.media.generation;
        let task = cx.background_spawn(async move { media_fetch::disk_size(clear) });
        cx.spawn(async move |this, cx| {
            let bytes = task.await;
            let _ = this.update(cx, |b, cx| {
                if !clear && generation != b.media.generation {
                    return;
                }
                b.media.disk = bytes;
                if clear {
                    b.media.clearing = false;
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn cache_control(&self, cx: &mut Context<Self>) -> Div {
        let size = self.media.disk.map_or_else(
            || "Image cache".to_owned(),
            |v| format!("Image cache · {:.1} MB", v as f64 / 1048576.),
        );
        preferences::pref_row(&size).child(
            ghost()
                .child(if self.media.clearing {
                    "Clearing …"
                } else {
                    "Clear cache"
                })
                .id("clear-images")
                .on_click(cx.listener(|b, _, _, cx| b.check_disk(true, cx))),
        )
    }
    fn load_picture(&mut self, s: Source, full: bool, cx: &mut Context<Self>) {
        let Some(api) = self.api.clone() else { return };
        if self.media.clearing
            || !self.media.permitted(&s, &self.preferences)
            || self.media.pending.len() >= 3
        {
            return;
        }
        if full {
            if self.media.viewer.as_ref().is_none_or(|v| v.source() != &s)
                || self.media.full.is_some()
            {
                return;
            }
        } else if self.media.previews.contains_key(&s) || self.media.viewer.is_some() {
            return;
        }
        if !self.media.pending.insert((s.clone(), full)) {
            return;
        }
        let generation = self.media.generation;
        let started = media_fetch::epoch();
        let animate = self.preferences.animate_gifs;
        let source = s.clone();
        let existing = self
            .media
            .previews
            .get(&s)
            .and_then(|v| v.as_ref().ok())
            .map(|p| p.original.clone());
        let task = cx.background_spawn(async move {
            if let Some(original) = existing {
                return decode(original, full, animate);
            }
            let (bytes, cache) = api.image_bytes(&source)?;
            let picture = decode(encoded(bytes)?, full, animate)?;
            if cache {
                media_fetch::store(&source, picture.original.bytes(), started);
            }
            Ok(picture)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                if generation != b.media.generation {
                    return;
                }
                b.media.pending.remove(&(s.clone(), full));
                if full {
                    if b.media.viewer.as_ref().is_some_and(|v| v.source() == &s) {
                        b.media.full = Some((s, result));
                    }
                } else {
                    b.media.insert(s, result, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn image_placeholder(
        &self,
        id: String,
        s: &Source,
        full: bool,
        error: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let source = s.clone();
        if error.is_some() || !self.media.permitted(s, &self.preferences) {
            return row()
                .p(px(12.))
                .gap(px(8.))
                .justify_center()
                .flex_wrap()
                .child(
                    label(
                        format!(
                            "{} · {}",
                            error.unwrap_or(if s.github {
                                "GitHub image"
                            } else {
                                "External image"
                            }),
                            s.url.host_str().unwrap_or("")
                        ),
                        MUTED,
                        12.,
                    )
                    .truncate(),
                )
                .child(
                    button(if error.is_some() {
                        "Retry"
                    } else {
                        "Load image"
                    })
                    .id(gpui::SharedString::from(id))
                    .on_click(cx.listener(move |b, _, _, cx| {
                        b.media.allowed.insert(source.clone());
                        if full {
                            b.media.full = None;
                        } else {
                            b.media.previews.remove(&source);
                        }
                        b.load_picture(source.clone(), full, cx);
                        cx.notify()
                    })),
                );
        }
        let mut placeholder = col()
            .justify_center()
            .items_center()
            .h(px(110.))
            .child(motion::loading(bone(130., 14.)));
        if (full || (self.media.viewer.is_none() && self.panel.is_empty()))
            && !self.media.pending.contains(&(source.clone(), full))
            && self.media.pending.len() < 3
            && !self.media.clearing
        {
            let weak = cx.weak_entity();
            placeholder = placeholder.relative().child(
                gpui::canvas(
                    move |bounds, window, cx| {
                        if bounds.intersects(&window.content_mask().bounds) {
                            cx.defer(move |cx| {
                                let _ = weak.update(cx, |b, cx| b.load_picture(source, full, cx));
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        }
        placeholder
    }
    pub(super) fn inline_image(
        &self,
        id: String,
        gallery: Gallery,
        index: usize,
        alt: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = &gallery[index];
        let base = col()
            .flex_none()
            .mt(px(8.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(SURFACE));
        match self.media.previews.get(s) {
            Some(Ok(p)) => {
                let last = p.last.clone();
                let height = p.height.min(360.);
                let title = alt.to_owned();
                base.child(
                    row()
                        .h(px(height))
                        .relative()
                        .child(
                            gpui::canvas(
                                move |bounds, w, _| {
                                    if bounds.intersects(&w.content_mask().bounds) {
                                        last.store(
                                            FRAME.load(Ordering::Relaxed),
                                            Ordering::Relaxed,
                                        );
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .justify_center()
                        .id(gpui::SharedString::from(id.clone()))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(
                            img(p.image.clone())
                                .id(gpui::SharedString::from(format!("preview-{id}")))
                                .size_full()
                                .max_w(px(p.width)),
                        )
                        .when_some(p.mist.clone(), |el, mist| {
                            use gpui::AnimationExt;
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .child(img(mist).size_full().max_w(px(p.width)))
                                    .with_animation(
                                        "sharpen",
                                        gpui::Animation::new(std::time::Duration::from_millis(200)),
                                        |el, t| el.opacity(1. - t),
                                    ),
                            )
                        })
                        .side_tip(format!("image-{id}"), self, cx, || {
                            tooltip_label("Open image", FG).when(!title.is_empty(), |el| {
                                el.child(label(title, MUTED, 12.).whitespace_normal())
                            })
                        })
                        .on_click(cx.listener(move |b, _, _, cx| {
                            b.media.viewer = Some(Viewer::new(gallery.clone(), index));
                            cx.notify()
                        })),
                )
            }
            other => base.child(self.image_placeholder(
                id,
                s,
                false,
                other.and_then(|v| v.as_ref().err().copied()),
                cx,
            )),
        }
    }
    pub(super) fn image_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(v) = self.media.viewer.as_mut() else {
            return;
        };
        match key {
            "escape" => self.media.close(cx),
            "left" | "right" => {
                let n = v.gallery.len();
                let next = (v.index + if key == "left" { n - 1 } else { 1 }) % n;
                let gallery = v.gallery.clone();
                self.media.close(cx);
                self.media.viewer = Some(Viewer::new(gallery, next));
            }
            "+" | "=" => v.zoom = (v.zoom * 1.25).min(8.),
            "-" => v.zoom = (v.zoom / 1.25).max(0.25),
            "0" => {
                v.zoom = 1.;
                v.offset = Default::default();
            }
            _ => return,
        }
        cx.notify()
    }
    fn save_image(&mut self, image: Arc<gpui::Image>, cx: &mut Context<Self>) {
        let ext = match image.format() {
            gpui::ImageFormat::Jpeg => "jpg",
            gpui::ImageFormat::Gif => "gif",
            gpui::ImageFormat::Webp => "webp",
            _ => "png",
        };
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            return;
        };
        let picker = cx.prompt_for_new_path(&dir, Some(&format!("gitboard-image.{ext}")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let saved = cx
                .background_spawn(async move {
                    use std::io::Write;
                    std::fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(path)
                        .and_then(|mut file| file.write_all(image.bytes()))
                        .is_ok()
                })
                .await;
            let _ = this.update(cx, |b, cx| {
                if let Some(v) = b.media.viewer.as_mut() {
                    v.message = if saved {
                        "Saved"
                    } else {
                        "Choose a new filename"
                    }
                    .into();
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn lightbox(
        &self,
        size: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let v = self.media.viewer.as_ref()?;
        let s = v.source();
        let mut head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(6.))
            .p(px(12.))
            .bg(rgb(BG));
        for (id, title) in [
            ("left", "←"),
            ("right", "→"),
            ("-", "−"),
            ("0", "Fit"),
            ("+", "+"),
        ] {
            if v.gallery.len() == 1 && matches!(id, "left" | "right") {
                continue;
            }
            head = head.child(
                ghost()
                    .child(title)
                    .id(gpui::SharedString::from(format!("lightbox-{id}")))
                    .on_click(cx.listener(move |b, _, _, cx| b.image_key(id, cx))),
            );
        }
        head = head
            .child(label(
                format!(
                    "{} / {}  ·  {:.0}%",
                    v.index + 1,
                    v.gallery.len(),
                    v.zoom * 100.
                ),
                MUTED,
                12.,
            ))
            .child(div().flex_1())
            .child(label(v.message.clone(), MUTED, 12.));
        let mut stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .justify_center()
            .items_center()
            .overflow_hidden();
        if let Some((_, Ok(p))) = &self.media.full {
            let copy = p.original.clone();
            let save = copy.clone();
            head = head
                .child(ghost().id("copy-image").child("Copy").on_click(cx.listener(
                    move |b, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&copy));
                        if let Some(v) = b.media.viewer.as_mut() {
                            v.message = "Copied".into();
                        }
                        cx.notify()
                    },
                )))
                .child(
                    ghost()
                        .id("save-image")
                        .child("Save")
                        .on_click(cx.listener(move |b, _, _, cx| b.save_image(save.clone(), cx))),
                );
            let w = f32::from(size.width);
            let h = (f32::from(size.height) - 60.).max(40.);
            let factor = ((w - 36.) / p.width).min((h - 36.) / p.height).min(1.) * v.zoom;
            let width = p.width * factor;
            let height = p.height * factor;
            stage = stage
                .child(
                    img(p.image.clone())
                        .id("full-image")
                        .absolute()
                        .left(px((w - width) / 2.) + v.offset.x)
                        .top(px((h - height) / 2.) + v.offset.y)
                        .w(px(width))
                        .h(px(height)),
                )
                .cursor(gpui::CursorStyle::OpenHand)
                .on_scroll(cx.listener(|b, e: &gpui::ScrollEvent, _, cx| {
                    if let Some(v) = b.media.viewer.as_mut() {
                        let y = f32::from(e.delta.pixel_delta(px(24.)).y);
                        v.zoom = (v.zoom * (y * 0.006).exp()).clamp(0.25, 8.);
                        cx.notify()
                    }
                    cx.stop_propagation()
                }))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|b, e: &gpui::MouseDownEvent, _, _| {
                        if let Some(v) = b.media.viewer.as_mut() {
                            v.drag = Some(e.position - v.offset);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|b, e: &gpui::MouseMoveEvent, _, cx| {
                    if let Some(v) = b.media.viewer.as_mut()
                        && let Some(start) = v.drag
                    {
                        if e.dragging() {
                            v.offset = e.position - start;
                            cx.notify()
                        } else {
                            v.drag = None;
                        }
                    }
                }))
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|b, _, _, _| {
                        if let Some(v) = b.media.viewer.as_mut() {
                            v.drag = None;
                        }
                    }),
                );
        } else {
            let error = self
                .media
                .full
                .as_ref()
                .and_then(|(_, v)| v.as_ref().err().copied());
            stage =
                stage.child(self.image_placeholder("full-placeholder".into(), s, true, error, cx));
        }
        let url = s.browser.to_string();
        head = head
            .child(
                ghost()
                    .child("Open ↗")
                    .id("open-image")
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .child(
                dismiss()
                    .id("close-image")
                    .on_click(cx.listener(|b, _, _, cx| b.image_key("escape", cx))),
            );
        Some(
            col()
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui::rgba(if is_white() { 0xffffffef } else { 0x000000ec }))
                .child(head)
                .child(stage),
        )
    }
}
