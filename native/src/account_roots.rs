//! Strict issue references scoped to the selected account.

pub const NOT_SELECTED: &str = "Issue repository is not selected";

fn positive(value: &str) -> Result<u64, &'static str> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Expected a positive issue number");
    }
    value
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or("Expected a positive issue number")
}

fn component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn repository(value: &str) -> bool {
    let parts: Vec<_> = value.split('/').collect();
    parts.len() == 2 && parts.iter().all(|p| component(p))
}

pub fn github(repositories: &[String], input: &str) -> Result<(String, u64), &'static str> {
    let input = input.trim();
    let (repo, number) = if let Some(rest) = input.strip_prefix("https://github.com/") {
        let parts: Vec<_> = rest.split('/').collect();
        if parts.len() != 4 || parts[2] != "issues" {
            return Err("Expected a GitHub issue URL");
        }
        (format!("{}/{}", parts[0], parts[1]), positive(parts[3])?)
    } else if let Some((repo, number)) = input.split_once('#') {
        (repo.to_owned(), positive(number)?)
    } else {
        let number = positive(input)?;
        if repositories.len() != 1 {
            return Err("Choose a repository for this issue number");
        }
        (repositories[0].clone(), number)
    };
    if !repository(&repo) {
        return Err("Expected owner/repository");
    }
    let selected = repositories
        .iter()
        .find(|selected| repository(selected) && selected.eq_ignore_ascii_case(&repo))
        .ok_or(NOT_SELECTED)?;
    Ok((selected.clone(), number))
}

fn host(value: &str) -> bool {
    value.contains('.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub fn jira(site: &str, input: &str) -> Result<String, &'static str> {
    if !host(site) {
        return Err("Expected a Jira site host");
    }
    let input = input.trim();
    let key = if let Some(rest) = input.strip_prefix("https://") {
        let (origin, path) = rest.split_once('/').ok_or("Expected a Jira issue URL")?;
        if !origin.eq_ignore_ascii_case(site) {
            return Err("Issue belongs to another Jira site");
        }
        path.strip_prefix("browse/")
            .ok_or("Expected a Jira issue URL")?
    } else {
        input
    };
    let (project, number) = key.split_once('-').ok_or("Expected a Jira issue key")?;
    if project.is_empty()
        || !project.as_bytes()[0].is_ascii_alphabetic()
        || !project
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("Expected a Jira project key");
    }
    let number = positive(number)?;
    Ok(format!("{}-{number}", project.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn github_scoping() {
        let repos = vec!["Owner/Repo".to_owned()];
        for input in [
            "123",
            "owner/repo#123",
            "https://github.com/owner/repo/issues/123",
        ] {
            assert_eq!(github(&repos, input), Ok(("Owner/Repo".into(), 123)));
        }
        for input in [
            "0",
            "-1",
            "18446744073709551616",
            "other/repo#1",
            "https://github.com/owner/repo/issues/1?x",
            "https://github.com/owner/repo/issues/1#x",
            "https://github.com/owner/repo/issues/1/",
            "https://evil/owner/repo/issues/1",
            "../repo#1",
            "owner/repo#1#2",
        ] {
            assert!(github(&repos, input).is_err(), "{input}");
        }
        assert!(github(&[], "1").is_err());
        assert!(github(&["a/b".into(), "c/d".into()], "1").is_err());
        assert!(github(&["../b".into()], "1").is_err());
    }
    #[test]
    fn jira_scoping() {
        for input in ["proj-001", "https://EXAMPLE.atlassian.net/browse/proj-1"] {
            assert_eq!(jira("example.atlassian.net", input), Ok("PROJ-1".into()));
        }
        for input in [
            "PROJ-0",
            "PROJ--1",
            "PROJ-18446744073709551616",
            "1PROJ-1",
            "P-1?x",
            "P-1#x",
            "https://evil.net/browse/P-1",
            "https://example.atlassian.net/browse/P-1/",
            "https://example.atlassian.net:443/browse/P-1",
            "https://user@example.atlassian.net/browse/P-1",
        ] {
            assert!(jira("example.atlassian.net", input).is_err(), "{input}");
        }
        for site in [
            "",
            "https://example.net",
            "example.net/",
            "a..net",
            "-a.net",
        ] {
            assert!(jira(site, "P-1").is_err());
        }
    }
}
