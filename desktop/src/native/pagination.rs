use super::*;

pub(super) fn page_url(path: &str, page: usize) -> String {
    let separator = if path.contains('?') { '&' } else { '?' };
    format!("{path}{separator}per_page=100&page={page}")
}

/// REST collections are either arrays or named arrays in an envelope.
pub(super) fn list(
    path: &str,
    key: Option<&str>,
    mut get: impl FnMut(&str) -> Result<V>,
) -> Result<V> {
    let mut rows = Vec::new();
    for page in 1..=500 {
        let mut reply = get(&page_url(path, page))?;
        let total = reply["total_count"].as_u64();
        let batch = match key {
            Some(name) => reply
                .get_mut(name)
                .ok_or("Missing GitHub collection.")?
                .take(),
            None => reply,
        };
        let V::Array(batch) = batch else {
            return Err("Invalid GitHub collection.");
        };
        let full = batch.len() == 100;
        rows.extend(batch);
        if !full || total.is_some_and(|n| rows.len() as u64 >= n) {
            return Ok(V::Array(rows));
        }
    }
    Err("Too many results to load this GitHub collection.")
}

/// Continue from the connection included in the initial GraphQL response.
pub(super) fn connection(mut page: V, mut next: impl FnMut(&str) -> Result<V>) -> Result<V> {
    let mut rows = vec![];
    let mut seen = std::collections::HashSet::new();
    loop {
        let V::Array(batch) = page.get_mut("nodes").ok_or("Missing GitHub nodes.")?.take() else {
            return Err("Invalid GitHub nodes.");
        };
        rows.extend(batch);
        if page["pageInfo"]["hasNextPage"] != true {
            return Ok(V::Array(rows));
        }
        let cursor = page["pageInfo"]["endCursor"]
            .as_str()
            .ok_or("Missing GitHub cursor.")?;
        if !seen.insert(cursor.to_owned()) {
            return Err("Repeated GitHub cursor.");
        }
        page = next(cursor)?;
    }
}

#[test]
fn follows_cursors_and_rejects_cycles() {
    let first = json!({"nodes":["a"], "pageInfo":{"hasNextPage":true,"endCursor":"more"}});
    let all = connection(first.clone(), |cursor| {
        assert_eq!(cursor, "more");
        Ok(json!({"nodes":["b"],"pageInfo":{"hasNextPage":false}}))
    });
    assert_eq!(all, Ok(json!(["a", "b"])));
    assert!(connection(first.clone(), |_| Ok(first.clone())).is_err());
}

#[test]
fn collects_pages_preserving_query_and_order() {
    let mut urls = vec![];
    let result = list("/user/repos?sort=pushed", None, |url| {
        urls.push(url.to_owned());
        Ok(if urls.len() == 1 {
            json!(vec![1; 100])
        } else {
            json!([2])
        })
    })
    .unwrap();
    assert_eq!(urls[1], "/user/repos?sort=pushed&per_page=100&page=2");
    assert_eq!(result[100], 2);
}

#[test]
fn reads_wrapped_pages_and_propagates_failures() {
    let fetch = |url: &str| {
        if url.ends_with("page=1") {
            Ok(json!({"workflows":vec![1; 100], "total_count":101}))
        } else {
            Err("Unavailable")
        }
    };
    assert_eq!(
        list("/actions/workflows", Some("workflows"), fetch),
        Err("Unavailable")
    );
    assert!(list("/bad", Some("jobs"), |_| Ok(json!({}))).is_err());
}
