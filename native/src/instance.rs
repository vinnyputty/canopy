//! Keeps one running copy per profile and passes later launches to it.

use crate::profile::{Claim, Lock, Profile};
use std::{
    fs::{self, DirBuilder, Permissions},
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::fd::AsRawFd,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    thread,
    time::{Duration, Instant},
};

const SOCKET: &str = "socket";
/// How long a launch waits for the running copy to answer.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// How long the running copy waits for a launch to say what it wants.
const REQUEST: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_millis(50);
const LONGEST_REQUEST: usize = 32 * 1024;

pub const SILENT: &str = "Canopy Pilot is already open for this profile but didn't answer, so nothing was opened. Switch to its window, or quit it and try again.";
pub const CLOSING: &str =
    "Canopy Pilot is still closing for this profile. Wait a moment and try again.";

const STRANDED: &str = "It couldn't read the folder you started it from, or go back to it. Go to another folder, such as your home folder, and try again.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Shown,
    Refused,
    Closing,
}

const ANSWERS: [(Answer, &str); 3] = [
    (Answer::Shown, "shown"),
    (Answer::Refused, "refused"),
    (Answer::Closing, "closing"),
];

pub enum Launch {
    /// This process is the running copy for as long as it keeps the lock. Without a listener, later
    /// launches cannot reach it.
    First(Lock, Option<Listener>),
    Running(Answer),
    /// There is a running copy, but the arguments did not reach it.
    Unanswered(&'static str),
}

pub struct Listener(UnixListener);

#[derive(Debug)]
enum Trouble {
    Socket,
    /// The working directory cannot be left and come back to.
    Stranded,
}

impl From<io::Error> for Trouble {
    fn from(_: io::Error) -> Self {
        Self::Socket
    }
}

/// Becomes the running copy of the profile, or hands `arguments` to the one there is.
///
/// Call this before the process starts any threads. It may change the working directory for a
/// moment to reach a socket whose full path is too long.
pub fn launch(
    profile: &Profile,
    arguments: &[String],
    patience: Duration,
) -> Result<Launch, String> {
    let deadline = Instant::now() + patience;
    let mut problem = SILENT;
    loop {
        match profile.claim() {
            Ok(lock) => {
                return match listen(&profile.instance()) {
                    Ok(listener) => Ok(Launch::First(lock, Some(Listener(listener)))),
                    Err(Trouble::Socket) => Ok(Launch::First(lock, None)),
                    Err(Trouble::Stranded) => Err(STRANDED.into()),
                };
            }
            Err(Claim::Unusable(error)) => return Err(error),
            Err(Claim::Taken) => {}
        }
        match at_socket(&profile.instance(), |path| UnixStream::connect(path)) {
            Ok(stream) => match ask(stream, arguments, deadline) {
                Some(Answer::Closing) => problem = CLOSING,
                Some(answer) => return Ok(Launch::Running(answer)),
                None => {}
            },
            Err(Trouble::Socket) => {}
            Err(Trouble::Stranded) => return Err(STRANDED.into()),
        }
        if Instant::now() >= deadline {
            return Ok(Launch::Unanswered(problem));
        }
        thread::sleep(RETRY);
    }
}

/// The caller holds the profile, so a socket that is already there has no owner.
fn listen(directory: &Path) -> Result<UnixListener, Trouble> {
    match DirBuilder::new().mode(0o700).create(directory) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
        _ => {}
    }
    if !fs::symlink_metadata(directory)?.is_dir() {
        return Err(io::Error::from(ErrorKind::NotADirectory).into());
    }
    // Only a folder of our own can be changed, and it keeps other users from the socket inside.
    fs::set_permissions(directory, Permissions::from_mode(0o700))?;
    match fs::remove_file(directory.join(SOCKET)) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    at_socket(directory, |path| UnixListener::bind(path))
}

/// Socket addresses hold about a hundred bytes. A longer path is reached from its own folder.
fn at_socket<T>(directory: &Path, act: impl Fn(&Path) -> io::Result<T>) -> Result<T, Trouble> {
    match act(&directory.join(SOCKET)) {
        Err(error) if error.kind() == ErrorKind::InvalidInput => {
            let before = fs::File::open(".").map_err(|_| Trouble::Stranded)?;
            std::env::set_current_dir(directory)?;
            let result = act(Path::new(SOCKET));
            // SAFETY: `before` is an open folder.
            if unsafe { libc::fchdir(before.as_raw_fd()) } != 0 {
                return Err(Trouble::Stranded);
            }
            Ok(result?)
        }
        result => Ok(result?),
    }
}

fn ask(mut stream: UnixStream, arguments: &[String], deadline: Instant) -> Option<Answer> {
    let answer = exchange(&mut stream, arguments, deadline);
    // Any process that shares this connection would keep it open after we close our copy, and the
    // running copy would believe that this launch still waits.
    let _ = stream.shutdown(Shutdown::Both);
    answer
}

fn exchange(stream: &mut UnixStream, arguments: &[String], deadline: Instant) -> Option<Answer> {
    let mut request = serde_json::to_vec(arguments).ok()?;
    request.push(b'\n');
    stream.set_write_timeout(Some(left(deadline)?)).ok()?;
    stream.write_all(&request).ok()?;
    let line = read_line(stream, 64, deadline)?;
    ANSWERS
        .iter()
        .find(|(_, word)| word.as_bytes() == line)
        .map(|(answer, _)| *answer)
}

fn left(deadline: Instant) -> Option<Duration> {
    Some(deadline.saturating_duration_since(Instant::now())).filter(|left| !left.is_zero())
}

fn read_line(stream: &mut UnixStream, longest: usize, deadline: Instant) -> Option<Vec<u8>> {
    let mut line = vec![];
    let mut part = [0; 4096];
    loop {
        match stream.set_read_timeout(Some(left(deadline)?)) {
            // macOS refuses once the other end has closed. What it sent can still be read, and
            // reading no longer waits.
            Err(error) if error.kind() != ErrorKind::InvalidInput => return None,
            _ => {}
        }
        match stream.read(&mut part) {
            Ok(0) => return None,
            Ok(count) => line.extend_from_slice(&part[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
        let end = line.iter().position(|byte| *byte == b'\n');
        if end.unwrap_or(line.len()) > longest {
            return None;
        }
        if let Some(end) = end {
            line.truncate(end);
            return Some(line);
        }
    }
}

/// What another launch of this profile asked for. It waits until it gets an answer.
pub struct Request {
    pub arguments: Vec<String>,
    stream: UnixStream,
}

impl Request {
    fn read(mut stream: UnixStream) -> Option<Self> {
        // An accepted socket can inherit the listener's mode on macOS.
        stream.set_nonblocking(false).ok()?;
        let line = read_line(&mut stream, LONGEST_REQUEST, Instant::now() + REQUEST)?;
        let arguments = serde_json::from_slice(&line).ok()?;
        Some(Self { arguments, stream })
    }

    /// A request with the launch's end of the connection.
    #[cfg(test)]
    pub fn pair(arguments: &[&str]) -> (Self, UnixStream) {
        let (stream, launch) = UnixStream::pair().unwrap();
        let arguments = arguments.iter().map(|text| text.to_string()).collect();
        (Self { arguments, stream }, launch)
    }

    /// Whether the launch is still there. One that gave up has told the person it failed.
    pub fn waiting(&mut self) -> bool {
        self.stream.set_nonblocking(true).is_ok()
            && matches!(self.stream.read(&mut [0]), Err(error) if error.kind() == ErrorKind::WouldBlock)
    }

    pub fn answer(mut self, answer: Answer) {
        let word = ANSWERS
            .iter()
            .find(|(known, _)| *known == answer)
            .unwrap()
            .1;
        let _ = self.stream.write_all(format!("{word}\n").as_bytes());
    }
}

impl Listener {
    /// Passes each launch to `receive`, on a thread of its own, until that returns false.
    pub fn serve(self, mut receive: impl FnMut(Request) -> bool + Send + 'static) {
        thread::spawn(move || {
            for stream in self.0.incoming() {
                match stream {
                    Ok(stream) => {
                        if let Some(request) = Request::read(stream)
                            && !receive(request)
                        {
                            return;
                        }
                    }
                    Err(_) => thread::sleep(RETRY),
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "instance_tests.rs"]
mod tests;
