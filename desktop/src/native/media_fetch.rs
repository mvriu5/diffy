use super::Backend;
use reqwest::{Url, blocking::Client};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    net::{IpAddr, ToSocketAddrs},
    time::Duration,
};

const MAX: u64 = 10 * 1024 * 1024;
const BLOCKED: &str = "Unsupported image address";
const FAILED: &str = "Image unavailable";
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
pub struct Source {
    pub url: Url,
    pub browser: Url,
    pub github: bool,
    auth: bool,
}
fn trusted(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some(
            "raw.githubusercontent.com"
                | "user-images.githubusercontent.com"
                | "private-user-images.githubusercontent.com"
                | "camo.githubusercontent.com"
                | "avatars.githubusercontent.com"
                | "objects.githubusercontent.com"
                | "github-production-user-asset-6210df.s3.amazonaws.com"
                | "user-attachments.githubusercontent.com"
                | "github-production-release-asset-2e65be.s3.amazonaws.com"
        )
    ) || url.host_str() == Some("github.com") && url.path().starts_with("/user-attachments/assets/")
}
fn valid(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.domain().is_some()
}
fn asset(url: &Url) -> bool {
    url.host_str() == Some("github.com")
        && url
            .path()
            .strip_prefix("/user-attachments/assets/")
            .is_some_and(|id| {
                !id.is_empty() && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            })
}
impl Source {
    pub fn parse(raw: &str, repo: &str, sha: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty()
            || raw.len() > 8192
            || raw.contains('\\')
            || raw.starts_with("//")
            || raw.starts_with('#')
        {
            return None;
        }
        let mut relative = false;
        let mut url = match Url::parse(raw) {
            Ok(url) => url,
            Err(_) if !repo.is_empty() && !raw.contains(':') => {
                relative = true;
                Url::parse("https://github.com/").ok()?.join(raw).ok()?
            }
            _ => return None,
        };
        if !valid(&url) {
            return None;
        }
        url.set_fragment(None);
        let mut path = None;
        let mut branch = if sha.is_empty() { "HEAD" } else { sha };
        if relative {
            path = Some(url.path().trim_start_matches('/'));
        } else if !repo.is_empty() {
            let prefix = match url.host_str() {
                Some("github.com") => format!("/{repo}/blob/"),
                Some("raw.githubusercontent.com") => format!("/{repo}/"),
                _ => String::new(),
            };
            if !prefix.is_empty()
                && let Some(suffix) = url.path().strip_prefix(&prefix)
                && let Some((reference, file)) = suffix.split_once('/')
            {
                path = Some(file);
                branch = reference;
            }
        }
        if let Some(file) = path {
            if file.is_empty()
                || repo.split('/').count() != 2
                || !repo
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
            {
                return None;
            }
            let mut api = Url::parse(&format!(
                "https://api.github.com/repos/{repo}/contents/{file}"
            ))
            .ok()?;
            api.query_pairs_mut().append_pair("ref", branch);
            let browser =
                Url::parse(&format!("https://github.com/{repo}/blob/{branch}/{file}")).ok()?;
            return Some(Self {
                url: api,
                browser,
                github: true,
                auth: true,
            });
        }
        if url.host_str() == Some("github.com")
            && let Some((repo, file)) = url.path().split_once("/blob/")
            && repo.split('/').count() == 3
        {
            let raw =
                Url::parse(&format!("https://raw.githubusercontent.com{repo}/{file}")).ok()?;
            return Some(Self {
                url: raw,
                browser: url,
                github: true,
                auth: false,
            });
        }
        if url.host_str() == Some("github.com") && !asset(&url) {
            return None;
        }
        Some(Self {
            github: trusted(&url),
            auth: false,
            browser: url.clone(),
            url,
        })
    }
    fn disk(&self) -> bool {
        !self.auth
            && self.url.query().is_none()
            && self.url.host_str() != Some("private-user-images.githubusercontent.com")
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_documentation()
                && a > 0
                && a < 224
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 198 && matches!(b, 18 | 19))
                && !(a == 192 && ((b == 0 && c == 0) || b == 88))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
                && a != 0x3fff
        }
    }
}
fn client(url: &Url) -> Result<Client, &'static str> {
    let host = url.domain().ok_or(BLOCKED)?;
    let addrs: Vec<_> = (host, 443)
        .to_socket_addrs()
        .map_err(|_| FAILED)?
        .filter(|a| public(a.ip()))
        .collect();
    if addrs.is_empty() {
        return Err(BLOCKED);
    }
    Client::builder()
        .user_agent("Diffy-Desktop")
        .https_only(true)
        .no_proxy()
        .resolve_to_addrs(host, &addrs)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| FAILED)
}
impl Backend {
    pub fn image_bytes(&self, source: &Source) -> Result<(Vec<u8>, bool), &'static str> {
        // Never consult shared GitHub media caches or retry with credentials in a local profile.
        if self.is_local()
            && (source.github || source.auth || source.url.host_str() == Some("api.github.com"))
        {
            return Err(super::LOCAL_ONLY);
        }
        if source.disk()
            && let Some(bytes) = cached(source)
        {
            return Ok((bytes, false));
        }
        let mut url = source.url.clone();
        let mut auth = source.auth;
        let mut private = auth;
        for _ in 0..6 {
            if !valid(&url) {
                return Err(BLOCKED);
            }
            let mut req = client(&url)?.get(url.clone());
            if auth {
                if url != source.url
                    || !(asset(&url) || source.auth && url.host_str() == Some("api.github.com"))
                {
                    return Err(BLOCKED);
                }
                req = req
                    .bearer_auth(self.token())
                    .header("Accept", "application/vnd.github.raw+json");
            }
            let response = req.send().map_err(|_| FAILED)?;
            if matches!(response.status().as_u16(), 401 | 403 | 404)
                && !auth
                && !self.is_local()
                && url == source.url
                && asset(&url)
            {
                auth = true;
                private = true;
                continue;
            }
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or(FAILED)?;
                let next = url.join(location).map_err(|_| BLOCKED)?;
                if next.host_str() != url.host_str() && !(source.github && trusted(&next)) {
                    return Err(BLOCKED);
                }
                auth = false;
                url = next;
                continue;
            }
            if !response.status().is_success() {
                return Err(FAILED);
            }
            let control = response
                .headers()
                .get("cache-control")
                .and_then(|h| h.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            if response.content_length().is_some_and(|n| n > MAX) {
                return Err("Image larger than 10 MB");
            }
            let mut bytes = Vec::new();
            response
                .take(MAX + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| FAILED)?;
            if bytes.len() as u64 > MAX {
                return Err("Image larger than 10 MB");
            }
            return Ok((
                bytes,
                source.disk()
                    && !private
                    && !control.contains("private")
                    && !control.contains("no-store"),
            ));
        }
        Err(FAILED)
    }
}

fn db() -> Option<Connection> {
    let dir = dirs::cache_dir()?.join("Diffy");
    std::fs::create_dir_all(&dir).ok()?;
    let c = Connection::open(dir.join("images.sqlite3")).ok()?;
    c.execute_batch("PRAGMA busy_timeout=1000; CREATE TABLE IF NOT EXISTS images(id BLOB PRIMARY KEY,stamp INTEGER,data BLOB);DELETE FROM images WHERE stamp<unixepoch()-86400;").ok()?;
    Some(c)
}
fn hash(s: &Source) -> Vec<u8> {
    Sha256::digest(s.url.as_str()).to_vec()
}
fn cached(s: &Source) -> Option<Vec<u8>> {
    db()?
        .query_row(
            "SELECT data FROM images WHERE id=? AND length(data)<=10485760",
            [hash(s)],
            |r| r.get(0),
        )
        .ok()
}
// Do not let a download that started before Clear cache repopulate the database.
static EPOCH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn epoch() -> usize {
    EPOCH.load(std::sync::atomic::Ordering::Acquire)
}
pub fn store(s: &Source, bytes: &[u8], started: usize) -> Option<()> {
    if !s.disk() {
        return None;
    }
    let mut c = db()?;
    store_in(&mut c, s, bytes, started)
}
fn store_in(c: &mut Connection, s: &Source, bytes: &[u8], started: usize) -> Option<()> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .ok()?;
    if epoch() != started {
        return None;
    }
    tx.execute(
        "INSERT OR REPLACE INTO images VALUES (?,unixepoch(),?)",
        params![hash(s), bytes],
    )
    .ok()?;
    tx.execute("DELETE FROM images WHERE rowid IN (SELECT rowid FROM (SELECT rowid,sum(length(data)) OVER (ORDER BY stamp DESC,rowid DESC) AS total FROM images) WHERE total>157286400)",[]).ok()?;
    tx.commit().ok()
}
#[test]
fn cache_skips_invalidated_downloads() {
    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE images(id BLOB PRIMARY KEY,stamp INTEGER,data BLOB)")
        .unwrap();
    let source = Source::parse("https://cdn.example.com/image.jpg", "", "").unwrap();
    store_in(&mut c, &source, b"first", epoch()).unwrap();
    assert!(store_in(&mut c, &source, b"stale", epoch().wrapping_sub(1)).is_none());
    let data: Vec<u8> = c
        .query_row("SELECT data FROM images", [], |row| row.get(0))
        .unwrap();
    assert_eq!(data, b"first");
}
#[test]
#[ignore = "uses the public GitHub image host, no authentication"]
fn public_image() {
    let backend = super::test_backend("");
    let source = Source::parse(
        "https://raw.githubusercontent.com/github/explore/main/topics/rust/rust.png?diffy=preview",
        "",
        "",
    )
    .unwrap();
    let (bytes, cache) = backend.image_bytes(&source).unwrap();
    assert!(!cache);
    assert_eq!(
        image::guess_format(&bytes).unwrap(),
        image::ImageFormat::Png
    );
}
pub fn disk_size(clear: bool) -> Option<u64> {
    let c = db()?;
    if clear {
        EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        c.execute_batch("DELETE FROM images; VACUUM;").ok()?;
    }
    c.query_row(
        "SELECT coalesce(sum(length(data)),0) FROM images",
        [],
        |r| r.get(0),
    )
    .ok()
}
#[test]
fn restrict_sources() {
    for s in [
        "file:///tmp/x",
        "http://host/x",
        "https://user@github.com/x",
        "//evil.com/img",
        "https://github.com/settings",
    ] {
        assert!(Source::parse(s, "a/b", "").is_none());
    }
    for ip in [
        "127.0.0.1",
        "169.254.169.254",
        "10.0.0.1",
        "::1",
        "fc00::1",
        "::ffff:127.0.0.1",
    ] {
        assert!(!public(ip.parse().unwrap()));
    }
    let s = Source::parse("./img/a.png", "a/b", "abc").unwrap();
    assert!(s.auth && !s.disk());
    assert_eq!(
        s.url.as_str(),
        "https://api.github.com/repos/a/b/contents/img/a.png?ref=abc"
    );
    assert!(
        !Source::parse("https://github.com.evil.org/foo", "a/b", "")
            .unwrap()
            .github
    );
}
