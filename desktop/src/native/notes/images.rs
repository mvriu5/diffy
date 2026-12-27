use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{Bounds, Pixels, RenderImage, point, px, size};
use sha2::{Digest, Sha256};
use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    io::Cursor,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

const PREFIX: &str = "![Image](";
const LIMIT: usize = 24 * 1024 * 1024;

// Keep encoded bytes out of the editor, Markdown parser and per-keystroke copies.
// The SQLite body and Markdown exports are self-contained data URLs.
#[derive(Clone, Default)]
pub(crate) struct Images(Rc<RefCell<HashMap<String, Asset>>>);

struct Asset {
    url: Arc<String>,
    decoded: OnceCell<Option<Picture>>,
}

// Only the compact text and shared URLs cross the thread boundary.
pub(super) struct EncodedBody {
    text: String,
    replacements: Vec<(Range<usize>, Arc<String>)>,
}

impl EncodedBody {
    pub(super) fn expand(self) -> String {
        if self.replacements.is_empty() {
            return self.text;
        }
        let size = self
            .replacements
            .iter()
            .fold(self.text.len(), |n, (range, url)| {
                n - range.len() + url.len()
            });
        let mut out = String::with_capacity(size);
        let mut pos = 0;
        for (range, url) in self.replacements {
            out.push_str(&self.text[pos..range.start]);
            out.push_str(&url);
            pos = range.end;
        }
        out.push_str(&self.text[pos..]);
        out
    }
}

#[derive(Clone)]
struct Picture {
    pixels: Arc<RenderImage>,
    width: f32,
    height: f32,
}

#[derive(Clone)]
pub(crate) struct Placement {
    pub range: Range<usize>,
    pub bounds: Bounds<Pixels>,
    pub pixels: Arc<RenderImage>,
}

impl Placement {
    pub fn handle(&self) -> Bounds<Pixels> {
        Bounds::new(
            self.bounds.bottom_right() - point(px(14.), px(14.)),
            size(px(14.), px(14.)),
        )
    }

    pub fn resize(&self, text: &mut String, width: f32) {
        let Some(token) = text.get_mut(self.range.clone()) else {
            return;
        };
        if parse(token).is_some() {
            let end = self.range.end - 2;
            // Fixed-width digits preserve selection and IME byte offsets.
            let value = format!("{:04}", width.round().clamp(48., 9999.) as usize);
            text.replace_range(end - 4..end, &value);
        }
    }
}

fn parse(line: &str) -> Option<(&str, u16)> {
    let (url, digits) = line
        .strip_prefix(PREFIX)?
        .strip_suffix("\")")?
        .rsplit_once(" \"")?;
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((url, digits.parse().ok()?))
}

fn decode(bytes: &[u8]) -> Option<Picture> {
    if bytes.len() > LIMIT {
        return None;
    }
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w.max(h) > 8192 || u64::from(w) * u64::from(h) > 16_000_000 {
        return None;
    }
    let mut image = image::load_from_memory(bytes).ok()?.into_rgba8();
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Picture {
        pixels: Arc::new(RenderImage::new([image::Frame::new(image)])),
        width: w as f32,
        height: h as f32,
    })
}

impl Images {
    fn insert(&self, url: String, decoded: OnceCell<Option<Picture>>) -> String {
        let key = format!("note:{:x}", Sha256::digest(url.as_bytes()));
        self.0
            .borrow_mut()
            .entry(key.clone())
            .or_insert_with(|| Asset {
                url: Arc::new(url),
                decoded,
            });
        key
    }

    pub fn clipboard(&self, item: &gpui::ClipboardItem) -> Option<Result<String, &'static str>> {
        use gpui::ClipboardEntry;
        const ERROR: &str = "Could not paste image. Use PNG, JPEG, WebP, GIF or BMP up to 24 MiB, 8192 px per side and 16 megapixels.";
        for entry in item.entries() {
            if let ClipboardEntry::Image(image) = entry {
                return Some(self.paste(&image.bytes).ok_or(ERROR));
            }
        }
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(paths) = entry
                && let [path] = paths.0.as_slice()
                && matches!(
                    image::ImageFormat::from_path(path),
                    Ok(image::ImageFormat::Png
                        | image::ImageFormat::Jpeg
                        | image::ImageFormat::Bmp
                        | image::ImageFormat::Gif
                        | image::ImageFormat::WebP)
                )
            {
                use std::io::Read;
                let read = || {
                    let meta = path.symlink_metadata().ok()?;
                    if !meta.is_file() || meta.len() > LIMIT as u64 {
                        return None;
                    }
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)
                        .ok()?
                        .take(LIMIT as u64 + 1)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    self.paste(&bytes)
                };
                return Some(read().ok_or(ERROR));
            }
        }
        None
    }

    fn paste(&self, bytes: &[u8]) -> Option<String> {
        use image::ImageFormat::*;
        let mime = match image::guess_format(bytes).ok()? {
            Png => "png",
            Jpeg => "jpeg",
            Gif => "gif",
            Bmp => "bmp",
            WebP => "webp",
            _ => return None,
        };
        let picture = decode(bytes)?;
        let width = picture
            .width
            .min(480.)
            .min(360. * picture.width / picture.height)
            .max(48.) as u16;
        let key = self.insert(
            format!("data:image/{mime};base64,{}", STANDARD.encode(bytes)),
            OnceCell::from(Some(picture)),
        );
        Some(format!("{PREFIX}{key} \"{width:04}\")"))
    }

    pub fn compact(&self, text: &str) -> String {
        if !text.contains("![Image](data:image/") {
            return text.into();
        }
        let mut out = String::new();
        for line in text.split_inclusive('\n') {
            if let Some((url, _)) = parse(line.trim_end_matches('\n'))
                && url.starts_with("data:image/")
                && url.len() <= LIMIT * 4 / 3 + 64
                && url.contains(";base64,")
            {
                out.push_str(PREFIX);
                out.push_str(&self.insert(url.into(), OnceCell::new()));
                out.push_str(&line[PREFIX.len() + url.len()..]);
            } else {
                out.push_str(line);
            }
        }
        out
    }

    fn retain_used(&self, text: &str) {
        let mut assets = self.0.borrow_mut();
        let Some(key_len) = assets.keys().next().map(String::len) else {
            return;
        };
        let used: HashSet<_> = text
            .match_indices("note:")
            .filter_map(|(start, _)| text.get(start..start + key_len))
            .collect();
        assets.retain(|key, _| used.contains(key.as_str()));
    }

    // Never join a picture with adjacent prose when deleting a line break.
    pub fn edit(&self, source: &str, range: Range<usize>, text: &str) -> (String, usize) {
        let before = &source[..range.start];
        let after = &source[range.end..];
        let first = |s: &str| parse(s.split('\n').next().unwrap_or_default()).is_some();
        let last = |s: &str| parse(s.rsplit('\n').next().unwrap_or_default()).is_some();
        let mut out = before.to_owned();
        if !before.is_empty()
            && !before.ends_with('\n')
            && !text.starts_with('\n')
            && (first(text)
                || (last(before)
                    && (!text.is_empty() || (!after.is_empty() && !after.starts_with('\n')))))
        {
            out.push('\n');
        }
        out.push_str(text);
        let caret = out.len();
        if !out.is_empty()
            && !out.ends_with('\n')
            && !after.is_empty()
            && !after.starts_with('\n')
            && (last(text) || first(after))
        {
            out.push('\n');
        }
        out.push_str(after);
        self.retain_used(&out);
        (out, caret)
    }

    pub fn expand(&self, text: &str) -> String {
        self.snapshot(text.to_owned()).expand()
    }

    pub(super) fn snapshot(&self, text: String) -> EncodedBody {
        let assets = self.0.borrow();
        let mut replacements = Vec::new();
        if assets.is_empty() {
            return EncodedBody { text, replacements };
        }
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            if let Some((key, _)) = parse(line.trim_end_matches('\n'))
                && let Some(asset) = assets.get(key)
            {
                let start = offset + PREFIX.len();
                replacements.push((start..start + key.len(), asset.url.clone()));
            }
            offset += line.len();
        }
        EncodedBody { text, replacements }
    }

    pub fn placement(
        &self,
        token: &str,
        start: usize,
        available: Option<Pixels>,
    ) -> Option<Placement> {
        let (key, width) = parse(token)?;
        let assets = self.0.borrow();
        let asset = assets.get(key)?;
        let picture = asset
            .decoded
            .get_or_init(|| {
                let (_, data) = asset.url.split_once(";base64,")?;
                decode(&STANDARD.decode(data).ok()?)
            })
            .as_ref()?;
        let w = px(width.max(48) as f32).min(available.unwrap_or(px(9999.)).max(px(1.)));
        let h = w * (picture.height / picture.width);
        Some(Placement {
            range: start..start + token.len(),
            bounds: Bounds::new(point(px(0.), px(4.)), size(w, h)),
            pixels: picture.pixels.clone(),
        })
    }
}

#[cfg(test)]
pub(crate) fn sample_png() -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(240, 120)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn paste_resize_and_reload() {
    use super::{State, live};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.sqlite3");
    let mut state = State::load(path.clone());
    let id = state.create().unwrap();
    let doc = &mut state.documents[0];
    let item = gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        sample_png(),
    ));
    let token = doc.images.clipboard(&item).unwrap().unwrap();
    let (mut body, caret) = doc.images.edit("ÄBC", 2..3, &format!("{token}\n"));
    assert_eq!(&body[caret..], "C");
    assert_eq!(body, format!("Ä\n{token}\nC"));
    let view = live::project_editor(&body, Some(caret), Some(&doc.images), Some(px(150.)));
    assert_eq!(view.text, "Ä\n \nC");
    let img = &view.offsets.images[0];
    assert_eq!(img.bounds.size, size(px(150.), px(75.)));
    assert_eq!(&body[img.range.clone()], token);
    assert_eq!(
        view.offsets.source(view.offsets.display(caret), false),
        caret
    );
    img.resize(&mut body, 320.);
    doc.body = body.clone();
    doc.save(state.db.as_ref().unwrap());
    let export = doc.export_body().expand();
    assert!(export.contains("data:image/png;base64,"));
    assert!(!export.contains("note:"));
    drop(state);
    let state = State::load(path);
    let doc = state.get(id).unwrap();
    assert_eq!(doc.body, body);
    let view = live::project_editor(&body, None, Some(&doc.images), None);
    assert_eq!(view.offsets.images[0].bounds.size, size(px(320.), px(160.)));
}

#[test]
fn snapshot_keeps_shared_images_after_editor_deletion() {
    let images = Images::default();
    let first = r#"![Image](data:image/png;base64,YQ== "0120")"#;
    let second = r#"![Image](data:image/png;base64,Yg== "0300")"#;
    let source = format!("Überblick\n{first}\n{second}\n{first}\n");
    let body = images.compact(&source);
    let snapshot = images.snapshot(body.clone());
    assert_eq!(images.0.borrow().len(), 2);
    let last = body.rfind(PREFIX).unwrap();
    let (remaining, _) = images.edit(&body, 0..last, "");
    assert_eq!(images.0.borrow().len(), 1);
    assert_eq!(images.expand(&remaining), format!("{first}\n"));
    images.edit(&remaining, 0..remaining.len(), "");
    assert!(images.0.borrow().is_empty());
    assert_eq!(
        std::thread::spawn(move || snapshot.expand())
            .join()
            .unwrap(),
        source
    );
}

#[test]
fn editing_around_images_preserves_markdown() {
    let images = Images::default();
    assert!(images.paste(b"not an image").is_none());
    let token = images.paste(&sample_png()).unwrap();
    let body = format!("A\n{token}\nB");
    let end = 2 + token.len();
    assert_eq!(images.edit(&body, 1..2, "").0, body);
    assert_eq!(images.edit(&body, end..end + 1, "").0, body);
    assert_eq!(
        images.edit(&body, end..end, "X").0,
        format!("A\n{token}\nX\nB")
    );
    assert_eq!(images.edit(&body, 2..2, "X").0, format!("A\nX\n{token}\nB"));
    assert_eq!(images.edit(&body, 2..end, "").0, "A\n\nB");
    assert!(images.0.borrow().is_empty());
}
