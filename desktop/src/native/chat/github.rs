use super::*;

pub(super) struct Snapshot {
    pub source: V,
    pub cards: String,
}

impl Snapshot {
    pub fn lists_repo(&self, link: &str) -> bool {
        self.source["listing"] == true
            && context::parse(link).is_some_and(|(repo, tail)| {
                tail.is_empty() && text(&self.source, "repo").eq_ignore_ascii_case(&repo)
            })
    }
}

pub(super) struct Lookup {
    repo: String,
    issues: bool,
    pulls: bool,
    number: Option<u32>,
    closed: bool,
    display: bool,
}

impl Lookup {
    pub fn detect<'a>(
        prompt: &str,
        scope: &'a str,
        links: &[String],
        known: impl Iterator<Item = &'a str>,
    ) -> Option<Self> {
        let lower = prompt.to_lowercase();
        let words: Vec<_> = lower
            .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'))
            .map(|s| s.trim_matches('.'))
            .filter(|s| !s.is_empty())
            .collect();
        let has = |options: &[&str]| words.iter().any(|w| options.contains(w));
        let issues = lower.contains("/issues")
            || has(&[
                "issue",
                "issues",
                "tickets",
                "ticket",
                "bugs",
                "issue-liste",
            ]);
        let pulls = lower.contains("/pulls")
            || has(&[
                "pr",
                "prs",
                "pullrequest",
                "pullrequests",
                "pull-request",
                "pull-requests",
            ])
            || lower.contains("pull request");
        let repos = has(&[
            "repo",
            "repos",
            "repository",
            "repositories",
            "repositorien",
            "repositorys",
        ]);
        let explicit = prompt.split_whitespace().find_map(|part| {
            let raw = part.trim_matches(|c: char| ".,;:!?()`[]<>*\"".contains(c));
            let path = raw.split('?').next()?;
            let path = path
                .strip_suffix("/issues")
                .or_else(|| path.strip_suffix("/pulls"))
                .unwrap_or(path);
            let (repo, tail) = context::parse(path)?;
            if matches!(
                repo.to_ascii_lowercase().as_str(),
                "issues/prs" | "prs/issues" | "issue/pr" | "pr/issue"
            ) {
                return None;
            }
            (raw.starts_with("https://github.com/")
                || issues
                || pulls
                || repos
                || raw.contains('#'))
            .then_some((repo, tail))
        });
        let number = explicit
            .as_ref()
            .and_then(|(_, tail)| {
                tail.strip_prefix("issues/")
                    .or_else(|| tail.strip_prefix("pull/"))
            })
            .or_else(|| {
                lower
                    .split_whitespace()
                    .find_map(|s| s.trim_start_matches(['(', '`']).strip_prefix('#'))
            })
            .and_then(|n| {
                n.trim_end_matches(['.', ',', '?', ')', '`', ':'])
                    .parse::<u32>()
                    .ok()
            })
            .filter(|n| *n > 0 && *n <= i32::MAX as u32);
        if !(issues || pulls || repos || number.is_some() || explicit.is_some()) {
            return None;
        }
        let list = lower.contains("/issues")
            || lower.contains("/pulls")
            || has(&[
                "welche",
                "welchen",
                "zeige",
                "zeig",
                "liste",
                "list",
                "show",
                "which",
                "what",
                "alle",
                "all",
                "übersicht",
                "gibt",
                "offen",
                "offene",
                "open",
                "overview",
                "auflisten",
                "anzeigen",
            ]);
        let viewer = repos
            && !issues
            && !pulls
            && has(&["repos", "repositories", "repositorien", "repositorys"])
            && list
            && explicit.is_none();
        let repo = if viewer {
            String::new()
        } else if let Some((repo, _)) = explicit {
            repo
        } else {
            let mut candidates: Vec<_> = known
                .chain(std::iter::once(scope))
                .filter(|name| {
                    name.split_once('/').is_some_and(|(_, short)| {
                        // "Sculptorepo" shares the final r with "Repo".
                        let short = short.to_ascii_lowercase();
                        words.iter().any(|word| {
                            *word == short
                                || word.strip_suffix("repo").is_some_and(|stem| {
                                    let stem = stem.trim_end_matches('-');
                                    !stem.is_empty()
                                        && (stem == short || Some(stem) == short.strip_suffix('r'))
                                })
                        })
                    })
                })
                .collect();
            candidates.sort_unstable();
            candidates.dedup();
            let attached = links
                .iter()
                .filter_map(|s| context::parse(s).map(|p| p.0))
                .collect::<HashSet<_>>();
            match candidates.as_slice() {
                [only] => only.to_string(),
                [] if !scope.is_empty() => scope.to_owned(),
                [] if attached.len() == 1 => attached.into_iter().next()?,
                _ => return None,
            }
        };
        if !viewer && (!projects::valid(&repo) || repo.split('/').any(|s| matches!(s, "." | "..")))
        {
            return None;
        }
        let filtered = lower.contains("kein")
            || lower.contains("no cards")
            || (!viewer && has(&["my", "meine"]))
            || has(&[
                "assigned",
                "zugewiesen",
                "label",
                "labels",
                "drafts",
                "review",
                "merged",
                "gemerged",
                "count",
                "viele",
                "many",
                "nur",
                "only",
                "top",
                "ohne",
                "without",
                "plan",
                "implement",
                "fix",
            ]);
        Some(Self {
            repo,
            issues,
            pulls,
            number,
            closed: has(&[
                "closed",
                "geschlossen",
                "geschlossene",
                "erledigt",
                "merged",
                "gemerged",
            ]),
            display: !filtered
                && (list || number.is_some() || has(&["prs", "issues"]) && words.len() <= 4),
        })
    }

    fn query(&self) -> V {
        if self.repo.is_empty() {
            return json!({"query":"query {viewer {repositories(first:25,ownerAffiliations:[OWNER,COLLABORATOR,ORGANIZATION_MEMBER],orderBy:{field:PUSHED_AT,direction:DESC}){totalCount nodes{nameWithOwner primaryLanguage{name} isPrivate}}}}"});
        }
        let (owner, name) = self.repo.split_once('/').unwrap();
        let mut fields = String::from("nameWithOwner primaryLanguage{name} isPrivate");
        if let Some(n) = self.number {
            fields += &format!(
                " issueOrPullRequest(number:{n}){{__typename ... on Issue {{number title issueState:state}} ... on PullRequest {{number title state isDraft}}}}"
            );
        } else {
            if self.issues {
                let states = if self.closed { "CLOSED" } else { "OPEN" };
                fields += &format!(
                    " issues(first:25,states:[{states}],orderBy:{{field:UPDATED_AT,direction:DESC}}){{totalCount nodes{{__typename number title state}}}}"
                );
            }
            if self.pulls {
                let states = if self.closed { "CLOSED,MERGED" } else { "OPEN" };
                fields += &format!(
                    " pullRequests(first:25,states:[{states}],orderBy:{{field:UPDATED_AT,direction:DESC}}){{totalCount nodes{{__typename number title state isDraft}}}}"
                );
            }
        }
        json!({"query":format!("query($owner:String!,$name:String!){{repository(owner:$owner,name:$name){{{fields}}}}}"),"variables":{"owner":owner,"name":name}})
    }

    pub fn load(&self, api: &api::Backend) -> Snapshot {
        let result = api
            .json("/graphql", Some(self.query()))
            .and_then(|reply| self.snapshot(&reply));
        result.unwrap_or_else(|error| Snapshot {
            source: json!({
                "source": "Gitboard GitHub", "repo": self.repo,
                "listing": self.issues || self.pulls, "error": error
            }),
            cards: String::new(),
        })
    }

    fn snapshot(&self, reply: &V) -> Result<Snapshot> {
        if reply["errors"].as_array().is_some_and(|e| !e.is_empty()) {
            return Err(
                "GitHub could not return the requested data. Check repository name and access.",
            );
        }
        let repo = &reply["data"]["repository"];
        let mut sections = Vec::new();
        let mut cards = String::new();
        let mut add = |name: &str, total: u64, items: Vec<V>| {
            if self.display && !items.is_empty() {
                let shown = items.len();
                let count = if shown as u64 == total {
                    total.to_string()
                } else {
                    format!("{shown}/{total}")
                };
                let header = json!({"id":format!("github-{}",sections.len()),"title":format!("{name} · {count}"),"target":"inline"});
                cards += &format!("```gitboard\n{header}\n");
                for item in &items {
                    cards += &format!("{item}\n");
                }
                cards += "```\n\n";
            }
            sections.push(json!({"section":name,"totalCount":total,"items":items}));
        };
        let invalid = "Incomplete GitHub response.";
        if self.repo.is_empty() {
            let list = &reply["data"]["viewer"]["repositories"];
            let items = list["nodes"]
                .as_array()
                .ok_or(invalid)?
                .iter()
                .map(repository)
                .collect::<Result<Vec<_>>>()?;
            add(
                "Repositories",
                list["totalCount"].as_u64().ok_or(invalid)?,
                items,
            );
        } else {
            let name = repo["nameWithOwner"]
                .as_str()
                .ok_or("Repository unavailable or inaccessible.")?;
            if self.number.is_some() {
                let item = entry(name, &repo["issueOrPullRequest"])?;
                add(name, 1, vec![item]);
            } else if self.issues || self.pulls {
                for (field, title, enabled) in [
                    ("issues", "Issues", self.issues),
                    ("pullRequests", "Pull requests", self.pulls),
                ] {
                    if !enabled {
                        continue;
                    }
                    let list = &repo[field];
                    let items = list["nodes"]
                        .as_array()
                        .ok_or(invalid)?
                        .iter()
                        .map(|node| entry(name, node))
                        .collect::<Result<Vec<_>>>()?;
                    add(title, list["totalCount"].as_u64().ok_or(invalid)?, items);
                }
            } else {
                add("Repository", 1, vec![repository(repo)?]);
            }
        }
        Ok(Snapshot {
            source: json!({"source":"Gitboard GitHub","repo":self.repo,"listing":self.issues || self.pulls,"alreadyDisplayed":!cards.is_empty(),"sections":sections,"order":"most recently updated first, repositories by last push"}),
            cards,
        })
    }
}

fn repository(node: &V) -> Result<V> {
    let name = node["nameWithOwner"]
        .as_str()
        .ok_or("Missing repository name.")?;
    let visibility = if node["isPrivate"] == true {
        "Private"
    } else {
        "Public"
    };
    let detail = node["primaryLanguage"]["name"].as_str().map_or_else(
        || visibility.to_owned(),
        |lang| format!("{lang} · {visibility}"),
    );
    Ok(json!({"type":"repository","repo":name,"detail":detail}))
}

fn entry(repo: &str, node: &V) -> Result<V> {
    let invalid = "Issue or pull request unavailable.";
    let kind = match text(node, "__typename") {
        "Issue" => "issue",
        "PullRequest" => "pullrequest",
        _ => return Err(invalid),
    };
    let number = node["number"].as_u64().ok_or(invalid)?;
    let title = node["title"].as_str().ok_or(invalid)?;
    let mut state = node["state"]
        .as_str()
        .or_else(|| node["issueState"].as_str())
        .ok_or(invalid)?
        .to_ascii_lowercase();
    if state == "open" && node["isDraft"] == true {
        state = "draft".into();
    }
    Ok(
        json!({"type":kind,"repo":repo,"number":number,"title":insights::filtered(title).chars().take(250).collect::<String>(),"state":state}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPO: &str = "code0-tech/sculptor";

    fn lookup(prompt: &str) -> Lookup {
        Lookup::detect(prompt, REPO, &[], std::iter::empty()).unwrap()
    }

    #[test]
    fn resolves_named_repos_links_and_followup_scope() {
        let query = Lookup::detect(
            "Welche Issues sind in der Sculptorepo offen?",
            "other/app",
            &[],
            [REPO].into_iter(),
        )
        .unwrap();
        assert_eq!(query.repo, REPO);
        for spelling in ["sculptor", "Sculptor-Repo", "SculptorRepo"] {
            let prompt = format!("Welche Issues in {spelling}?");
            let resolved = Lookup::detect(&prompt, "other/app", &[], [REPO].into_iter()).unwrap();
            assert_eq!(resolved.repo, REPO);
        }
        assert!(query.display && query.issues && !query.pulls);
        assert!(
            query.query()["query"]
                .as_str()
                .unwrap()
                .contains("states:[OPEN]")
        );
        assert_eq!(lookup("Welche PRs in org/project?").repo, "org/project");
        assert_eq!(
            lookup("https://github.com/team/app/issues?q=is:open").repo,
            "team/app"
        );
        assert!(lookup("und die PRs?").display);
        assert_eq!(lookup("Was ist mit #446?").number, Some(446));
        assert!(Lookup::detect("Welche Issues?", "", &[], std::iter::empty()).is_none());
        assert!(Lookup::detect("Bau neu", REPO, &[], std::iter::empty()).is_none());
        assert!(Lookup::detect("PRs in app", "", &[], ["a/app", "b/app"].into_iter()).is_none());
    }

    #[test]
    fn native_results_keep_counts_types_and_drafts_separate() {
        let query = lookup("Zeig mir offene Issues und PRs");
        let snapshot = query.snapshot(&json!({"data":{"repository":{
            "nameWithOwner":REPO,
            "issues":{"totalCount":30,"nodes":[{"__typename":"Issue","title":"A\n```\nB","state":"OPEN","number":42}]},
            "pullRequests":{"totalCount":1,"nodes":[{"__typename":"PullRequest","title":"UI","state":"OPEN","isDraft":true,"number":43}]}
        }}})).unwrap();
        assert!(snapshot.cards.contains("1/30"));
        assert!(snapshot.lists_repo("https://github.com/code0-tech/sculptor"));
        assert_eq!(snapshot.source["sections"][1]["items"][0]["state"], "draft");
        assert_eq!(snapshot.source["sections"][0]["items"][0]["type"], "issue");
        assert_eq!(snapshot.cards.matches("```gitboard").count(), 2);
        assert!(
            components::Document::parse(&snapshot.cards, false)
                .previews()
                .next()
                .is_none()
        );
    }

    #[test]
    fn distinguishes_no_results_from_missing_access() {
        let query = lookup("Welche Issues sind offen?");
        let empty = query.snapshot(&json!({"data":{"repository":{"nameWithOwner":REPO,"issues":{"totalCount":0,"nodes":[]}}}})).unwrap();
        assert!(empty.cards.is_empty());
        assert_eq!(empty.source["sections"][0]["totalCount"], 0);
        assert!(
            query
                .snapshot(&json!({"errors":[{"message":"private"}]}))
                .is_err()
        );
        assert!(
            query
                .snapshot(&json!({"data":{"repository":null}}))
                .is_err()
        );
        let repos = lookup("Welche Repos habe ich?");
        assert!(repos.repo.is_empty());
        let result = repos.snapshot(&json!({"data":{"viewer":{"repositories":{"totalCount":1,"nodes":[{"nameWithOwner":REPO,"isPrivate":true}]}}}})).unwrap();
        assert_eq!(
            result.source["sections"][0]["items"][0]["type"],
            "repository"
        );
        assert!(result.cards.contains("Private"));
    }
}
