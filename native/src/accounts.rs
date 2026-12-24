use crate::desk::edit::Problem;
use crate::{
    account_roots, account_store,
    limits::{Limit, Reads, wait_message},
    live::{self, Check},
    model::{Connection, Page, Provider},
    pilot::{Reader, Session, Stop},
    profile::Profile,
};
pub(crate) use crate::live::{DENIED, GONE};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant, SystemTime};

mod fields;
pub(crate) mod text;

pub const EXPIRED: &str = "Access expired. Reconnect this account.";
pub const OFFLINE: &str = "Provider unavailable. Check your network and retry.";
pub const LIMITED: &str = "Read limit reached. Try again later.";
pub const UNAVAILABLE: &str = "This can't be changed on this issue.";
/// The account added a comment that may be the one a check looks for.
const ANOTHER: &str = "There is another comment.";
const DETAILS: &str = "Check your connection details and token type.";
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
    #[serde(skip)]
    pub limit: Limit,
    /// Ends the reads of trees. Changes are always finished.
    #[serde(skip)]
    pub stop: Stop,
}

/// Sends a new title to the provider, or only checks whether one arrived.
pub(crate) type EditTitle =
    fn(&Account, &crate::model::Issue, &str, &str, bool) -> Result<(), Problem>;

/// How a tree sends what a person changes in an issue.
#[derive(Clone, Copy)]
pub(crate) struct Edits {
    pub(crate) title: EditTitle,
    pub(crate) list: fields::ListChoices,
    pub(crate) field: fields::SaveField,
    pub(crate) description: text::ReadDescription,
    pub(crate) save_description: text::SaveDescription,
    pub(crate) comment: text::SendComment,
    pub(crate) check_comment: text::CheckComment,
}

impl Edits {
    pub(crate) const LIVE: Self = Self {
        title: Account::edit_title,
        list: Account::list_choices,
        field: Account::save_field,
        description: Account::read_description,
        save_description: Account::save_description,
        comment: Account::send_comment,
        check_comment: Account::check_comment,
    };
}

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

/// Notes what the provider's answer says about when this account may be used again.
fn note(limit: &Limit, sent: SystemTime, now: SystemTime, response: &Value) {
    if let Some(pause) = response.get("pause") {
        let wait = pause["wait"].as_f64();
        let wait = wait.and_then(|ms| Duration::try_from_secs_f64(ms / 1000.).ok());
        limit.refused(now, wait);
    } else if response["ok"] == true {
        limit.answered(sent);
    }
    if response["error"] == "expired" {
        limit.sign_in_expired();
    }
}

/// Sends one read, unless the provider asked this account to wait.
fn request(
    limit: &Limit,
    now: fn() -> SystemTime,
    message: &Value,
    send: impl FnOnce(&Value) -> Check<Value>,
) -> Check<Value> {
    let sent = now();
    if limit.until(sent).is_some() {
        return Err(LIMITED);
    }
    let mut response = send(message)?;
    note(limit, sent, now(), &response);
    if response["ok"] == true {
        return Ok(response["data"].take());
    }
    Err(reason(&response))
}

/// Waits until `count` more reads stay within what GitHub allows this account, whoever else reads.
fn room(limit: &Limit, stop: &Stop, count: usize) -> Check<Reads> {
    loop {
        match limit.reads(count, Instant::now()) {
            Ok(reads) => return Ok(reads),
            Err(_) if limit.until(SystemTime::now()).is_some() => return Err(LIMITED),
            Err(wait) => stop.wait(wait)?,
        }
    }
}

fn reason(response: &Value) -> &'static str {
    match response["error"].as_str() {
        Some("expired") => EXPIRED,
        Some("denied") => DENIED,
        Some("gone") => GONE,
        Some("limited") => LIMITED,
        Some("offline") => OFFLINE,
        Some("unavailable") => UNAVAILABLE,
        Some("another") => ANOTHER,
        _ => DETAILS,
    }
}

/// What each GitHub address of one request brought.
fn answers(mut data: Value) -> Check<Vec<Check<Value>>> {
    let answers = data.as_array_mut().ok_or("Invalid provider response")?;
    let each = answers.iter_mut().map(|answer| match answer.get_mut("data") {
        Some(data) => Ok(data.take()),
        None => Err(reason(answer)),
    });
    Ok(each.collect())
}

/// Why a check couldn't say anything, if the reader said so.
fn unanswered(error: Option<&str>) -> Option<&'static str> {
    Some(match error? {
        "expired" => EXPIRED,
        "denied" => DENIED,
        "gone" => GONE,
        "offline" => OFFLINE,
        "limited" => LIMITED,
        _ => return None,
    })
}

/// The provider reader, started when it is first needed and again after it stops.
struct Worker {
    start: fn() -> Check<Reader>,
    stop: Stop,
    running: Option<Reader>,
}

impl Worker {
    fn new(start: fn() -> Check<Reader>, stop: Stop) -> Self {
        Self {
            start,
            stop,
            running: None,
        }
    }
    fn exchange(&mut self, message: &Value) -> Check<Value> {
        let mut reader = match self.running.take() {
            Some(reader) => reader,
            None => (self.start)()?,
        };
        self.stop.watch(&reader)?;
        let response = reader.exchange(message)?;
        self.running = Some(reader);
        Ok(response)
    }
}

fn reader() -> Check<Reader> {
    launch(&[])
}

/// Sends the text of an Electron workspace to a reader of its own, which is given no account.
pub(crate) fn read_workspace(message: &Value) -> Check<Value> {
    launch(&["workspace".to_owned()])?.exchange(message)
}

fn launch(arguments: &[String]) -> Check<Reader> {
    let bundled = std::env::current_exe().ok().and_then(|exe| {
        exe.parent()
            .map(|dir| dir.join("../Resources/account-reader"))
    });
    if let Some(path) = bundled.filter(|path| path.is_file()) {
        return Reader::launch(path.to_str().ok_or("Invalid application path")?, arguments);
    }
    if std::env::args_os().len() == 1 {
        return Err("Application provider reader is missing.");
    }
    let path = option_env!("CANOPY_ACCOUNT_READER")
        .ok_or("Use bazel run //native:pilot to open Accounts.")?;
    Reader::launch(path, arguments)
}

impl Account {
    /// Tells this account apart from every other one, whatever its token.
    pub(crate) fn name(&self) -> String {
        format!(
            "{}:{}:{}",
            self.credentials.provider,
            self.credentials.scope().to_ascii_lowercase(),
            self.id
        )
    }
    pub(crate) fn provider_name(&self) -> &'static str {
        if self.credentials.provider == "jira" {
            "Jira"
        } else {
            "GitHub"
        }
    }
    /// What the issues of this account name as theirs.
    pub(crate) fn connection(&self) -> Connection {
        Connection {
            provider: if self.credentials.provider == "jira" {
                Provider::Jira
            } else {
                Provider::Github
            },
            account: live::intern_name(&format!("{}:{}", self.credentials.scope(), self.id)),
        }
    }
    /// The full key of the issue that `input` names.
    pub(crate) fn root(&self, input: &str) -> Check<String> {
        let c = &self.credentials;
        if c.provider == "jira" {
            return account_roots::jira(&c.site, input);
        }
        let (repository, number) = account_roots::github(&c.repositories, input)?;
        Ok(format!("{repository}#{number}"))
    }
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
        let limit = Limit::default();
        let user = request(
            &limit,
            SystemTime::now,
            &json!({"action":"verify","account":credentials}),
            |message| reader()?.exchange(message),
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
            limit,
            stop: Stop::default(),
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

    fn may_edit(&self, issue: &crate::model::Issue) -> bool {
        let c = &self.credentials;
        !self.temporary
            && c.validate().is_ok()
            && issue.identity.project.connection.account == format!("{}:{}", c.scope(), self.id)
    }

    /// Why nothing can be sent now, if the provider asked for a pause.
    fn paused(&self, now: SystemTime) -> Option<&'static str> {
        let until = self.limit.until(now)?;
        Some(wait_message(self.provider_name(), now, until))
    }

    /// Whether the issue is in one of the selected repositories, or on the Jira site.
    fn reaches(&self, issue: &crate::model::Issue) -> bool {
        let c = &self.credentials;
        let project = issue.identity.project;
        match (c.provider.as_str(), project.connection.provider) {
            ("github", Provider::Github) => account_roots::github(&c.repositories, &issue.key)
                .is_ok_and(|(repo, _)| repo.eq_ignore_ascii_case(project.name)),
            ("jira", Provider::Jira) => {
                account_roots::jira(&c.site, &issue.key).as_ref() == Ok(&issue.key)
                    && issue.key.starts_with(&format!("{}-", project.name))
            }
            _ => false,
        }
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
        let unchecked = |reason: Option<_>| reason.map_or(Problem::Unknown, Problem::Unchecked);
        let denied = || match check_only {
            true => Problem::Unchecked(DENIED),
            false => Problem::Denied,
        };
        if !self.may_edit(issue) {
            return Err(denied());
        }
        if value.trim().is_empty()
            || value.contains(char::is_control)
            || value.chars().count() > if c.provider == "jira" { 255 } else { 256 }
        {
            return Err(Problem::Invalid);
        }
        if !self.reaches(issue) {
            return Err(denied());
        }
        let sent = SystemTime::now();
        if let Some(reason) = self.paused(sent) {
            return Err(if check_only {
                Problem::Unchecked(reason)
            } else {
                Problem::Held(reason)
            });
        }
        let reply=send(json!({"action":"title","account":c,"key":issue.key,"id":issue.identity.native_id,"original":original,"value":value,"checkOnly":check_only})).map_err(|_|Problem::Unknown)?;
        let now = SystemTime::now();
        note(&self.limit, sent, now, &reply);
        if reply["ok"] != true {
            return Err(match reply["error"].as_str() {
                // Whether an earlier save arrived is still unknown.
                error if check_only => unchecked(self.paused(now).or(unanswered(error))),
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
        let (session, provider) = self.connect(input)?;
        let page = session.read()?;
        Ok((session, provider, page))
    }

    /// Prepares to read the tree of `input` and others like it, without reading anything yet.
    pub(crate) fn connect(&self, input: &str) -> Check<(Session, Provider)> {
        let c = self.credentials.clone();
        let limit = self.limit.clone();
        let identity = self.connection().account;
        let stop = self.stop.clone();
        let mut worker = Worker::new(reader, stop.clone());
        let connected = if c.provider == "github" {
            let (repo, n) = account_roots::github(&c.repositories, input)?;
            let repo = live::intern_name(&repo);
            let repositories: Vec<_> = c
                .repositories
                .iter()
                .map(|repo| live::intern_name(repo))
                .collect();
            (
                Session::routed(move |target| {
                    let (repo, n) = if let Some(issue) = target {
                        if issue.identity.project.connection.provider != Provider::Github
                            || issue.identity.project.connection.account != identity
                        {
                            return Err(account_roots::NOT_SELECTED);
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
                        &mut |paths: &[String]| {
                            let _reads = room(&limit, &stop, paths.len())?;
                            answers(request(
                                &limit,
                                SystemTime::now,
                                &json!({"action":"github","account":c,"paths":paths}),
                                |message| worker.exchange(message),
                            )?)
                        },
                        true,
                    )
                }),
                Provider::Github,
            )
        } else {
            let key = account_roots::jira(&c.site, input)?;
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
                    let data = request(
                        &limit,
                        SystemTime::now,
                        &json!({"action":"jira","account":c,"key":key}),
                        |message| worker.exchange(message),
                    )?;
                    live::jira_for(
                        identity,
                        serde_json::from_value(data).map_err(|_| "Invalid Jira response")?,
                    )
                }),
                Provider::Jira,
            )
        };
        Ok(connected)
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
