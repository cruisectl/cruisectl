//! The start and the end of the engine process.

use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use rustix::process::Signal;
use tokio::runtime::Builder;
use tokio::signal::unix::{SignalKind, signal};

use super::log::{self, CRASH, ENGINE, STARTED};
use super::notify::{Desktop, Speaker};
use super::open_file::CodeFiles;
use super::server::Server;
use super::socket::Socket;
use super::{Desk, Engine};
use crate::agent::company::PLACE;
use crate::ai::{Environment, Host, Limits, Ollama, PROFILES, Programs};
use crate::cli::VERSION;
use crate::demo;
use crate::engine::hosting::{Host as WorkHost, settings_in};
use crate::files::remove_if_there;
use crate::paths::{Paths, Profile, SocketTooLong};
use crate::ports::Ports;
use crate::pty::clear_leftovers;
use crate::running_engine::lock::{Lock, LockError};
use crate::secrets::{Hidden, encoded_forms, from_env};
use crate::service::Service;
use crate::store::{CommentsOfPr, Store, StoreError, WayBack};
use crate::story_draft::DraftStore;

/// How long one call may take that blocks its thread, such as one to the
/// database, the keyring or to Git.
pub(crate) const BLOCKING_LIMIT: Duration = Duration::from_secs(10);

/// What the user agreed to send to an AI program, in the folder for data.
const CONSENTS: &str = "ai-consents.json";
/// Suggestions of an AI that the user doesn't want.
pub(super) const REJECTED: &str = "ai-rejected.json";
/// Where AI programs run.
const AI_FOLDER: &str = "ai";

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("The engine is already running.")]
    AlreadyRunning,
    #[error("The demo and real data must not mix. Please report this.")]
    NotTheDemo,
    #[error(transparent)]
    SocketTooLong(#[from] SocketTooLong),
    #[error("Could not prepare the engine's folders: {0}. Check their permissions.")]
    Folders(io::Error),
    #[error("Could not use {}: {source}. Check the folder and its permissions.", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error("Could not start the engine: {0}. Try again.")]
    Runtime(io::Error),
    #[error(transparent)]
    Lock(#[from] LockError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Only a start shows the way back. Whoever logs out wants something else.
    #[error("{newer}\n{0}", newer = StoreError::Newer)]
    Newer(WayBack),
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> EngineError {
    let path = path.to_path_buf();
    |source| EngineError::File { path, source }
}

/// Runs the engine of one profile until someone stops it. Brings its own Tokio
/// runtime, so it must not be called from another one. The ports hand over all
/// secrets that they find to keep them out of the log.
pub fn run_engine(
    paths: &Paths,
    ports: impl FnOnce(&Hidden) -> Ports,
    demo: bool,
) -> Result<(), EngineError> {
    // A demo deletes its database, so it must never get the paths of real data.
    if demo != (paths.profile == Profile::demo()) {
        return Err(EngineError::NotTheDemo);
    }
    paths.check_socket()?;
    paths.create_dirs().map_err(EngineError::Folders)?;
    let lock = Lock::take(&paths.lock)?.ok_or(EngineError::AlreadyRunning)?;
    let hidden = Hidden::default();
    hide_environment(&hidden);
    log::start(&paths.log_dir, hidden.clone()).map_err(file_error(&paths.log_dir))?;
    log_panics();
    tracing::info!("{ENGINE}{VERSION}{STARTED}");
    clear_leftovers();
    let ports = ports(&hidden);
    let result = run_holding(lock, BLOCKING_LIMIT, async |lock| {
        serve(paths, lock, (ports, hidden), demo).await
    });
    match &result {
        Ok(()) => tracing::info!("engine stopped"),
        Err(error) => tracing::error!("{error}"),
    }
    result
}

/// Lets go of the lock last, since tasks that are still there can have the
/// database open. The end of the runtime ends them all, except calls that block
/// a thread: those get `limit` to end. If one takes longer, it may still change
/// the database, so the lock stays until the system releases it with the end of
/// the process.
fn run_holding(
    lock: Lock,
    limit: Duration,
    work: impl AsyncFnOnce(&Lock) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let runtime = Builder::new_current_thread().enable_all().build();
    let runtime = runtime.map_err(EngineError::Runtime)?;
    let result = runtime.block_on(work(&lock));
    // Nothing can end a `spawn_blocking` call from outside, such as one that
    // waits for a disk that hangs or for a locked keyring. The end of the
    // process does.
    let start = Instant::now();
    runtime.shutdown_timeout(limit);
    // Tokio does not tell, but it only gives up after the whole limit.
    if start.elapsed() >= limit {
        tracing::warn!("something still runs, so the lock stays until the process ends");
        mem::forget(lock);
    }
    result
}

async fn serve(
    paths: &Paths,
    lock: &Lock,
    (ports, hidden): (Ports, Hidden),
    demo: bool,
) -> Result<(), EngineError> {
    let end_signal = end_signal().map_err(EngineError::Runtime)?;
    if demo {
        delete_database(&paths.database)?;
    }
    let mut store = Store::open(&paths.database).map_err(|error| match error {
        StoreError::Newer => EngineError::Newer(WayBack::find(&paths.database)),
        error => error.into(),
    })?;
    if demo {
        keep_comments_of_demo(&mut store)?;
    }
    let engine = engine_that_hides(&hidden, ports, store, demo);
    let drafts = DraftStore::new(paths);
    if demo {
        drafts.clear().map_err(file_error(&paths.data_dir))?;
    }
    let settings = (!demo).then(|| paths.config_file.clone());
    let consents = paths.data_dir.join(CONSENTS);
    if demo {
        remove_if_there(&consents).map_err(file_error(&consents))?;
        let rejected = paths.data_dir.join(REJECTED);
        remove_if_there(&rejected).map_err(file_error(&rejected))?;
    }
    let desk = Desk::new(drafts, settings).with_ai(programs(paths, demo), consents);
    engine.keep_drafts(desk).await;
    let of_user = settings_in(paths.config_file.clone(), paths.profile.flags());
    let files = CodeFiles::new(&paths.data_dir, (!demo).then_some(of_user));
    let files = engine.set_code_files(files);
    tokio::spawn(async move { files.keep_removing_old_copies().await });
    let server = Server::new(engine.clone());
    let mut socket = Socket::open(paths, lock).map_err(file_error(&paths.runtime_dir))?;
    if !demo {
        engine.set_host(WorkHost::of_computer(&engine, paths, hidden));
        let desktop = Desktop::of_system(|name| std::env::var_os(name));
        let speaker = Speaker::of_system(|name| std::env::var_os(name));
        let notifying = engine.clone();
        tokio::spawn(async move { notifying.tell_desktop(&desktop, &speaker).await });
        let telling = engine.clone();
        tokio::spawn(async move { telling.tell_windows().await });
        let looking = engine.clone();
        tokio::spawn(async move { looking.look_for_rules().await });
        let engine = engine.clone();
        // It ends with the works when the server closes.
        tokio::spawn(async move { engine.run_works().await });
    }
    if demo {
        let (pr, seen) = demo::last_look(Timestamp::now());
        engine.saw(&pr, seen);
    }
    if demo && let Some(folder) = paths.database.parent() {
        engine.start_demo(folder).await;
    }
    tokio::select! {
        () = server.run(&mut socket, demo) => {}
        name = end_signal => tracing::info!("got {name}"),
    }
    // More signals change nothing from here on: they are caught but not read,
    // and the end has its own time limits. The socket goes first, so that nobody
    // finds one that leads nowhere.
    socket.close();
    server.close().await;
    Ok(())
}

/// Without `hidden`, a login that somebody quotes would get into the database.
fn engine_that_hides(hidden: &Hidden, ports: Ports, store: Store, demo: bool) -> Engine {
    let engine = Engine::new(ports, store, demo);
    engine.hide_in_comments(hidden.clone());
    engine
}

/// As if the user had read these pull requests before, so that an AI finds rules in them.
pub(in crate::engine) fn keep_comments_of_demo(store: &mut Store) -> Result<(), StoreError> {
    let now = Timestamp::now();
    for (pr, comments) in demo::review_comments(now) {
        store.keep_comments(&CommentsOfPr {
            whose: demo::me().id,
            pr,
            comments,
            is_whole: true,
            named: Some(Vec::new()),
            read_at: now,
        })?;
    }
    Ok(())
}

/// The demo starts no program.
fn programs(paths: &Paths, demo: bool) -> Arc<dyn Programs> {
    if demo {
        return demo::programs();
    }
    Arc::new(Host {
        environment: Environment::of_this_process(),
        folder: paths.data_dir.join(AI_FOLDER),
        company: PLACE.into(),
        profiles: PROFILES.into(),
        limits: Limits::default(),
        models: Arc::new(Ollama),
    })
}

/// The tokens in the environment, which are known before anyone uses them.
fn hide_environment(hidden: &Hidden) {
    let env = |name: &str| std::env::var(name).ok();
    for service in [Service::Jira, Service::Github] {
        let token = from_env(service, &env);
        hidden.add(token.iter().flat_map(encoded_forms).collect());
    }
}

/// Nobody sees the standard error of the engine. The message of a panic is
/// left out, since it can hold any data.
fn log_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if let Some(place) = panic.location() {
            tracing::error!("{CRASH}{place}");
        }
        before(panic);
    }));
}

fn delete_database(database: &Path) -> Result<(), EngineError> {
    for side in ["", "-wal", "-shm"] {
        let mut file = database.as_os_str().to_owned();
        file.push(side);
        remove_if_there(Path::new(&file)).map_err(file_error(database))?;
    }
    Ok(())
}

/// Waits for a signal that asks the engine to end, and returns its name. From
/// now on, closing the terminal does not end the process.
///
/// A program inherits which signals are ignored, but none that is handled. So
/// all that a terminal sends are handled before the first session starts, or
/// Ctrl+\ and Ctrl+Z could do nothing in it.
fn end_signal() -> io::Result<impl Future<Output = &'static str>> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut quit = signal(SignalKind::quit())?;
    let mut hangup = signal(SignalKind::hangup())?;
    for other in [Signal::TSTP, Signal::TTIN, Signal::TTOU] {
        // It stays handled when this goes.
        drop(signal(SignalKind::from_raw(other.as_raw()))?);
    }
    Ok(async move {
        loop {
            tokio::select! {
                _ = terminate.recv() => return "SIGTERM",
                _ = interrupt.recv() => return "SIGINT",
                _ = quit.recv() => return "SIGQUIT",
                _ = hangup.recv() => tracing::info!("the terminal was closed; going on"),
            }
        }
    })
}

#[cfg(test)]
mod tests;
