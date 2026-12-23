use crate::desk::edit::Problem;
use crate::{
    account_roots, account_store,
    live::{self, Check},
    model::{Page, Provider},
    pilot::{Reader, Session},
    profile::Profile,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const EXPIRED: &str = "Access expired. Reconnect this account.";
const INVALID: &str = "Invalid account data. Saved accounts were left alone.";

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    pub provider: String,
    pub repositories: Vec<String>,
    pub site: String,
    pub email: String,
    pub scoped: bool,
    pub token: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub credentials: Credentials,
    pub id: String,
    pub label: String,
    #[serde(skip)]
    pub temporary: bool,
}

/// Sends a new title to the provider, or only checks whether one arrived.
pub(crate) type EditTitle =
    fn(&Account, &crate::model::Issue, &str, &str, bool) -> Result<(), Problem>;

impl Credentials {
    pub fn scope(&self) -> &str {
        if self.provider == "github" {
            self.repositories
                .first()
                .and_then(|s| s.split_once('/'))
                .map_or("", |r| r.0)
        } else {
            &self.site
        }
    }
    pub fn validate(&self) -> Check<()> {
        if self.token.is_empty()
            || self.token.len() > 16384
            || self.token.contains(char::is_whitespace)
            || self.token.contains(char::is_control)
        {
            return Err("Enter a valid token.");
        }
        match self.provider.as_str() {
            "github"
                if self.repositories.len() <= 100
                    && !self.scope().is_empty()
                    && self.repositories.iter().all(|r| {
                        r.split_once('/')
                            .is_some_and(|(owner, _)| owner == self.scope())
                            && account_roots::github(std::slice::from_ref(r), "1").is_ok()
                    }) =>
            {
                Ok(())
            }
            "github" => Err("Enter up to 100 owner/repository names for one owner."),
            "jira"
                if self.email.contains('@')
                    && !self.email.contains([':', '\n', '\r'])
                    && self.site.ends_with(".atlassian.net")
                    && self.site.split('.').count() == 3
                    && account_roots::jira(&self.site, "TEST-1").is_ok() =>
            {
                Ok(())
            }
            _ => Err("Enter your Jira Cloud site and Atlassian email."),
        }
    }
}

fn request(reader: &mut Reader, message: Value) -> Check<Value> {
    let mut response = reader.exchange(&message)?;
    if response["ok"] == true {
        return Ok(response["data"].take());
    }
    Err(match response["error"].as_str() {
        Some("expired") => EXPIRED,
        Some("denied") => "Access denied. Check the selected repositories or Jira permissions.",
        Some("limited") => "Read limit reached. Try again later.",
        Some("offline") => "Provider unavailable. Check your network and retry.",
        _ => "Check your connection details and token type.",
    })
}

fn reader() -> Check<Reader> {
    let bundled = std::env::current_exe().ok().and_then(|exe| {
        exe.parent()
            .map(|dir| dir.join("../Resources/account-reader"))
    });
    if let Some(path) = bundled.filter(|path| path.is_file()) {
        return Reader::launch(path.to_str().ok_or("Invalid application path")?, &[]);
    }
    if std::env::args_os().len() == 1 {
        return Err("Application provider reader is missing.");
    }
    let path = option_env!("CANOPY_ACCOUNT_READER")
        .ok_or("Use bazel run //native:pilot to open Accounts.")?;
    Reader::launch(path, &[])
}

impl Account {
    fn same(&self, other: &Self) -> bool {
        self.id == other.id
            && self.credentials.provider == other.credentials.provider
            && self
                .credentials
                .scope()
                .eq_ignore_ascii_case(other.credentials.scope())
    }
    pub fn verify(credentials: Credentials) -> Check<Self> {
        credentials.validate()?;
        let user = request(
            &mut reader()?,
            json!({"action":"verify","account":credentials}),
        )?;
        let field = |key: &str| {
            user[key]
                .as_str()
                .filter(|s| !s.is_empty() && !s.contains(char::is_control))
                .map(str::to_owned)
                .ok_or("Invalid provider identity.")
        };
        Ok(Self {
            credentials,
            id: field("id")?,
            label: field("label")?,
            temporary: false,
        })
    }
    pub(crate) fn edit_title(
        &self,
        issue: &crate::model::Issue,
        original: &str,
        value: &str,
        check_only: bool,
    ) -> Result<(), Problem> {
        self.edit_with(issue, original, value, check_only, |message| {
            reader()?.exchange(&message)
        })
    }

    fn edit_with(
        &self,
        issue: &crate::model::Issue,
        original: &str,
        value: &str,
        check_only: bool,
        send: impl FnOnce(Value) -> Check<Value>,
    ) -> Result<(), Problem> {
        let c = &self.credentials;
        let project = issue.identity.project;
        if self.temporary
            || c.validate().is_err()
            || project.connection.account != format!("{}:{}", c.scope(), self.id)
        {
            return Err(Problem::Denied);
        }
        if value.trim().is_empty()
            || value.contains(char::is_control)
            || value.chars().count() > if c.provider == "jira" { 255 } else { 256 }
        {
            return Err(Problem::Invalid);
        }
        match (c.provider.as_str(), project.connection.provider) {
            ("github", Provider::Github) => {
                let (repo, _) = account_roots::github(&c.repositories, &issue.key)
                    .map_err(|_| Problem::Denied)?;
                if !repo.eq_ignore_ascii_case(project.name) {
                    return Err(Problem::Denied);
                }
            }
            ("jira", Provider::Jira) => {
                if account_roots::jira(&c.site, &issue.key).as_ref() != Ok(&issue.key)
                    || !issue.key.starts_with(&format!("{}-", project.name))
                {
                    return Err(Problem::Denied);
                }
            }
            _ => return Err(Problem::Denied),
        }
        let reply=send(json!({"action":"title","account":c,"key":issue.key,"id":issue.identity.native_id,"original":original,"value":value,"checkOnly":check_only})).map_err(|_|Problem::Unknown)?;
        if reply["ok"] != true {
            return Err(match reply["error"].as_str() {
                Some("expired" | "denied") => Problem::Denied,
                Some("invalid") => Problem::Invalid,
                _ => Problem::Unknown,
            });
        }
        match reply["data"].as_str() {
            Some(now) if now == value => Ok(()),
            Some(now) if now == original => Err(Problem::Retry),
            Some(now) => Err(Problem::Conflict(now.to_string())),
            None => Err(Problem::Unknown),
        }
    }

    pub fn session(&self, input: &str) -> Check<(Session, Provider, Page)> {
        let c = self.credentials.clone();
        let identity = live::intern_name(&format!("{}:{}", c.scope(), self.id));
        let (session, provider) = if c.provider == "github" {
            let (repo, n) = account_roots::github(&c.repositories, input)?;
            let repo = live::intern_name(&repo);
            let repositories: Vec<_> = c
                .repositories
                .iter()
                .map(|repo| live::intern_name(repo))
                .collect();
            let mut worker = reader()?;
            (
                Session::routed(move |target| {
                    let (repo, n) = if let Some(issue) = target {
                        if issue.identity.project.connection.provider != Provider::Github
                            || issue.identity.project.connection.account != identity
                        {
                            return Err("Issue repository is not selected");
                        }
                        let (repo, n) = account_roots::github(&c.repositories, &issue.key)?;
                        (live::intern_name(&repo), n)
                    } else {
                        (repo, n)
                    };
                    live::github_selected_tree(
                        identity,
                        repo,
                        n,
                        &repositories,
                        &mut |path| {
                            request(
                                &mut worker,
                                json!({"action":"github","account":c,"path":path}),
                            )
                        },
                        true,
                    )
                }),
                Provider::Github,
            )
        } else {
            let key = account_roots::jira(&c.site, input)?;
            let mut worker = reader()?;
            (
                Session::routed(move |target| {
                    let key = if let Some(issue) = target {
                        if issue.identity.project.connection.provider != Provider::Jira
                            || issue.identity.project.connection.account != identity
                        {
                            return Err("Issue belongs to another Jira site");
                        }
                        account_roots::jira(&c.site, &issue.key)?
                    } else {
                        key.clone()
                    };
                    let data =
                        request(&mut worker, json!({"action":"jira","account":c,"key":key}))?;
                    live::jira_for(
                        identity,
                        serde_json::from_value(data).map_err(|_| "Invalid Jira response")?,
                    )
                }),
                Provider::Jira,
            )
        };
        let page = session.read()?;
        Ok((session, provider, page))
    }
}

#[derive(Clone, Default)]
pub struct Book {
    pub entries: Vec<Account>,
    original: Option<Vec<u8>>,
}

impl Book {
    pub fn load(profile: &Profile) -> Check<Self> {
        Self::decode(account_store::load(profile)?)
    }
    fn decode(original: Option<Vec<u8>>) -> Check<Self> {
        let entries: Vec<Account> = match &original {
            None => vec![],
            Some(data) => serde_json::from_slice(data).map_err(|_| INVALID)?,
        };
        for (i, a) in entries.iter().enumerate() {
            if a.id.is_empty()
                || a.label.is_empty()
                || a.credentials.validate().is_err()
                || entries[..i].iter().any(|b| a.same(b))
            {
                return Err(INVALID);
            }
        }
        Ok(Self { entries, original })
    }
    pub fn put(&mut self, account: Account, replace: Option<usize>) -> Check<usize> {
        if let Some(i) = replace {
            if !self
                .entries
                .get(i)
                .is_some_and(|a| a.same(&account) && a.temporary == account.temporary)
            {
                return Err("Reconnect with the same account and site or repository owner.");
            }
            self.entries[i] = account;
            Ok(i)
        } else {
            if self.entries.iter().any(|a| a.same(&account)) {
                return Err("This account is already connected. Choose Reconnect.");
            }
            self.entries.push(account);
            Ok(self.entries.len() - 1)
        }
    }
    pub fn save(self, profile: &Profile) -> Check<Self> {
        self.commit(|previous, next| account_store::replace(profile, previous, next))
    }
    fn commit(
        mut self,
        write: impl FnOnce(Option<&[u8]>, Option<&[u8]>) -> Check<()>,
    ) -> Check<Self> {
        let saved: Vec<_> = self.entries.iter().filter(|a| !a.temporary).collect();
        let next = if saved.is_empty() {
            None
        } else {
            Some(serde_json::to_vec(&saved).map_err(|_| INVALID)?)
        };
        write(self.original.as_deref(), next.as_deref())?;
        self.original = next;
        Ok(self)
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
