#[path = "../model.rs"]
pub mod model;

use model::{
    Completeness, Connection, Description, Identity, Issue, Link, Page, Project, Provider,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{hint::black_box, io, time::Instant};

#[derive(Deserialize)]
struct Fixture {
    provider: String,
    issues: Vec<Record>,
    root: usize,
    queries: Vec<String>,
    links: Vec<(usize, usize)>,
}

#[derive(Deserialize)]
struct Record {
    key: String,
    parent: usize,
    title: String,
    status: String,
    owner: String,
    body: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data: Fixture = serde_json::from_reader(io::stdin().lock())?;
    let provider = match data.provider.as_str() {
        "github" => Provider::Github,
        "jira" => Provider::Jira,
        _ => return Err("Unknown fixture provider".into()),
    };
    let project = Project {
        connection: Connection {
            provider,
            account: "sample",
        },
        name: "sample",
    };
    let issues: Vec<_> = data
        .issues
        .into_iter()
        .enumerate()
        .map(|(index, r)| Issue {
            id: index + 1,
            parent: r.parent,
            identity: Identity {
                project,
                native_id: r.key.clone(),
            },
            key: r.key,
            title: r.title,
            status: r.status,
            who: r.owner,
            body: Description::Text(r.body),
            done: None,
            priority: None,
            children_unknown: false,
            labels: vec![],
            comments: vec![],
            facts: Default::default(),
        })
        .collect();
    let links: Vec<_> = data
        .links
        .into_iter()
        .map(|(from, to)| Link {
            from,
            target: Ok(issues[to - 1].identity.clone()),
            label: "blocks",
        })
        .collect();
    let mut page = Page::from_issues(&issues, &links, Completeness::Complete, data.root)?;
    let timing = std::env::args().nth(1).as_deref() == Some("time");
    let mut results: Vec<Value> = vec![];
    for query in data.queries {
        page.search(query);
        page.show_links(false);
        if timing {
            black_box(page.rows());
            let mut samples = vec![];
            for _ in 0..5 {
                let start = Instant::now();
                let rows = black_box(page.rows());
                samples.push(start.elapsed().as_secs_f64() * 1000.);
                drop(rows);
            }
            results.push(json!(samples));
        } else {
            let rows: Vec<_> = page
                .rows()
                .into_iter()
                .map(|r| (page.issue(r.id).key, r.depth))
                .collect();
            results.push(json!(rows));
        }
    }
    if !links.is_empty() && !timing {
        page.show_links(true);
        page.clear_search();
        let mut edges = vec![];
        for row in page.rows().into_iter().filter(|row| row.relation.is_some()) {
            edges.push((
                page.issue(row.parent).key,
                row.relation,
                page.issue(page.destination(row.id)?).key,
            ));
        }
        results.push(json!(edges));
    }
    serde_json::to_writer(io::stdout().lock(), &results)?;
    Ok(())
}
