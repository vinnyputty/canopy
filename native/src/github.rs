use crate::model::*;
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};

const REPOS: [&str; 2] = ["team/relay", "team/storage"];
const ROOTS: [&str; 2] = [
    "/repos/team/relay/issues/400",
    "/repos/team/storage/issues/500",
];

pub struct Replay {
    responses: Value,
}

impl Replay {
    pub fn new() -> Self {
        Self::from_responses(serde_json::from_str(include_str!("../fixtures/github.json")).unwrap())
    }

    pub fn from_responses(responses: Value) -> Self {
        Self { responses }
    }

    fn read(&self, path: &str) -> Result<&Value, Failure> {
        let response = self.responses.get(path).ok_or(Failure::Missing)?;
        Self::response(response)
    }

    fn response(response: &Value) -> Result<&Value, Failure> {
        match response["status"].as_u64() {
            Some(401) => Err(Failure::Expired),
            Some(429) => Err(Failure::RateLimited),
            Some(403 | 404 | 410) => Err(Failure::Missing),
            Some(_) => Err(Failure::Offline),
            None => Ok(response),
        }
    }

    pub fn verify(&self) -> Result<(), Failure> {
        if self.read("/user")?["login"] != "sample-user" {
            return Err(Failure::Expired);
        }
        for repo in REPOS {
            self.read(&format!("/repos/{repo}/issues"))?
                .as_array()
                .ok_or(Failure::Invalid)?;
        }
        Ok(())
    }

    // Each outer entry represents one HTTP page. Unlisted collections are empty.
    fn pages(&self, path: &str, partial: &mut bool) -> Result<Vec<&Value>, Failure> {
        if self.responses.get(path).is_none() {
            return Ok(vec![]);
        }
        let pages = match self.read(path) {
            Err(Failure::Missing) => {
                *partial = true;
                return Ok(vec![]);
            }
            other => other?,
        };
        let mut records = vec![];
        for page in pages.as_array().ok_or(Failure::Invalid)? {
            match Self::response(page) {
                Ok(Value::Array(items)) => records.extend(items),
                Err(error @ (Failure::Expired | Failure::RateLimited)) => return Err(error),
                _ => {
                    *partial = true;
                    break;
                }
            }
        }
        Ok(records)
    }

    pub fn load(&self) -> Result<Page, Failure> {
        self.decode(&REPOS, &ROOTS, "sample-user", Some((REPOS[0], 419)))
    }

    pub fn decode(
        &self,
        repos: &[&'static str],
        roots: &[&str],
        account: &'static str,
        selection: Option<(&str, u64)>,
    ) -> Result<Page, Failure> {
        let mut queue = VecDeque::new();
        for &path in roots {
            let root = self.read(path)?;
            if location(root, repos)?.path() != path {
                return Err(Failure::Invalid);
            }
            queue.push_back((0, root));
        }
        let mut issues = vec![];
        let mut edges = vec![];
        let mut known = BTreeMap::new();
        let mut partial = false;
        let mut selected = None;
        while let Some((parent, raw)) = queue.pop_front() {
            let at = location(raw, repos)?;
            let id = raw["id"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or(Failure::Invalid)?;
            let identity = Identity {
                project: Project {
                    connection: Connection {
                        provider: Provider::Github,
                        account,
                    },
                    name: at.repo,
                },
                native_id: id.to_string(),
            };
            if let Some((previous, previous_parent)) = known.get(&at) {
                if previous != &identity || *previous_parent != parent {
                    partial = true;
                }
                continue;
            }
            if selection == Some((at.repo, at.number)) {
                selected = Some(id);
            }
            known.insert(at, (identity.clone(), parent));
            let path = at.path();
            let mut comments = vec![];
            if raw["comments"].as_u64().unwrap_or(0) > 0 {
                for comment in self.pages(&format!("{path}/comments"), &mut partial)? {
                    let Some(body) = comment["body"].as_str() else {
                        partial = true;
                        continue;
                    };
                    comments.push(format!(
                        "@{}: {body}",
                        comment["user"]["login"].as_str().unwrap_or("unknown")
                    ));
                }
                partial |= Some(comments.len() as u64) != raw["comments"].as_u64();
            }
            partial |= ["body", "assignees", "labels", "comments"]
                .iter()
                .any(|key| raw.get(key).is_none());
            let assignees = raw["assignees"].as_array().map(|people| {
                let person = |raw: &Value| {
                    Some(Person {
                        id: raw["id"].as_u64()?.to_string(),
                        name: raw["login"].as_str()?.into(),
                    })
                };
                people.iter().map(person).collect::<Option<_>>()
            });
            let logins = fields(&raw["assignees"], "login");
            let title = raw["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    partial = true;
                    "Untitled issue"
                });
            let (status, done) = match raw["state"].as_str() {
                Some("open") => ("Open", Some(false)),
                Some("closed") => ("Closed", Some(true)),
                _ => {
                    partial = true;
                    ("Unknown", None)
                }
            };
            issues.push(Issue {
                id,
                parent,
                identity,
                key: format!("{}#{}", at.repo, at.number),
                title: title.into(),
                status: status.into(),
                done,
                priority: None,
                children_unknown: false,
                who: if logins.is_empty() {
                    "Unassigned".into()
                } else {
                    logins.join(", ")
                },
                body: Description::Text(raw["body"].as_str().unwrap_or_default().into()),
                labels: fields(&raw["labels"], "name"),
                comments,
                facts: Facts {
                    assignees: assignees.flatten(),
                    status_id: raw["state"].as_str().map(str::to_owned),
                    ..Facts::default()
                },
            });
            let mut children_unknown = false;
            for child in self.pages(&format!("{path}/sub_issues"), &mut children_unknown)? {
                if location(child, repos).is_ok() {
                    queue.push_back((id, child))
                } else {
                    children_unknown = true
                }
            }
            issues.last_mut().unwrap().children_unknown = children_unknown;
            partial |= children_unknown;
            for (suffix, label) in [("blocked_by", "Blocked by"), ("blocking", "Blocks")] {
                for target in self.pages(&format!("{path}/dependencies/{suffix}"), &mut partial)? {
                    edges.push((id, label, location(target, repos)));
                }
            }
            let query = format!(
                "relatesTo https://github.com/{}/issues/{}",
                at.repo, at.number
            );
            if self.responses.get(&query).is_some() {
                let response = self.read(&query)?;
                let related = &response["data"]["repository"]["issue"]["relatesTo"];
                partial |=
                    related["pageInfo"]["hasNextPage"] != false || !response["errors"].is_null();
                if let Some(nodes) = related["nodes"].as_array() {
                    for node in nodes {
                        edges.push((id, "Related", parse_url(&node["url"], repos)))
                    }
                } else {
                    partial = true;
                }
            }
        }
        let links = edges
            .into_iter()
            .map(|(from, label, target)| {
                let target = target
                    .ok()
                    .and_then(|at| known.get(&at))
                    .map(|(identity, _)| identity.clone())
                    .ok_or("Linked issue unavailable");
                partial |= target.is_err();
                Link {
                    from,
                    target,
                    label,
                }
            })
            .collect::<Vec<_>>();
        let state = if partial {
            Completeness::Partial { next_cursor: None }
        } else {
            Completeness::Complete
        };
        let selected = selected.unwrap_or(issues.first().ok_or(Failure::Missing)?.id);
        Page::from_issues(&issues, &links, state, selected).map_err(|_| Failure::Invalid)
    }
}

fn fields(raw: &Value, field: &str) -> Vec<String> {
    raw.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v[field].as_str().map(str::to_owned))
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Location {
    pub(crate) repo: &'static str,
    number: u64,
}
impl Location {
    pub(crate) fn path(self) -> String {
        format!("/repos/{}/issues/{}", self.repo, self.number)
    }
}
fn parse_url(value: &Value, repos: &[&'static str]) -> Result<Location, Failure> {
    let (repo, number) = value
        .as_str()
        .and_then(|s| s.strip_prefix("https://github.com/"))
        .and_then(|s| s.split_once("/issues/"))
        .ok_or(Failure::Invalid)?;
    let repo = repos
        .iter()
        .copied()
        .find(|r| r.eq_ignore_ascii_case(repo))
        .ok_or(Failure::Missing)?;
    let number = number
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Failure::Invalid)?;
    Ok(Location { repo, number })
}
pub(crate) fn location(raw: &Value, repos: &[&'static str]) -> Result<Location, Failure> {
    let at = parse_url(&raw["html_url"], repos)?;
    if raw["number"] != at.number || !raw["pull_request"].is_null() {
        return Err(Failure::Invalid);
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const CHILDREN: &str = "/repos/team/relay/issues/402/sub_issues";
    const BLOCKERS: &str = "/repos/team/relay/issues/419/dependencies/blocked_by";

    #[test]
    fn github_paths_and_context() {
        let replay = Replay::new();
        replay.verify().unwrap();
        let mut page = replay.load().unwrap();
        assert_eq!(page.completeness(), Completeness::Complete);
        assert!(!page.issue(402).children_unknown);
        let ids = |p: &Page| {
            p.rows()
                .iter()
                .map(|r| p.destination(r.id).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&page),
            [400, 402, 417, 419, 423, 514, 421, 522, 410, 428, 431]
        );
        let transfer = page.issue(419);
        assert_eq!(transfer.key, "team/relay#419");
        assert_eq!(transfer.labels, ["sync", "blocked"]);
        assert_eq!(transfer.who, "mira-chen");
        assert!(transfer.comments[0].contains("@jo: The transfer"));
        assert_eq!(page.issue(423).key, "team/storage#423");
        assert_eq!(page.issue(428).status, "Closed");
        let (linked, label) = page.links_for(419)[0];
        assert_eq!(label, "Blocked by");
        let storage = page.navigate(linked).unwrap();
        assert_eq!((storage.root, storage.selected), (500, 514));
        assert_eq!(storage.links_for(514)[0].1, "Blocks");
        assert_eq!(storage.links_for(522)[0].1, "Related");
        page.search("checksum".into());
        assert_eq!(ids(&page), [400, 402, 419, 423, 410, 428]);
    }

    #[test]
    fn assignees_keep_the_id_that_tells_people_apart() {
        fn number(node: &mut Value) {
            match node {
                Value::Object(fields) => {
                    if fields.contains_key("login") {
                        fields.insert("id".into(), 7.into());
                    }
                    fields.values_mut().for_each(number);
                }
                Value::Array(items) => items.iter_mut().for_each(number),
                _ => {}
            }
        }
        let mut replay = Replay::new();
        // Without an ID nobody is identified, whatever the name says.
        assert_eq!(replay.load().unwrap().issue(419).facts.assignees, None);
        number(&mut replay.responses);
        let page = replay.load().unwrap();
        let mira = Person {
            id: "7".into(),
            name: "mira-chen".into(),
        };
        assert_eq!(page.issue(419).facts.assignees, Some(vec![mira]));
        assert_eq!(page.issue(428).facts.status_id.as_deref(), Some("closed"));
    }

    #[test]
    fn issue_numbers_are_local_to_the_repository() {
        let mut replay = Replay::new();
        replay.responses[ROOTS[0]]["id"] = json!(20400);
        let cross = &mut replay.responses["/repos/team/relay/issues/419/sub_issues"][0][0];
        cross["number"] = json!(419);
        cross["html_url"] = json!("https://github.com/team/storage/issues/419");
        cross["assignees"] = json!([{"login":"a"},{"login":"b"}]);
        let mut page = replay.load().unwrap();
        assert_eq!(page.roots(), [20400, 500]);
        page.search("team/storage#419".into());
        assert_eq!(page.selected, 423);
        assert_eq!(page.issue(423).who, "a, b");
        assert_eq!(page.issue(419).key, "team/relay#419");
        assert_ne!(page.issue(423).identity, page.issue(419).identity);
    }

    #[test]
    fn unavailable_and_out_of_scope_data_stay_partial() {
        for target in [
            Value::Null,
            json!({"html_url":"https://github.com/other/private/issues/5","number":5}),
            json!({"html_url":"https://github.com/team/storage/issues/999","number":999}),
        ] {
            let mut replay = Replay::new();
            replay.responses[BLOCKERS][0][0] = target;
            let p = replay.load().unwrap();
            assert_ne!(p.completeness(), Completeness::Complete);
            assert_eq!(
                p.destination(p.links_for(419)[0].0),
                Err("Linked issue unavailable")
            );
        }
        let mut replay = Replay::new();
        replay.responses[CHILDREN][1] = json!({"status":404});
        replay.responses[CHILDREN][0][0]["title"] = Value::Null;
        replay.responses[CHILDREN][0][0]["assignees"] = Value::Null;
        replay.responses["/repos/team/relay/issues/419/comments"] = json!({"status":403});
        let page = replay.load().unwrap();
        assert!(page.issue(402).children_unknown);
        assert!(!page.issue(417).children_unknown);
        assert_eq!(page.issue(417).title, "Untitled issue");
        assert_eq!(page.issue(417).who, "Unassigned");
        assert!(!page.rows().iter().any(|r| r.id == 421));
        assert!(page.issue(419).comments.is_empty());
        assert_ne!(page.completeness(), Completeness::Complete);
    }

    #[test]
    fn later_page_errors_and_untrusted_targets() {
        let mut replay = Replay::new();
        for (status, reason) in [(401, Failure::Expired), (429, Failure::RateLimited)] {
            replay.responses[CHILDREN][1] = json!({"status":status});
            assert_eq!(replay.load().err(), Some(reason));
        }
        let mut replay = Replay::new();
        replay.responses[CHILDREN][1][0]["html_url"] =
            json!("https://example.com/team/relay/issues/421");
        let p = replay.load().unwrap();
        assert_ne!(p.completeness(), Completeness::Complete);
        assert!(!p.rows().iter().any(|row| row.id == 421));
        let mut replay = Replay::new();
        replay.responses[CHILDREN][1][0] = replay.responses[ROOTS[0]].clone();
        let p = replay.load().unwrap();
        assert_ne!(p.completeness(), Completeness::Complete);
        assert_eq!(p.rows().iter().filter(|r| r.id == 400).count(), 1);
    }

    #[test]
    fn verification_and_read_failures_are_sanitized() {
        let mut replay = Replay::new();
        replay.responses["/user"] = json!({"login":"different"});
        assert_eq!(replay.verify(), Err(Failure::Expired));
        for (status, expected) in [
            (401, Failure::Expired),
            (403, Failure::Missing),
            (404, Failure::Missing),
            (410, Failure::Missing),
            (429, Failure::RateLimited),
            (500, Failure::Offline),
        ] {
            let mut replay = Replay::new();
            let error = json!({"status":status,"message":"sensitive provider response"});
            replay.responses["/repos/team/storage/issues"] = error.clone();
            replay.responses[ROOTS[0]] = error;
            assert_eq!(replay.verify(), Err(expected));
            assert_eq!(replay.load().err(), Some(expected));
            assert!(!expected.message(Provider::Github).contains("sensitive"));
        }
        let mut replay = Replay::new();
        replay.responses[ROOTS[0]]["number"] = json!(500);
        assert_eq!(replay.load().err(), Some(Failure::Invalid));
        let mut replay = Replay::new();
        replay.responses[CHILDREN][0][0]["id"] = json!(400);
        assert_eq!(replay.load().err(), Some(Failure::Invalid));
    }
}
