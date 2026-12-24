use crate::model::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

const FIXTURE: &str = include_str!("../fixtures/jira.json");

pub fn load() -> Result<Page, Failure> {
    read(&serde_json::from_str(FIXTURE).map_err(|_| Failure::Invalid)?)
}

fn response(value: &Value) -> Result<&Value, Failure> {
    match value["status"].as_u64() {
        Some(401) => Err(Failure::Expired),
        Some(429) => Err(Failure::RateLimited),
        Some(403 | 404) => Err(Failure::Missing),
        Some(_) => Err(Failure::Offline),
        None if value.is_object() => Ok(value),
        None => Err(Failure::Invalid),
    }
}

fn readable(node: &Value) -> String {
    let kind = node["type"].as_str().unwrap_or_default();
    match kind {
        "text" => node["text"].as_str().unwrap_or_default().into(),
        "hardBreak" => "\n".into(),
        "mention" => node["attrs"]["text"].as_str().unwrap_or_default().into(),
        "doc" | "paragraph" | "heading" | "bulletList" | "orderedList" | "listItem"
        | "codeBlock" | "blockquote" => {
            let separator = if matches!(kind, "paragraph" | "heading" | "codeBlock") {
                ""
            } else {
                "\n"
            };
            node["content"]
                .as_array()
                .into_iter()
                .flatten()
                .map(readable)
                .collect::<Vec<_>>()
                .join(separator)
        }
        _ => String::new(),
    }
}

fn children<'a>(pages: &'a Value, parent: &str) -> Result<(Vec<&'a Value>, bool), Failure> {
    let mut token = "first";
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    loop {
        if !seen.insert(token) {
            return Err(Failure::Invalid);
        }
        let page = match response(&pages[token]) {
            Err(Failure::Missing) => return Ok((result, true)),
            other => other?,
        };
        let Some(items) = page["issues"].as_array() else {
            return Ok((result, true));
        };
        if items.iter().any(|i| i["fields"]["parent"]["id"] != parent) {
            return Err(Failure::Invalid);
        }
        result.extend(items);
        match page["isLast"].as_bool() {
            Some(true) if page["nextPageToken"].is_null() => return Ok((result, false)),
            Some(false) => {
                token = page["nextPageToken"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(Failure::Invalid)?
            }
            _ => return Err(Failure::Invalid),
        }
    }
}

fn read(data: &Value) -> Result<Page, Failure> {
    let mut queue = VecDeque::new();
    for key in ["REL-400", "STORE-500"] {
        let root = response(&data["roots"][key])?;
        if root["key"] != key {
            return Err(Failure::Invalid);
        }
        queue.push_back((0, root));
    }
    let mut issues = Vec::new();
    let mut edges = Vec::new();
    let mut keys = HashMap::new();
    let mut partial = false;
    let mut selected = None;
    while let Some((parent, raw)) = queue.pop_front() {
        let native_id = raw["id"].as_str().ok_or(Failure::Invalid)?;
        let id = native_id.parse::<Id>().map_err(|_| Failure::Invalid)?;
        let key = raw["key"].as_str().ok_or(Failure::Invalid)?;
        let f = &raw["fields"];
        let (name, priority) = match f["project"]["key"].as_str() {
            Some("REL") => ("REL", &f["priority"]["name"]),
            Some("STORE") => ("STORE", &f["customfield_10420"]["value"]),
            _ => return Err(Failure::Invalid),
        };
        if key
            .split_once('-')
            .is_none_or(|(project, num)| project != name || num.parse::<u64>().is_err())
        {
            return Err(Failure::Invalid);
        }
        let identity = Identity {
            project: Project {
                connection: Connection {
                    provider: Provider::Jira,
                    account: "sample.invalid",
                },
                name,
            },
            native_id: native_id.into(),
        };
        if keys.insert(key, identity.clone()).is_some() {
            return Err(Failure::Invalid);
        }
        if key == "REL-419" {
            selected = Some(id)
        }
        let (children, children_unknown) = children(&data["search"][native_id], native_id)?;
        partial |= children_unknown;
        queue.extend(children.into_iter().map(|child| (id, child)));
        if let Some(links) = f["issuelinks"].as_array() {
            for link in links {
                let (target, label) = if link["type"]["inward"] == "is blocked by"
                    && link.get("inwardIssue").is_some()
                {
                    (&link["inwardIssue"], "Blocked by")
                } else if link["type"]["outward"] == "blocks" && link.get("outwardIssue").is_some()
                {
                    (&link["outwardIssue"], "Blocks")
                } else {
                    partial = true;
                    continue;
                };
                edges.push((id, target["key"].as_str(), label));
            }
        } else {
            partial = true
        }
        let comments: Vec<_> = f["comment"]["comments"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                format!(
                    "{}: {}",
                    c["author"]["displayName"].as_str().unwrap_or("Unknown"),
                    readable(&c["body"])
                )
            })
            .collect();
        partial |= f["comment"]["total"].as_u64() != Some(comments.len() as u64);
        let title = f["summary"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or(Failure::Invalid)?;
        let status = f["status"]["name"].as_str().unwrap_or_else(|| {
            partial = true;
            "Unknown"
        });
        let body = match f.get("description") {
            None => {
                partial = true;
                Description::Unavailable
            }
            Some(v) => Description::Rich(readable(v)),
        };
        issues.push(Issue {
            id,
            parent,
            identity,
            key: key.into(),
            title: title.into(),
            status: status.into(),
            done: match f["status"]["statusCategory"]["key"].as_str() {
                Some("done") => Some(true),
                Some("new" | "indeterminate") => Some(false),
                _ => {
                    partial = true;
                    None
                }
            },
            priority: priority.as_str().map(str::to_owned),
            children_unknown,
            who: f["assignee"]["displayName"]
                .as_str()
                .unwrap_or("Unassigned")
                .into(),
            body,
            labels: vec![],
            comments,
            facts: Default::default(),
        });
    }
    let links: Vec<_> = edges
        .into_iter()
        .map(|(from, key, label)| {
            let target = key
                .and_then(|k| keys.get(k))
                .cloned()
                .ok_or("Linked Jira issue unavailable");
            partial |= target.is_err();
            Link {
                from,
                target,
                label,
            }
        })
        .collect();
    let completeness = if partial {
        Completeness::Partial { next_cursor: None }
    } else {
        Completeness::Complete
    };
    Page::from_issues(
        &issues,
        &links,
        completeness,
        selected.unwrap_or(issues[0].id),
    )
    .map_err(|_| Failure::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        serde_json::from_str(FIXTURE).unwrap()
    }

    #[test]
    fn paginated_hierarchy_and_one_hop_links() {
        let page = load().unwrap();
        assert_eq!(page.completeness(), Completeness::Complete);
        assert_eq!(page.roots(), [400, 500]);
        assert_eq!(
            page.rows()
                .iter()
                .filter(|r| r.relation.is_none())
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            [400, 402, 417, 419, 423, 410, 428]
        );
        let issue = page.issue(419);
        assert_eq!(
            (
                issue.key.as_str(),
                issue.who.as_str(),
                issue.status.as_str()
            ),
            ("REL-419", "Mira Chen", "Blocked")
        );
        assert_eq!(issue.priority.as_deref(), Some("High"));
        assert_eq!(
            issue.comments,
            ["Sam Lee: Verify the checksum after reconnecting."]
        );
        assert_eq!(
            issue.body,
            Description::Rich("Resume from the last confirmed offset.".into())
        );
        let (link, label) = page.links_for(419)[0];
        assert_eq!(label, "Blocked by");
        assert!(page.links_for(link).is_empty());
        let storage = page.navigate(link).unwrap();
        assert_eq!((storage.root, storage.selected), (500, 514));
        assert_eq!(storage.issue(514).priority.as_deref(), Some("Normal"));
        assert_eq!(storage.issue(514).who, "Unassigned");
        assert_eq!(storage.issue(514).body, Description::Rich(String::new()));
        let (reverse, label) = storage.links_for(514)[0];
        assert_eq!(label, "Blocks");
        assert_eq!(storage.destination(reverse), Ok(419));
    }

    #[test]
    fn incomplete_children_are_distinct_from_empty_results() {
        for fault in [json!({"status":403}), json!({"status":404}), json!({})] {
            let mut data = fixture();
            data["search"]["400"]["more"] = fault;
            let page = read(&data).unwrap();
            assert!(matches!(page.completeness(), Completeness::Partial { .. }));
            assert!(page.issue(400).children_unknown);
            assert!(!page.issue(417).children_unknown);
            assert_eq!(page.selected, 419);
            assert!(!page.rows().iter().any(|r| r.id == 410));
        }
        let mut data = fixture();
        data["search"]["512"]["first"] = json!({"status":403});
        let page = read(&data).unwrap();
        assert!(page.navigate(page.links_for(419)[0].0).is_err());
        assert!(page.issue(512).children_unknown);
        let mut data = fixture();
        data["search"]["402"]["first"] = json!({"status":404});
        assert_eq!(read(&data).unwrap().selected, 400);
    }

    #[test]
    fn malformed_pages_and_ambiguous_issues_fail_closed() {
        for (pointer, value) in [
            ("/roots/REL-400/key", json!("REL-22")),
            ("/roots/REL-400/fields/project/key", json!("OTHER")),
            ("/roots/REL-400/fields/summary", json!(" ")),
            ("/search/400/first/nextPageToken", json!("")),
            ("/search/400/first/nextPageToken", json!("first")),
            ("/search/400/more/isLast", json!(false)),
            ("/search/400/more/issues/0/fields/parent/id", json!("500")),
            ("/search/400/more/issues/0/key", json!("STORE-410")),
            ("/search/400/more/issues/0/key", json!("REL-402")),
            ("/search/400/more/issues/0/id", json!("x")),
            ("/search/400/more/issues/0/id", json!("402")),
        ] {
            let mut data = fixture();
            data["search"]["400"][""] = json!({"issues":[],"isLast":true});
            *data.pointer_mut(pointer).unwrap() = value;
            assert_eq!(read(&data).err(), Some(Failure::Invalid), "{pointer}");
        }
        for (code, error) in [
            (401, Failure::Expired),
            (403, Failure::Missing),
            (404, Failure::Missing),
            (429, Failure::RateLimited),
            (500, Failure::Offline),
        ] {
            let mut data = fixture();
            data["roots"]["REL-400"] = json!({"status":code});
            assert_eq!(read(&data).err(), Some(error));
        }
        let mut data = fixture();
        data["search"]["400"]["more"] = json!({"status":429});
        assert_eq!(read(&data).err(), Some(Failure::RateLimited));
    }

    #[test]
    fn completion_uses_project_status_category() {
        let mut data = fixture();
        let status = &mut data["search"]["402"]["first"]["issues"][0]["fields"]["status"];
        status["name"] = json!("Shipped");
        assert!(!read(&data).unwrap().tasks().contains(&417));
        data["search"]["402"]["first"]["issues"][0]["fields"]["status"]["statusCategory"]["key"] =
            json!("new");
        assert!(read(&data).unwrap().tasks().contains(&417));
        data["search"]["402"]["first"]["issues"][0]["fields"]["status"]["statusCategory"]["key"] =
            json!("unrecognized");
        let partial = read(&data).unwrap();
        assert!(!partial.tasks().contains(&417));
        assert_ne!(partial.completeness(), Completeness::Complete);
    }

    #[test]
    fn partial_fields_and_plain_text_only() {
        for field in ["description", "status", "issuelinks", "comment"] {
            let mut data = fixture();
            data["roots"]["REL-400"]["fields"]
                .as_object_mut()
                .unwrap()
                .remove(field);
            let page = read(&data).unwrap();
            assert!(
                matches!(page.completeness(), Completeness::Partial { .. }),
                "{field}"
            );
        }
        let doc = json!({"type":"doc","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Read ","marks":[{"type":"link","attrs":{"href":"private"}}]},
            {"type":"mention","attrs":{"text":"@Sam"}},{"type":"hardBreak"},
            {"type":"text","text":"today"},{"type":"media","attrs":{"url":"private"}}
        ]},{"type":"heading","content":[{"type":"text","text":"Next"}]}]});
        assert_eq!(readable(&doc), "Read @Sam\ntoday\nNext");
    }
}
