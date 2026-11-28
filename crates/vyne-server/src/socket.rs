//! The Unix socket that only the server's owner can reach
//! (`docs/decisions/0004-wire-protocol.md`).

use std::env;
use std::fs::{self, DirBuilder, File, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use crate::server::Connector;

/// Where the server listens unless told otherwise: `VYNE_SOCKET`, or a directory of
/// the user's own under the runtime or temporary directory.
pub fn default_socket() -> PathBuf {
    if let Some(path) = env::var_os("VYNE_SOCKET") {
        return path.into();
    }
    let directory = match env::var_os("XDG_RUNTIME_DIR") {
        Some(runtime) => PathBuf::from(runtime).join("vyne"),
        None => env::temp_dir().join(format!("vyne-{}", user())),
    };
    directory.join("server.sock")
}

fn user() -> u32 {
    rustix::process::getuid().as_raw()
}

/// A socket being listened on. Dropping it stops listening and removes it.
pub struct Listening {
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
    /// Held so that no other server takes the socket over.
    _lock: File,
}

/// A socket path that is this server's to listen on, before it is ready to.
pub struct Claim {
    path: PathBuf,
    lock: File,
}

/// Claims `path`, so that a server that cannot have it finds out before doing
/// anything else. Its directory is made if need be, and must be the user's alone.
///
/// The error is of the kind `AddrInUse` if another server has the path.
pub fn claim(path: &Path) -> io::Result<Claim> {
    let directory = directory(path)?;
    match DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    private(directory)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    if lock.try_lock().is_err() {
        let what = format!("a server is already listening on {}", path.display());
        return Err(io::Error::new(io::ErrorKind::AddrInUse, what));
    }
    // With the lock held, a socket left here belongs to no running server.
    match fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_socket() => fs::remove_file(path)?,
        Ok(_) => return Err(io::Error::other("something else is where the socket goes")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(Claim {
        path: path.to_owned(),
        lock,
    })
}

/// Claims `path` and serves everyone who connects to it.
pub fn listen(path: &Path, connector: Connector) -> io::Result<Listening> {
    claim(path)?.listen(connector)
}

impl Claim {
    /// Serves everyone who connects.
    pub fn listen(self, connector: Connector) -> io::Result<Listening> {
        let Self { path, lock } = self;
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        let stopping = Arc::new(AtomicBool::new(false));
        let theirs = Arc::clone(&stopping);
        let accepting = thread::Builder::new()
            .name("vyne-listen".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if theirs.load(Ordering::Acquire) {
                        return;
                    }
                    match stream.and_then(|stream| connector.connect(stream)) {
                        Ok(()) => {}
                        Err(error) => {
                            eprintln!("vyne: a client could not connect: {error}");
                            // Such as too many open files: give it time to pass.
                            thread::sleep(std::time::Duration::from_millis(100));
                        }
                    }
                }
            })?;
        Ok(Listening {
            path,
            stopping,
            accepting: Some(accepting),
            _lock: lock,
        })
    }
}

/// Connects to the server listening on `path`, whose directory must be the user's
/// alone, so that nobody else can pose as the server and be told what is typed.
///
/// With no server there, the error is of the kind `NotFound` or
/// `ConnectionRefused`.
pub fn connect(path: &Path) -> io::Result<UnixStream> {
    private(directory(path)?)?;
    UnixStream::connect(path)
}

fn directory(socket: &Path) -> io::Result<&Path> {
    socket
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .ok_or_else(|| io::Error::other("the socket needs a directory"))
}

/// Checks that `directory` is one that only the user can enter.
pub(crate) fn private(directory: &Path) -> io::Result<()> {
    // Not following a link, which someone else could have put there.
    let found = fs::symlink_metadata(directory)?;
    if !found.is_dir() || found.uid() != user() || found.mode() & 0o077 != 0 {
        let what = format!(
            "{} must be a directory of yours that nobody else can enter",
            directory.display()
        );
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, what));
    }
    Ok(())
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        // Wakes the thread, which is waiting for someone to connect.
        if UnixStream::connect(&self.path).is_ok()
            && let Some(accepting) = self.accepting.take()
        {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}
