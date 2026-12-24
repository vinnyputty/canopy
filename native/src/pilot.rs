use crate::{
    live::*,
    model::{Issue, Page, Provider},
};
use std::{
    io::{self, BufRead, BufReader, IsTerminal, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    time::Duration,
};

#[derive(Clone)]
pub struct Session(Arc<Mutex<Box<dyn FnMut(Option<&Issue>) -> Check<Page> + Send>>>);
impl Session {
    pub fn new(mut load: impl FnMut() -> Check<Page> + Send + 'static) -> Self {
        Self::routed(move |_| load())
    }
    pub fn routed(load: impl FnMut(Option<&Issue>) -> Check<Page> + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Box::new(load))))
    }
    pub fn read(&self) -> Check<Page> {
        self.read_issue(None)
    }
    fn read_issue(&self, target: Option<&Issue>) -> Check<Page> {
        let mut load = self.0.lock().map_err(|_| "provider unavailable")?;
        let page = guarded(|| load(target))?;
        Ok(page.format_text(readable_markdown))
    }
    pub fn read_target(&self, issue: &Issue) -> Check<Page> {
        let page = self.read_issue(Some(issue))?;
        let root = page.issue(page.root);
        if root.identity != issue.identity || root.key != issue.key {
            return Err("Provider returned a different issue");
        }
        Ok(page)
    }
}

/// The way to a reader. A reader without one gives up what it is reading and ends.
type Input = Mutex<Option<ChildStdin>>;

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub(crate) struct Reader {
    worker: Child,
    input: Arc<Input>,
    output: BufReader<ChildStdout>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        drop(locked(&self.input).take());
        let _ = self.worker.wait();
    }
}

/// Ends reads that nobody waits for, from any thread and for good.
#[derive(Clone, Default)]
pub struct Stop(Arc<(Mutex<Stopping>, Condvar)>);

#[derive(Default)]
struct Stopping {
    over: bool,
    readers: Vec<Weak<Input>>,
}

const STOPPED: &str = "This read was stopped.";

impl Stop {
    pub fn end(&self) {
        let readers = {
            let mut state = locked(&self.0.0);
            state.over = true;
            std::mem::take(&mut state.readers)
        };
        self.0.1.notify_all();
        for input in readers.iter().filter_map(Weak::upgrade) {
            drop(locked(&input).take());
        }
    }
    #[cfg(test)]
    pub(crate) fn is_over(&self) -> bool {
        locked(&self.0.0).over
    }
    /// Waits before the next read. Fails at once when `end` is called.
    pub(crate) fn wait(&self, time: Duration) -> Check<()> {
        let (state, over) = &*self.0;
        let waited = over.wait_timeout_while(locked(state), time, |state| !state.over);
        let (state, _) = waited.unwrap_or_else(|broken| broken.into_inner());
        if state.over { Err(STOPPED) } else { Ok(()) }
    }
    /// Lets `end` reach this reader too. Fails if that has happened.
    pub(crate) fn watch(&self, reader: &Reader) -> Check<()> {
        let mut state = locked(&self.0.0);
        if state.over {
            return Err(STOPPED);
        }
        let input = Arc::downgrade(&reader.input);
        state.readers.retain(|known| known.strong_count() > 0);
        if !state.readers.iter().any(|known| known.ptr_eq(&input)) {
            state.readers.push(input);
        }
        Ok(())
    }
}

impl Reader {
    pub(crate) fn launch(helper: &str, args: &[String]) -> Check<Self> {
        let mut worker = Command::new(helper)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Only the structured response is safe to display. Provider errors may include secrets.
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Cannot start provider reader")?;
        let output = BufReader::new(worker.stdout.take().unwrap());
        let input = Arc::new(Mutex::new(worker.stdin.take()));
        Ok(Self { worker, input, output })
    }
    fn send(&self, line: &str) -> io::Result<()> {
        let mut input = locked(&self.input);
        let input = input.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        writeln!(input, "{line}")
    }
    pub(crate) fn exchange(&mut self, message: &serde_json::Value) -> Check<serde_json::Value> {
        self.send(&message.to_string())
            .map_err(|_| "Cannot send request")?;
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .map_err(|_| "Reader unavailable")?;
        serde_json::from_str(&line).map_err(|_| "Invalid provider response")
    }
    fn start(helper: &str, args: &[String]) -> Check<Self> {
        let stdin = io::stdin();
        if stdin.is_terminal() {
            return Err("provide Jira credentials on standard input");
        }
        let mut lines = stdin.lock().lines();
        let mut next = || {
            lines
                .next()
                .and_then(Result::ok)
                .filter(|s| !s.trim().is_empty())
                .ok_or("missing Jira credentials")
        };
        let email = next()?;
        let token = next()?;
        let jira = Self::launch(helper, args)?;
        jira.send(&format!("{email}\n{token}"))
            .map_err(|_| "cannot initialize Jira reader")?;
        Ok(jira)
    }
    fn read(&mut self, key: Option<&str>) -> Check<Page> {
        let command = key.map_or_else(|| "read".to_owned(), |key| format!("read {key}"));
        self.send(&command)
            .map_err(|_| "Jira reader unavailable")?;
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .map_err(|_| "cannot read Jira response")?;
        jira_page(
            serde_json::from_str(&line)
                .map_err(|_| "Jira tree unavailable. Check site, access and token type.")?,
        )
    }
}

pub fn connect() -> Check<(Session, Provider, Page)> {
    let mut input = std::env::args().skip(1);
    let helper = input.next().ok_or("missing provider helper")?;
    let args: Vec<_> = input.collect();
    let (session, provider) = if args.first().is_some_and(|s| s == "jira") {
        if !matches!(args.len(), 3 | 4) || (args.len() == 4 && args[3] != "--scoped") {
            return Err("expected jira SITE ISSUE [--scoped]");
        }
        let mut jira = Reader::start(&helper, &args)?;
        (
            Session::routed(move |target| {
                let key = target
                    .map(|issue| {
                        if issue.identity.project.connection.provider != Provider::Jira
                            || issue.identity.project.connection.account != "jira-cli"
                        {
                            return Err("Issue belongs to another Jira site");
                        }
                        crate::account_roots::jira(&args[1], &issue.key)
                    })
                    .transpose()?;
                jira.read(key.as_deref())
            }),
            Provider::Jira,
        )
    } else {
        let (repo, n) = arguments(&args)?;
        let repo: &'static str = repo.to_owned().leak();
        (
            Session::routed(move |target| {
                let number = if let Some(issue) = target {
                    if issue.identity.project.connection.provider != Provider::Github
                        || issue.identity.project.connection.account != "github-cli"
                    {
                        return Err("Issue repository is not selected");
                    }
                    crate::account_roots::github(&[repo.to_owned()], &issue.key)?.1
                } else {
                    n
                };
                github_for("github-cli", repo, number, &mut get)
            }),
            Provider::Github,
        )
    };
    let page = session.read()?;
    Ok((session, provider, page))
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn routed_checks_root_and_key() {
        let page = Page::new(419);
        let issue = page.issue(page.root);
        let source = page.clone();
        let session = Session::routed(move |_| Ok(source.clone()));
        assert!(session.read().is_ok());
        assert!(session.read_target(&issue).is_ok());
        let mut wrong = issue.clone();
        wrong.key.push('x');
        assert!(session.read_target(&wrong).is_err());
        let mut wrong = issue;
        wrong.identity.native_id.push('x');
        assert!(session.read_target(&wrong).is_err());
    }
}
