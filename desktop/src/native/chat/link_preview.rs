//! Draft links can contain private addresses or tokens. Use URL components and
//! already loaded GitHub records only, including for the site icon.
use super::*;

fn prompt_urls<'a>(prompt: &'a str, attached: &'a [String]) -> impl Iterator<Item = String> + 'a {
    let mut seen = std::collections::HashSet::new();
    notes::live::prompt_links(prompt)
        .map(|(_, url)| url)
        .filter(move |url| !attached.contains(url) && seen.insert(url.clone()))
        .take(4)
}

fn site_text(url: &reqwest::Url) -> (String, String) {
    let mut domain = url.host_str().unwrap_or_default().to_owned();
    if let Some(port) = url.port() {
        domain.push_str(&format!(":{port}"));
    }
    let title = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|slug| !slug.is_empty())
        .map(|slug| slug.replace("%20", " ").replace(['-', '_'], " "))
        .unwrap_or_else(|| "Home".into());
    (title, domain)
}

impl Board {
    fn preview_label(&self, t: &Thread, url: &reqwest::Url) -> Div {
        let (mut title, mut domain) = site_text(url);
        let blue = 0x79b8ff;
        let badge = if let Some(target) = context::url(url.as_str()) {
            let reference = context::display(&target);
            let cached = self
                .chat
                .catalogs
                .get(t.scope())
                .into_iter()
                .flat_map(|c| c.items.iter())
                .chain(&self.data.assigned)
                .chain(&self.data.reviews)
                .chain(self.tabs.items())
                .find(|item| text(item, "url") == target)
                .map(|item| text(item, "title"))
                .filter(|title| !title.is_empty());
            if let Some(name) = cached {
                title = name.to_owned();
                domain.push_str(&format!(" · {reference}"));
            } else {
                title = reference;
            }
            icon(
                match picker::group(&target) {
                    "chat-pr" => "pr",
                    "chat-issue" => "issue",
                    _ => "repo",
                },
                blue,
            )
            .into_any_element()
        } else {
            let initial = domain
                .trim_start_matches("www.")
                .chars()
                .next()
                .unwrap_or('?');
            label(initial.to_ascii_uppercase().to_string(), blue, 14.)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element()
        };
        row()
            .min_w_0()
            .gap(px(7.))
            .py(px(4.))
            .child(
                row()
                    .flex_none()
                    .size(px(28.))
                    .justify_center()
                    .rounded(px(7.))
                    .bg(rgb(SURFACE))
                    .child(badge),
            )
            .child(
                col()
                    .min_w_0()
                    .child(
                        label(title, FG, 12.)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(label(domain, blue, 11.).truncate()),
            )
    }

    pub(super) fn attachment_label(&self, t: &Thread, source: &str) -> Div {
        if source.starts_with("https://github.com/")
            && let Ok(url) = reqwest::Url::parse(source)
        {
            return self.preview_label(t, &url);
        }
        label(context::display(source), self.accent.light, 12.)
    }

    pub(super) fn prompt_previews(&self, t: &Thread) -> Option<Div> {
        if !t.prompt.contains("://") && !t.prompt.contains('.') {
            return None;
        }
        let mut cards = row().gap(px(6.));
        let mut empty = true;
        for (i, link) in prompt_urls(&t.prompt, &t.links).enumerate() {
            let Ok(url) = reqwest::Url::parse(&link) else {
                continue;
            };
            empty = false;
            cards = cards.child(
                row()
                    .id(("prompt-preview", i))
                    .flex_none()
                    .max_w(px(240.))
                    .gap(px(8.))
                    .px(px(7.))
                    .rounded(px(9.))
                    .bg(rgb(ACTIVE))
                    .border_1()
                    .border_color(rgb(CONTROL_LINE))
                    .hover(|s| s.border_color(rgb(0x79b8ff)))
                    .cursor_pointer()
                    .child(self.preview_label(t, &url))
                    .child(icon("open-external", MUTED).size(px(13.)))
                    .on_click(move |_, _, cx| cx.open_url(&link)),
            );
        }
        (!empty).then(|| {
            div()
                .min_w_0()
                .child(div().id("prompt-previews").overflow_x_scroll().child(cards))
        })
    }
}

#[test]
fn previews_hide_query_and_fragment_but_preserve_click_targets() {
    let prompt = "https://localhost:8443/a/my-page?token=test#part, https://localhost:8443/a/my-page?token=test#part https://user@example.org https://github.com/org/repo";
    let attached = ["https://github.com/org/repo".into()];
    let urls: Vec<_> = prompt_urls(prompt, &attached).collect();
    assert_eq!(urls, ["https://localhost:8443/a/my-page?token=test#part"]);
    let url = reqwest::Url::parse(&urls[0]).unwrap();
    assert_eq!(site_text(&url), ("my page".into(), "localhost:8443".into()));
}

#[test]
fn previews_skip_code_and_limit_cards_in_text_order() {
    let prompt = "```txt\nhttps://code.example.org\n```\nwww.example.org www.example.org https://example.org/a https://example.org/b https://example.org/c https://example.org/d";
    let urls: Vec<_> = prompt_urls(prompt, &[]).collect();
    assert_eq!(
        urls,
        [
            "https://www.example.org/",
            "https://example.org/a",
            "https://example.org/b",
            "https://example.org/c",
        ]
    );
}
