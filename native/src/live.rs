use crate::github;
use crate::model::{Completeness, Link, Page};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    process::Command,
};

pub(crate) type Check<T> = Result<T, &'static str>;

pub(crate) fn arguments(args: &[String]) -> Check<(&str, u64)> {
    let [provider, repo, number] = args else {
        return Err("expected github OWNER/REPO ISSUE_NUMBER");
    };
    let valid = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    if provider != "github"
        || !repo
            .split_once('/')
            .is_some_and(|(o, r)| valid(o) && valid(r))
    {
        return Err("expected github OWNER/REPO ISSUE_NUMBER");
    }
    let number = number
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("invalid issue number")?;
    Ok((repo, number))
}

pub(crate) fn get(path: &str) -> Check<Value> {
    let out = Command::new("gh")
        .args(["api", "--hostname", "github.com", "--method", "GET", path])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .output()
        .map_err(|_| "cannot start GitHub CLI")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(
            if stderr.contains("rate limit") || stderr.contains("HTTP 429") {
                "GitHub rate limit"
            } else if stderr.contains("HTTP 401") {
                "GitHub login expired"
            } else if stderr.contains("HTTP 403") || stderr.contains("HTTP 404") {
                "GitHub read denied or unavailable"
            } else {
                "GitHub request failed; check gh login and network"
            },
        );
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "invalid GitHub response")
}

pub(crate) fn github_for(
    account: &'static str,
    repo: &'static str,
    number: u64,
    get: &mut impl FnMut(&str) -> Check<Value>,
) -> Check<Page> {
    github_tree(
        account,
        intern_name(&repo.to_ascii_lowercase()),
        number,
        get,
        true,
    )
}

pub(crate) fn github_tree(
    account: &'static str,
    repo: &'static str,
    number: u64,
    get: &mut impl FnMut(&str) -> Check<Value>,
    include_links: bool,
) -> Check<Page> {
    github_selected_tree(account, repo, number, &[repo], get, include_links)
}

pub(crate) fn github_selected_tree(
    account: &'static str,
    repo: &'static str,
    number: u64,
    repositories: &[&'static str],
    get: &mut impl FnMut(&str) -> Check<Value>,
    include_links: bool,
) -> Check<Page> {
    let root = format!("/repos/{repo}/issues/{number}");
    let mut responses = json!({});
    let mut queue = VecDeque::from([get(&root)?]);
    let mut seen = BTreeSet::new();
    let mut dependencies = vec![];
    let mut incomplete = false;
    let mut unread = BTreeSet::new();
    while let Some(issue) = queue.pop_front() {
        let at =
            github::location(&issue, repositories).map_err(|_| "unexpected repository or issue")?;
        let path = at.path();
        if seen.is_empty() && path != root {
            return Err("unexpected repository or issue");
        }
        if !seen.insert(at) || seen.len() > 100 {
            return Err("duplicate issue or tree exceeds 100 issues");
        }
        for (suffix, count) in [
            ("sub_issues", issue["sub_issues_summary"]["total"].as_u64()),
            ("comments", issue["comments"].as_u64()),
        ] {
            if count == Some(0) {
                continue;
            }
            let key = format!("{path}/{suffix}");
            let mut pages = vec![];
            let mut total = 0;
            loop {
                if pages.len() >= 10 {
                    return Err("collection exceeds page limit");
                }
                let page = get(&format!("{key}?per_page=100&page={}", pages.len() + 1))?;
                let items = page.as_array().ok_or("invalid GitHub page")?;
                let len = items.len();
                total += len;
                if suffix == "sub_issues" {
                    queue.extend(items.iter().cloned())
                }
                pages.push(page);
                if len < 100 {
                    break;
                }
            }
            if count.is_some_and(|c| c != total as u64) {
                return Err("incomplete GitHub collection");
            }
            responses[key] = Value::Array(pages);
        }
        for (suffix, label) in [("blocked_by", "Blocked by"), ("blocking", "Blocks")] {
            let summary = &issue["issue_dependencies_summary"];
            let count = summary[format!("total_{suffix}")]
                .as_u64()
                .or_else(|| summary[suffix].as_u64());
            if !include_links || count == Some(0) {
                continue;
            }
            let start = dependencies.len();
            let mut finished = false;
            for page in 1..=10 {
                let key = format!("{path}/dependencies/{suffix}?per_page=100&page={page}");
                let Ok(Value::Array(items)) = get(&key) else {
                    incomplete = true;
                    break;
                };
                let len = items.len();
                let from = issue["id"].as_u64().ok_or("invalid GitHub ID")? as usize;
                dependencies.extend(items.into_iter().map(|target| (from, label, target)));
                if len < 100 || count == Some((dependencies.len() - start) as u64) {
                    finished = true;
                    break;
                }
            }
            if !finished || count.is_some_and(|n| n != (dependencies.len() - start) as u64) {
                incomplete = true;
                unread.extend(issue["id"].as_u64().map(|id| id as usize));
            }
        }
        if path == root {
            responses[&root] = issue
        }
    }
    let page = github::Replay::from_responses(responses)
        .decode(repositories, &[&root], account, None)
        .map_err(|_| "native GitHub decoding failed")?;
    if page.completeness() != Completeness::Complete || page.rows().len() != seen.len() {
        return Err("incomplete native tree");
    }
    let mut links = vec![];
    let mut previews = vec![];
    for (from, label, mut raw) in dependencies {
        let preview = (|| {
            let url = raw["html_url"].as_str()?;
            let (target_repo, number) = url
                .strip_prefix("https://github.com/")?
                .split_once("/issues/")?;
            let (owner, name) = target_repo.split_once('/')?;
            if owner.is_empty()
                || name.is_empty()
                || name == "."
                || name == ".."
                || !owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                || !number.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let target_repo = intern_name(&target_repo.to_ascii_lowercase());
            let target_path = format!("/repos/{target_repo}/issues/{number}");
            raw["comments"] = json!(0);
            let mut response = json!({});
            response[&target_path] = raw;
            let preview = github::Replay::from_responses(response)
                .decode(&[target_repo], &[&target_path], account, None)
                .ok()?;
            Some(preview.issue(preview.root))
        })();
        let target = match preview {
            Some(issue) => {
                let identity = issue.identity.clone();
                previews.push(issue);
                Ok(identity)
            }
            None => {
                incomplete = true;
                Err("Linked issue unavailable")
            }
        };
        links.push(Link {
            from,
            label,
            target,
        });
    }
    let page = page.with_live_links(&links, previews, incomplete)?;
    Ok(page.with_unread_links(unread))
}

#[derive(serde::Deserialize)]
pub(crate) struct JiraLink {
    id: Option<String>,
    key: String,
    title: String,
    label: String,
    direction: String,
    done: Option<bool>,
}
#[derive(serde::Deserialize)]
pub(crate) struct JiraRow {
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) parent: Option<String>,
    pub(crate) title: String,
    pub(crate) status: String,
    pub(crate) done: bool,
    pub(crate) who: String,
    pub(crate) priority: Option<String>,
    pub(crate) body: Option<String>,
    #[serde(default)]
    pub(crate) comments: Vec<String>,
    #[serde(default, rename = "commentsIncomplete")]
    pub(crate) comments_incomplete: bool,
    #[serde(default)]
    pub(crate) links: Vec<JiraLink>,
    #[serde(default, rename = "linksIncomplete")]
    pub(crate) links_incomplete: bool,
    #[serde(default)]
    pub(crate) labels: Vec<String>,
    #[serde(default, rename = "whoId")]
    pub(crate) who_id: Option<String>,
    #[serde(default, rename = "statusId")]
    pub(crate) status_id: Option<String>,
    #[serde(default, rename = "priorityId")]
    pub(crate) priority_id: Option<String>,
    #[serde(default, rename = "priorityRank")]
    pub(crate) priority_rank: Option<u32>,
}

pub(crate) fn jira_page(rows: Vec<JiraRow>) -> Check<Page> {
    jira_for("jira-cli", rows)
}

pub(crate) fn jira_for(account: &'static str, rows: Vec<JiraRow>) -> Check<Page> {
    use crate::model::{
        Connection, Description, Facts, Identity, Issue, Person, Project, Provider,
    };
    let mut links = Vec::new();
    let mut previews = Vec::new();
    let mut incomplete = false;
    let mut unread = BTreeSet::new();
    let mut ids = std::collections::BTreeMap::new();
    let mut issues = Vec::new();
    for row in rows {
        let id = row.id.parse::<usize>().map_err(|_| "invalid Jira ID")?;
        let parent = match row.parent {
            None if issues.is_empty() => 0,
            Some(key) => *ids.get(&key).ok_or("missing Jira parent")?,
            _ => return Err("unexpected Jira root"),
        };
        if ids.insert(row.key.clone(), id).is_some() || row.title.trim().is_empty() {
            return Err("invalid Jira issue");
        }
        let (project, _) = row.key.split_once('-').ok_or("invalid Jira key")?;
        if row.links_incomplete {
            incomplete = true;
            unread.insert(id);
        }
        for link in row.links {
            let direction = match link.direction.as_str() {
                "inward" => "←",
                "outward" => "→",
                _ => {
                    incomplete = true;
                    continue;
                }
            };
            let label = intern_name(&format!("{direction} {}", link.label));
            let Some((project, number)) = link.key.split_once('-') else {
                incomplete = true;
                continue;
            };
            let target_id = link
                .id
                .as_deref()
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|id| *id > 0);
            let Some(target_id) = target_id.filter(|_| {
                project
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_uppercase)
                    && project
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                    && number.bytes().all(|b| b.is_ascii_digit())
                    && number.parse::<usize>().is_ok_and(|n| n > 0)
            }) else {
                incomplete = true;
                links.push(Link {
                    from: id,
                    target: Err("Linked Jira issue unavailable"),
                    label,
                });
                continue;
            };
            let identity = Identity {
                project: Project {
                    connection: Connection {
                        provider: Provider::Jira,
                        account,
                    },
                    name: intern_name(project),
                },
                native_id: target_id.to_string(),
            };
            links.push(crate::model::Link {
                from: id,
                target: Ok(identity.clone()),
                label,
            });
            previews.push(Issue {
                id: target_id,
                parent: 0,
                identity,
                key: link.key,
                title: link.title,
                status: String::new(),
                done: link.done,
                priority: None,
                who: String::new(),
                body: Description::Unavailable,
                labels: vec![],
                comments: vec![],
                facts: Facts::default(),
                children_unknown: true,
            });
        }
        let assignees = match row.who_id {
            Some(id) => Some(vec![Person {
                id,
                name: row.who.clone(),
            }]),
            None => (row.who == "Unassigned").then(Vec::new),
        };
        issues.push(Issue {
            id,
            parent,
            identity: Identity {
                project: Project {
                    connection: Connection {
                        provider: Provider::Jira,
                        account,
                    },
                    name: intern_name(project),
                },
                native_id: row.id,
            },
            key: row.key,
            title: row.title,
            status: row.status,
            done: Some(row.done),
            priority: row.priority,
            who: row.who,
            body: row
                .body
                .map(Description::Text)
                .unwrap_or(Description::Unavailable),
            labels: row.labels,
            facts: Facts {
                assignees,
                status_id: row.status_id,
                priority_id: row.priority_id,
                priority_rank: row.priority_rank,
            },
            comments: {
                let mut comments = row.comments;
                if row.comments_incomplete {
                    comments.push("Some Jira comments are unavailable".into());
                }
                comments
            },
            children_unknown: false,
        });
    }
    let root = issues.first().ok_or("empty Jira tree")?.id;
    Ok(
        Page::from_issues(&issues, &[], Completeness::Complete, root)?
            .with_live_links(&links, previews, incomplete)?
            .with_unread_links(unread),
    )
}

/// What a defect in the app itself looks like to the person.
pub(crate) const BROKE: &str = "Something went wrong inside Canopy.";

/// Runs `job`, and turns a panic into an error, so that whoever waits for the result still gets one.
pub(crate) fn guarded<T>(job: impl FnOnce() -> Check<T>) -> Check<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or(Err(BROKE))
}

// Account identifiers and project names outlive every snapshot and history entry in this process.
pub(crate) fn intern_name(value: &str) -> &'static str {
    use std::sync::{LazyLock, Mutex};
    static NAMES: LazyLock<Mutex<BTreeSet<&'static str>>> = LazyLock::new(Default::default);
    let mut names = NAMES.lock().unwrap();
    if let Some(name) = names.get(value) {
        return name;
    }
    let name: &'static str = value.to_owned().leak();
    names.insert(name);
    name
}

pub(crate) fn readable_markdown(source: &str) -> String {
    use markdown::mdast::Node;
    fn render(node: &Node) -> String {
        let joined = |separator: &str| {
            node.children()
                .map(|children| {
                    children
                        .iter()
                        .map(render)
                        .collect::<Vec<_>>()
                        .join(separator)
                })
                .unwrap_or_default()
        };
        match node {
            Node::Root(_) | Node::ListItem(_) => joined("\n\n"),
            Node::Blockquote(_) => joined("\n\n")
                .split('\n')
                .map(|line| format!("│ {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
            Node::List(list) => {
                list.children
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let marker = if list.ordered {
                            format!("{}. ", u64::from(list.start.unwrap_or(1)) + index as u64)
                        } else {
                            "• ".to_owned()
                        };
                        let text = render(item);
                        let mut lines = text.split('\n');
                        let first = format!("{marker}{}", lines.next().unwrap_or_default());
                        std::iter::once(first)
                            .chain(lines.map(|line| {
                                format!("{}{line}", " ".repeat(marker.chars().count()))
                            }))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .collect::<Vec<_>>()
                    .join(if list.spread { "\n\n" } else { "\n" })
            }
            Node::Code(code) => code.value.clone(),
            Node::InlineCode(code) => code.value.clone(),
            Node::Break(_) => "\n".to_owned(),
            Node::Definition(_) => String::new(),
            _ if node.children().is_some() => joined(""),
            _ => node.to_string(),
        }
    }
    markdown::to_mdast(source, &markdown::ParseOptions::default())
        .map(|root| render(&root))
        .unwrap_or_else(|_| source.to_owned())
}

#[cfg(test)]
mod reading_tests {
    #[test]
    fn readable_blocks_preserve_code() {
        assert_eq!(
            super::readable_markdown(
                "# Heading\n\n- item\n\n> quote\n\n```rust\n# code\n- unchanged\n```\n\n    # indented"
            ),
            "Heading\n\n• item\n\n│ quote\n\n# code\n- unchanged\n\n# indented"
        );
    }

    #[test]
    fn readable_inline_and_ordered_lists() {
        assert_eq!(
            super::readable_markdown(
                "## **Title**\n\n3. [link](https://example.com) and `a_*`\n4. *next*"
            ),
            "Title\n\n3. link and a_*\n4. next"
        );
    }

    #[test]
    fn nested_lists_and_quotes() {
        assert_eq!(
            super::readable_markdown("- first\n  - nested\n\n> **quoted**\n>\n> next"),
            "• first\n  \n  • nested\n\n│ quoted\n│ \n│ next"
        );
    }
}
