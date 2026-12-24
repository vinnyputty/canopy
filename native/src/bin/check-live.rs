#[path = "../github.rs"]
pub mod github;
#[path = "../model.rs"]
pub mod model;

#[path = "../live.rs"]
mod live;
use live::*;
use model::Page;
use serde_json::Value;
use std::process::ExitCode;
fn check(
    repo: &'static str,
    number: u64,
    mut get: impl FnMut(&str) -> Check<Value>,
) -> Check<(usize, usize)> {
    verify(|| {
        let page = github_tree("github-cli", repo, number, &mut get, false)?;
        if page.completeness() != model::Completeness::Complete {
            return Err("some issues can't be read");
        }
        if page.rows().iter().any(|row| page.issue(row.id).facts.gaps.comments) {
            return Err("some comments can't be read");
        }
        Ok(page)
    })
}

fn verify(mut load: impl FnMut() -> Check<Page>) -> Check<(usize, usize)> {
    let mut page = load()?;
    let rows = page.rows();
    let id = rows.iter().max_by_key(|r| r.depth).ok_or("empty tree")?.id;
    let mut path = page.ancestors(id).ok_or("invalid search ancestry")?;
    path.push(id);
    let check_path = |page: &Page| -> Check<()> {
        let visible = page.rows();
        let mut remaining = visible.iter();
        for (depth, expected) in path.iter().enumerate() {
            if !remaining.any(|r| r.id == *expected && r.depth == depth) {
                return Err("search lost issue or ancestry");
            }
        }
        Ok(())
    };
    let query = page.issue(id).key;
    page.search(format!("{query}__canopy_no_matching_issue__"));
    if !page.rows().is_empty() {
        return Err("search retained unexpected rows");
    }
    page.search(query.clone());
    check_path(&page)?;
    // Substring search can match a longer issue number first.
    page.choose(id);
    let fresh = load()?;
    if page.root != fresh.root {
        return Err("root changed during refresh");
    }
    page.refresh_from(&fresh);
    if page.selected != id || page.query != query || page.issue(id).key != query {
        return Err("refresh lost search or selection");
    }
    check_path(&page)?;
    page.search(String::new());
    let refreshed = page.rows();
    if !rows
        .iter()
        .map(|r| (r.id, r.parent))
        .eq(refreshed.iter().map(|r| (r.id, r.parent)))
    {
        return Err("tree changed during refresh");
    }
    if refreshed
        .iter()
        .any(|r| page.issue(r.id) != fresh.issue(r.id))
    {
        return Err("refresh kept outdated issue data");
    }
    Ok((
        rows.len(),
        refreshed
            .iter()
            .map(|r| page.issue(r.id).comments.len())
            .sum(),
    ))
}

fn jira_check() -> Check<usize> {
    let snapshots: [Vec<JiraRow>; 2] =
        serde_json::from_reader(std::io::stdin().lock()).map_err(|_| "missing Jira snapshots")?;
    let mut snapshots = snapshots.into_iter();
    verify(|| jira_page(snapshots.next().ok_or("missing Jira snapshot")?)).map(|(count, _)| count)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["jira"] {
        return match jira_check() {
            Ok(count) => {
                let noun = if count == 1 { "issue" } else { "issues" };
                println!("Live read passed: {count} {noun}, 2 reads");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Live read failed: {e}");
                ExitCode::FAILURE
            }
        };
    }
    match arguments(&args).and_then(|(repo, n)| check(repo.to_owned().leak(), n, get)) {
        Ok((issues, comments)) => {
            println!("Live read passed: {issues} issues, {comments} comments, 2 reads");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Live read failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn jira_maps_parents_and_rejects_missing_or_reordered_issues() {
        let row = |id: u64, parent: Option<&str>| JiraRow {
            id: id.to_string(),
            key: format!("A-{id}"),
            title: "Task".into(),
            parent: parent.map(String::from),
            status: "Open".into(),
            done: false,
            who: "Unassigned".into(),
            priority: None,
            body: None,
            comments: vec![],
            comments_incomplete: false,
            links: vec![],
            links_incomplete: false,
            labels: vec![],
            who_id: None,
            status_id: None,
            priority_id: None,
            priority_rank: None,
            children_incomplete: false,
            more: false,
        };
        let first = jira_for("site:first", vec![row(1, None)]).unwrap();
        let second = jira_for("site:second", vec![row(1, None)]).unwrap();
        assert_ne!(
            first.issue(first.root).identity,
            second.issue(second.root).identity
        );
        assert_eq!(verify(|| jira_page(vec![row(1, None)])), Ok((1, 0)));
        assert!(jira_page(vec![row(1, None), row(2, Some("A-3"))]).is_err());
        assert!(jira_page(vec![row(1, None), row(1, Some("A-1"))]).is_err());
        let child = |id| row(id, Some("A-1"));
        assert_eq!(
            verify(|| jira_page(vec![row(1, None), child(2), row(3, Some("A-2")), child(4)])),
            Ok((4, 0))
        );
        let mut reads = [
            vec![row(1, None), child(2), child(3)],
            vec![row(1, None), child(3), child(2)],
        ]
        .into_iter();
        assert_eq!(
            verify(|| jira_page(reads.next().unwrap())),
            Err("tree changed during refresh")
        );
    }

    fn issue(n: u64) -> Value {
        json!({"number":n,"id":1000+n,"html_url":format!("https://github.com/demo/project/issues/{n}"),
        "title":"Test","state":"open","comments":0,"labels":[],"assignees":[],"body":null,"sub_issues_summary":{"total":0},"issue_dependencies_summary":{"blocked_by":0,"blocking":0}})
    }

    #[test]
    fn github_dependencies_preview_and_failed_reads() {
        let mut root = issue(1);
        root["issue_dependencies_summary"]["blocked_by"] = json!(1);
        let page = github_for("test", "demo/project", 1, &mut |path| {
            if path.ends_with("/issues/1") {
                return Ok(root.clone());
            }
            assert!(path.contains("/dependencies/blocked_by?"));
            Ok(json!([issue(2)]))
        })
        .unwrap();
        assert_eq!(page.completeness(), crate::model::Completeness::Complete);
        assert!(
            page.rows()
                .iter()
                .any(|row| page.linked_preview(row.id).is_some())
        );
        let partial = github_for("test", "demo/project", 1, &mut |path| {
            if path.ends_with("/issues/1") {
                Ok(root.clone())
            } else {
                Err("offline")
            }
        })
        .unwrap();
        assert_ne!(partial.completeness(), crate::model::Completeness::Complete);
    }

    #[test]
    fn missing_comments_fail_the_check() {
        fn comments(count: usize) -> Check<Value> {
            Ok(Value::Array(vec![json!({"body": "text"}); count]))
        }
        let run = |answer: fn(u64) -> Check<Value>| {
            let mut root = issue(1);
            root["comments"] = json!(150);
            check("demo/project", 1, |path| match path.rsplit_once("page=") {
                Some((_, page)) => answer(page.parse().unwrap()),
                None => Ok(root.clone()),
            })
        };
        assert_eq!(run(|page| comments(if page == 1 { 100 } else { 50 })), Ok((1, 150)));
        let missing = Err("some comments can't be read");
        assert_eq!(run(|page| comments(if page == 1 { 100 } else { 49 })), missing);
        assert_eq!(run(|_| Err(DENIED)), missing);
        assert_eq!(run(|_| Err("offline")), Err("offline"));
    }

    #[test]
    fn github_link_pages_keep_order_and_refuse_invalid_urls() {
        let page = github_for("test", "demo/project", 1, &mut |path| {
            Ok(match path {
                "/repos/demo/project/issues/1" => {
                    let mut root = issue(1);
                    root["issue_dependencies_summary"]["total_blocking"] = json!(101);
                    root
                }
                "/repos/demo/project/issues/1/dependencies/blocking?per_page=100&page=1" => {
                    Value::Array((2..102).map(issue).collect())
                }
                "/repos/demo/project/issues/1/dependencies/blocking?per_page=100&page=2" => {
                    json!([{"html_url":"https://example.invalid/demo/project/issues/9"}])
                }
                _ => panic!("unexpected GET {path}"),
            })
        })
        .unwrap();
        let links = page.links_for(page.root);
        assert_eq!(links.len(), 101);
        assert_eq!(links[0].1, "Blocks");
        assert_eq!(page.issue(links[99].0).key, "demo/project#101");
        assert!(page.linked_preview(links[100].0).is_none());
        assert!(page.destination(links[100].0).is_err());
        assert_ne!(page.completeness(), crate::model::Completeness::Complete);
    }

    #[test]
    fn jira_link_to_closed_child_reveals_the_formal_row_and_missing_id_stays_unavailable() {
        let rows = serde_json::from_value(json!([
            {"id":"1","key":"DEV-1","title":"Source","status":"Open","done":false,"who":"Owner","links":[
                {"id":"2","key":"OPS-2","title":"Child","direction":"outward","label":"blocks","done":true},
                {"key":"OPS-3","title":"Hidden","direction":"inward","label":"is blocked by"}
            ]},
            {"id":"2","key":"OPS-2","parent":"DEV-1","title":"Child","status":"Closed","done":true,"who":"Owner"}
        ])).unwrap();
        let mut page = jira_page(rows).unwrap();
        let links = page.links_for(1);
        assert_eq!(links[0].1, "→ blocks");
        assert_eq!(page.destination(links[0].0), Ok(2));
        assert_eq!(
            page.destination(links[1].0),
            Err("Linked Jira issue unavailable")
        );
        assert_ne!(page.completeness(), crate::model::Completeness::Complete);
        page.fold(1);
        page.search("child".into());
        assert!(page.reveal(2));
        assert_eq!(page.opened, Some(2));
        assert!(page.query.is_empty() && page.folded.is_empty());
    }

    #[test]
    fn selected_repositories_route_descendant_comments_and_dependencies() {
        for selected in [true, false] {
            let repositories: &[&str] = if selected {
                &["demo/project", "team/storage"]
            } else {
                &["demo/project"]
            };
            let mut requests = Vec::new();
            let result = github_selected_tree(
                "saved",
                "demo/project",
                1,
                repositories,
                &mut |paths: &[String]| {
                    requests.extend_from_slice(paths);
                    let answer = |path: &String| Ok(match path.as_str() {
                        "/repos/demo/project/issues/1" => {
                            let mut root = issue(1);
                            root["sub_issues_summary"]["total"] = json!(1);
                            root
                        }
                        "/repos/demo/project/issues/1/sub_issues?per_page=100&page=1" => {
                            let mut child = issue(1);
                            child["id"] = json!(999);
                            child["html_url"] = json!("https://github.com/team/storage/issues/1");
                            child["comments"] = json!(1);
                            child["issue_dependencies_summary"]["total_blocked_by"] = json!(1);
                            json!([child])
                        }
                        "/repos/team/storage/issues/1/comments?per_page=100&page=1" => {
                            json!([{"body":"storage comment"}])
                        }
                        "/repos/team/storage/issues/1/dependencies/blocked_by?per_page=100&page=1" =>
                        {
                            json!([issue(7)])
                        }
                        _ => panic!("unexpected GET: {path}"),
                    });
                    Ok(paths.iter().map(answer).collect())
                },
                true,
            );
            if selected {
                let page = result.unwrap();
                assert_eq!(page.rows().len(), 3);
                assert_eq!(page.issue(999).comments, vec!["@unknown: storage comment"]);
                assert!(
                    requests
                        .iter()
                        .any(|p| p.contains("storage/issues/1/dependencies"))
                );
            } else {
                assert_eq!(result.unwrap().rows().len(), 2);
                assert_eq!(requests.len(), 2);
            }
        }
    }

    #[test]
    fn same_github_issue_is_distinct_across_accounts() {
        let load = |account| github_for(account, "demo/project", 1, &mut |_| Ok(issue(1))).unwrap();
        let first = load("demo:first");
        let second = load("demo:second");
        assert_ne!(
            first.issue(first.root).identity,
            second.issue(second.root).identity
        );
    }

    #[test]
    fn reads_scoped_pages_and_applies_the_second_snapshot() {
        let mut reads = 0;
        let result = check("demo/project", 1, |path| {
            Ok(match path {
                "/repos/demo/project/issues/1" => {
                    reads += 1;
                    let mut root = issue(1);
                    root["sub_issues_summary"]["total"] = json!(1);
                    root
                }
                "/repos/demo/project/issues/1/sub_issues?per_page=100&page=1" => {
                    let mut child = issue(2);
                    child["comments"] = json!(99 + reads);
                    json!([child])
                }
                "/repos/demo/project/issues/2/comments?per_page=100&page=1" => {
                    Value::Array(vec![json!({"body":"a"}); 100])
                }
                "/repos/demo/project/issues/2/comments?per_page=100&page=2" if reads == 1 => {
                    json!([])
                }
                "/repos/demo/project/issues/2/comments?per_page=100&page=2" => {
                    json!([{"body":"new"}])
                }
                _ => panic!("unexpected GET"),
            })
        });
        assert_eq!(reads, 2);
        assert_eq!(result, Ok((2, 101)));
    }

    #[test]
    fn rejects_other_repositories_before_following_children() {
        for repo in ["a/b/c", "../b", "a/b?", "a/b#", "/b", "a/"] {
            assert!(arguments(&["github".into(), repo.into(), "1".into()]).is_err());
        }
        let mut root = issue(1);
        root["sub_issues_summary"]["total"] = json!(1);
        let mut foreign = issue(2);
        foreign["html_url"] = json!("https://github.com/other/project/issues/2");
        foreign["comments"] = json!(1);
        for page in [json!([foreign]), json!([]), json!([root.clone()])] {
            let mut replies = [root.clone(), page].into_iter();
            assert_eq!(
                check("demo/project", 1, |_| Ok(replies.next().unwrap())),
                Err("some issues can't be read")
            );
        }
    }

    #[test]
    fn second_read_must_succeed_and_preserve_identity() {
        let mut other = issue(1);
        other["id"] = json!(5000);
        for (second, error) in [
            (Ok(other), "root changed during refresh"),
            (Err("access denied"), "access denied"),
        ] {
            let mut replies = [Ok(issue(1)), second].into_iter();
            assert_eq!(
                check("demo/project", 1, |_| replies.next().unwrap()),
                Err(error)
            );
        }
    }
}
