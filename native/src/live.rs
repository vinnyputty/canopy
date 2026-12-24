use crate::github;
use crate::model::{Completeness, Gaps, Id, Link, Page};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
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
        return Err(failure(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "invalid GitHub response")
}

/// What `gh` said went wrong.
fn failure(said: &str) -> &'static str {
    let has = |parts: &[&str]| parts.iter().any(|part| said.contains(part));
    if has(&["rate limit", "secondary", "abuse", "HTTP 429"]) {
        "GitHub rate limit"
    } else if has(&["HTTP 401"]) {
        "GitHub login expired"
    } else if has(&["(HTTP 403)", "HTTP 404", "HTTP 410"]) {
        // Without GitHub's own words, `gh` leaves out the brackets, and a 403 can mean anything.
        REFUSED
    } else {
        "GitHub request failed; check gh login and network"
    }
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
    github_selected_tree(account, repo, number, &[repo], &mut in_turn(get), include_links)
}

/// The most issues shown of one tree.
pub(crate) const MOST_ISSUES: usize = 1000;
/// How many lists are asked for together. A read can only be stopped between two of these or by
/// ending the reader.
const TOGETHER: usize = 60;
const LONGEST_LIST: usize = 10;

pub(crate) const DENIED: &str =
    "Access denied. Check the selected repositories or Jira permissions.";
pub(crate) const GONE: &str = "The issue was deleted or moved, or this account can't see it.";
/// `gh` doesn't tell the two apart.
const REFUSED: &str = "GitHub read denied or unavailable";

/// Whether asking again would bring the same answer.
fn refused(reason: &str) -> bool {
    [DENIED, GONE, REFUSED].contains(&reason)
}

/// Reads several GitHub addresses. An error of its own means that nothing can be said about any of
/// them, and one inside is about that address alone.
pub(crate) trait Lists: FnMut(&[String]) -> Check<Vec<Check<Value>>> {}
impl<T: FnMut(&[String]) -> Check<Vec<Check<Value>>>> Lists for T {}

/// Reads one address after the other. Only the links of an issue may be missing for a while.
fn in_turn(get: &mut impl FnMut(&str) -> Check<Value>) -> impl Lists {
    move |paths: &[String]| {
        let mut read = |path: &String| match get(path) {
            Err(reason) if !refused(reason) && !path.contains("/dependencies/") => Err(reason),
            answer => Ok(answer),
        };
        paths.iter().map(&mut read).collect()
    }
}

/// One list of an issue, as far as it could be read.
struct List {
    path: String,
    /// How many entries the issue says it has.
    count: Option<u64>,
    items: Vec<Value>,
    refused: bool,
    /// Its last page was read.
    ended: bool,
}

impl List {
    fn new(path: String, count: Option<u64>) -> Self {
        Self {
            path,
            count,
            items: vec![],
            refused: false,
            ended: count == Some(0),
        }
    }
    /// A list that is known to have entries nobody will see.
    fn skipped() -> Self {
        Self {
            refused: true,
            ..Self::new(String::new(), None)
        }
    }
    fn whole(&self) -> bool {
        self.ended && self.count.is_none_or(|count| count == self.items.len() as u64)
    }
}

/// Reads the lists page by page. Which answer comes first makes no difference.
fn read_lists(lists: &mut [List], read: &mut impl Lists) -> Check<()> {
    let mut pages = vec![0; lists.len()];
    loop {
        let mut wanted = vec![];
        for (ix, list) in lists.iter().enumerate() {
            if list.ended || list.refused || pages[ix] == LONGEST_LIST {
                continue;
            }
            let expected = list.count.map_or(1, |count| count.div_ceil(100) as usize);
            let last = expected.clamp(pages[ix] + 1, LONGEST_LIST);
            for page in pages[ix] + 1..=last {
                wanted.push((ix, format!("{}?per_page=100&page={page}", list.path)));
            }
            pages[ix] = last;
        }
        if wanted.is_empty() {
            return Ok(());
        }
        for part in wanted.chunks(TOGETHER) {
            let paths: Vec<_> = part.iter().map(|(_, path)| path.clone()).collect();
            let answers = read(&paths)?;
            if answers.len() != paths.len() {
                return Err("invalid GitHub response");
            }
            for ((ix, _), answer) in part.iter().zip(answers) {
                let list = &mut lists[*ix];
                // What comes after a missing page would leave a hole.
                if list.refused || list.ended {
                    continue;
                }
                match answer {
                    Ok(Value::Array(items)) => {
                        let last = items.len() < 100;
                        list.items.extend(items);
                        list.ended = last || list.count == Some(list.items.len() as u64);
                    }
                    Ok(_) => return Err("invalid GitHub page"),
                    Err(_) => list.refused = true,
                }
            }
        }
    }
}

/// The repository and number in the address of an issue, wherever it is.
fn address(raw: &Value) -> Option<(&'static str, &str)> {
    let (repo, number) = raw["html_url"]
        .as_str()?
        .strip_prefix("https://github.com/")?
        .split_once("/issues/")?;
    let (owner, name) = repo.split_once('/')?;
    let plain = |text: &str, extra: &[u8]| {
        !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
    };
    let valid = plain(owner, b"-")
        && plain(name, b"_.-")
        && ![".", ".."].contains(&name)
        && number.bytes().all(|b| b.is_ascii_digit());
    valid.then(|| (intern_name(&repo.to_ascii_lowercase()), number))
}

/// An issue of a tree that is being read.
struct Node {
    at: github::Location,
    id: Id,
    raw: Value,
    children: Vec<usize>,
    comments: Vec<Value>,
    gaps: Gaps,
}

impl Node {
    /// `known` holds the repositories issues may be in, and gets the one of this issue.
    fn new(raw: Value, known: &mut Vec<&'static str>) -> Option<Self> {
        let at = github::location(&raw, known).ok().or_else(|| {
            known.push(address(&raw)?.0);
            github::location(&raw, known).ok()
        })?;
        let id = usize::try_from(raw["id"].as_u64()?).ok().filter(|id| *id > 0)?;
        Some(Self {
            at,
            id,
            raw,
            children: vec![],
            comments: vec![],
            gaps: Gaps::default(),
        })
    }
}

/// Reads a tree level by level and shows what can be read. Issues in repositories that weren't
/// selected are shown as their parent lists them, and nothing more is asked about them.
pub(crate) fn github_selected_tree(
    account: &'static str,
    repo: &'static str,
    number: u64,
    repositories: &[&'static str],
    read: &mut impl Lists,
    include_links: bool,
) -> Check<Page> {
    const STRANGE: &str = "unexpected repository or issue";
    let root = format!("/repos/{repo}/issues/{number}");
    let first = read(std::slice::from_ref(&root))?
        .pop()
        .ok_or("invalid GitHub response")??;
    if github::location(&first, repositories).map_err(|_| STRANGE)?.path() != root {
        return Err(STRANGE);
    }
    let mut known = repositories.to_vec();
    let first = Node::new(first, &mut known).ok_or("invalid GitHub ID")?;
    let mut seen = BTreeSet::from([first.at]);
    let mut ids = BTreeSet::from([first.id]);
    let mut nodes = vec![first];
    let mut dependencies = vec![];
    let mut incomplete = false;
    let mut unread = BTreeSet::new();
    let mut more = false;
    let mut level = 0..1;
    while !level.is_empty() {
        let mut lists = vec![];
        for node in &mut nodes[level.clone()] {
            let path = node.at.path();
            if !repositories.contains(&node.at.repo) {
                node.gaps.not_selected = true;
                continue;
            }
            let children = node.raw["sub_issues_summary"]["total"].as_u64();
            lists.push(if ids.len() >= MOST_ISSUES && children.is_some_and(|count| count > 0) {
                more = true;
                List::skipped()
            } else {
                List::new(format!("{path}/sub_issues"), children)
            });
            lists.push(List::new(format!("{path}/comments"), node.raw["comments"].as_u64()));
            for suffix in ["blocked_by", "blocking"] {
                let summary = &node.raw["issue_dependencies_summary"];
                let count = summary[format!("total_{suffix}")]
                    .as_u64()
                    .or_else(|| summary[suffix].as_u64())
                    .filter(|_| include_links)
                    .or((!include_links).then_some(0));
                lists.push(List::new(format!("{path}/dependencies/{suffix}"), count));
            }
        }
        read_lists(&mut lists, read)?;
        let mut lists = lists.into_iter();
        let next = nodes.len();
        for ix in level {
            if nodes[ix].gaps.not_selected {
                continue;
            }
            let [children, comments, blocked_by, blocking] =
                std::array::from_fn(|_| lists.next().expect("four lists for each issue"));
            let mut whole = children.whole();
            for child in children.items {
                let Some(child) = Node::new(child, &mut known) else {
                    whole = false;
                    continue;
                };
                if seen.contains(&child.at) || ids.contains(&child.id) {
                    whole = false;
                    continue;
                }
                if ids.len() >= MOST_ISSUES {
                    more = true;
                    whole = false;
                    break;
                }
                seen.insert(child.at);
                ids.insert(child.id);
                let at = nodes.len();
                nodes[ix].children.push(at);
                nodes.push(child);
            }
            let node = &mut nodes[ix];
            node.gaps.children = !whole;
            node.gaps.comments = !comments.whole();
            node.comments = comments.items;
            for (list, label) in [(blocked_by, "Blocked by"), (blocking, "Blocks")] {
                if !list.whole() {
                    incomplete = true;
                    unread.insert(node.id);
                }
                dependencies.extend(list.items.into_iter().map(|raw| (node.id, label, raw)));
            }
        }
        level = next..nodes.len();
    }
    let mut responses = json!({});
    let mut gaps = BTreeMap::new();
    for node in &mut nodes {
        // The decoder takes a comment that wasn't read for a sign that the tree is partial.
        node.raw["comments"] = json!(node.comments.len());
        gaps.insert(node.id, node.gaps);
    }
    for node in &nodes {
        let path = node.at.path();
        let children: Vec<_> = node.children.iter().map(|child| &nodes[*child].raw).collect();
        responses[format!("{path}/sub_issues")] = json!([children]);
        responses[format!("{path}/comments")] = json!([node.comments]);
    }
    let count = nodes.len();
    responses[&root] = nodes.swap_remove(0).raw;
    let page = github::Replay::from_responses(responses)
        .decode(&known, &[&root], account, None)
        .map_err(|_| "native GitHub decoding failed")?;
    if page.rows().len() != count {
        return Err("incomplete native tree");
    }
    let mut links = vec![];
    let mut previews = vec![];
    for (from, label, mut raw) in dependencies {
        let preview = (|| {
            let (target_repo, number) = address(&raw)?;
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
    Ok(page.with_unread_links(unread).with_gaps(&gaps, more))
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
    #[serde(default, rename = "childrenIncomplete")]
    pub(crate) children_incomplete: bool,
    /// On the root, whether the tree has more issues than are shown.
    #[serde(default)]
    pub(crate) more: bool,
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
    let mut gaps = BTreeMap::new();
    let more = rows.first().is_some_and(|root| root.more);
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
        let children = row.children_incomplete;
        gaps.insert(id, Gaps { children, ..Gaps::default() });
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
                gaps: Gaps::default(),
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
            .with_unread_links(unread)
            .with_gaps(&gaps, more),
    )
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tree_tests;
#[cfg(test)]
pub(crate) use tree_tests::marked;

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
