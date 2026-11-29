// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;
use rquickjs::{Context, Ctx, Function, Object, Runtime, Value};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

const CAYA_SUPPORT: &str = include_str!("resolver_assets/CAYA.js");
const EJS_LIB: &str = include_str!("resolver_assets/yt.solver.lib.min.js");
const EJS_CORE: &str = include_str!("resolver_assets/yt.solver.core.min.js");
const EJS_ABI: &[u8] = b"swiftify-ejs-extracted-v1\0";
const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOKEN_BYTES: usize = 4096;
const MAX_HEAP_BYTES: usize = 192 * 1024 * 1024;
const MAX_STACK_BYTES: usize = 4 * 1024 * 1024;
const MAX_JS_TIME: Duration = Duration::from_secs(5);
const IDLE: Duration = Duration::from_secs(20);
const JOB_CAPACITY: usize = 4;

// From caya8205-2/innertube-rs at 8c212db, MIT. See resolver_assets/NOTICE.md.
static CAYA_WRAPPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?:var\s+)?([a-zA-Z_$][a-zA-Z0-9_$]*)\s*=\s*function\s*\(\s*"#,
        r#"[a-zA-Z0-9_$]+\s*,\s*[a-zA-Z0-9_$]+\s*=\s*[^,]+\s*,\s*"#,
        r#"[a-zA-Z0-9_$]+\s*=\s*[^)]+\)\s*\{[^}]*?\.set\(\s*"#,
        r#"["']alr["']\s*,\s*["']yes["']\s*\)"#,
    ))
    .expect("fixed player wrapper recognizer")
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ResolverError {
    InvalidInput,
    UnsupportedPlayer,
    InvalidResult,
    RuntimeFailure,
    Busy,
    TimedOut,
}

impl fmt::Display for ResolverError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "invalid YouTube Music player transform input",
            Self::UnsupportedPlayer => "unsupported YouTube Music player script",
            Self::InvalidResult => "invalid YouTube Music player transform result",
            Self::RuntimeFailure => "YouTube Music player resolver failed",
            Self::Busy => "YouTube Music player resolver is busy",
            Self::TimedOut => "YouTube Music player resolver timed out",
        })
    }
}

impl std::error::Error for ResolverError {}

type Result<T> = std::result::Result<T, ResolverError>;
type Transform = (String, Option<String>);

struct Job {
    source: Arc<str>,
    signature: String,
    signature_parameter: String,
    n: Option<String>,
    deadline: Instant,
    reply: oneshot::Sender<Result<Transform>>,
}

pub(super) struct Resolver {
    cache_dir: Option<PathBuf>,
    worker: Mutex<Option<SyncSender<Job>>>,
}

impl Resolver {
    pub(super) fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache_dir,
            worker: Mutex::new(None),
        }
    }

    pub(super) async fn solve(
        &self,
        source: Arc<str>,
        signature: String,
        signature_parameter: String,
        n: Option<String>,
    ) -> Result<Transform> {
        if source.is_empty()
            || source.len() > MAX_SOURCE_BYTES
            || (signature.is_empty() && n.is_none())
            || (!signature.is_empty() && !signature_token(&signature))
            || n.as_deref().is_some_and(|value| !challenge_token(value))
            || signature_parameter.is_empty()
            || signature_parameter.len() > 32
            || !signature_parameter
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        {
            return Err(ResolverError::InvalidInput);
        }
        let (reply, result) = oneshot::channel();
        let deadline = Instant::now() + MAX_JS_TIME;
        self.submit(Job {
            source,
            signature,
            signature_parameter,
            n,
            deadline,
            reply,
        })?;
        tokio::time::timeout_at(deadline.into(), result)
            .await
            .map_err(|_| ResolverError::TimedOut)?
            .map_err(|_| ResolverError::RuntimeFailure)?
    }

    fn submit(&self, job: Job) -> Result<()> {
        let mut sender = self
            .worker
            .lock()
            .map_err(|_| ResolverError::RuntimeFailure)?;
        let job = if let Some(tx) = sender.as_ref() {
            match tx.try_send(job) {
                Ok(()) => return Ok(()),
                Err(TrySendError::Full(_)) => return Err(ResolverError::Busy),
                Err(TrySendError::Disconnected(job)) => job,
            }
        } else {
            job
        };
        self.start_worker(&mut sender, job)
    }

    fn start_worker(&self, slot: &mut Option<SyncSender<Job>>, job: Job) -> Result<()> {
        let (sender, receiver) = mpsc::sync_channel(JOB_CAPACITY);
        let cache_dir = self.cache_dir.clone();
        thread::Builder::new()
            .name("swiftify-music-resolver".to_owned())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || worker(receiver, cache_dir.as_deref()))
            .map_err(|_| ResolverError::RuntimeFailure)?;
        sender
            .try_send(job)
            .map_err(|_| ResolverError::RuntimeFailure)?;
        *slot = Some(sender);
        Ok(())
    }
}

fn worker(receiver: Receiver<Job>, cache_dir: Option<&Path>) {
    let mut loaded: Option<Loaded> = None;
    loop {
        let job = if loaded.is_some() {
            match receiver.recv_timeout(IDLE) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    loaded = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            let Ok(job) = receiver.recv() else { break };
            job
        };
        if job.reply.is_closed() {
            continue;
        }
        let result = solve_job(&job, cache_dir, &mut loaded);
        if result.is_err() {
            loaded = None;
        }
        let _ = job.reply.send(result);
    }
}

#[derive(Clone, Copy)]
enum Engine {
    Caya,
    Ejs,
}

struct Loaded {
    context: Context,
    runtime: Runtime,
    source: Weak<str>,
    digest: [u8; 32],
    engine: Engine,
}

fn solve_job(
    job: &Job,
    cache_dir: Option<&Path>,
    loaded: &mut Option<Loaded>,
) -> Result<Transform> {
    check_deadline(job.deadline)?;
    let source = Arc::downgrade(&job.source);
    let key = loaded
        .as_ref()
        .filter(|state| state.source.ptr_eq(&source))
        .map_or_else(|| bundle_key(&job.source), |state| state.digest);
    if !loaded.as_ref().is_some_and(|state| state.digest == key) {
        // Keep at most one prepared runtime while rolling over players.
        *loaded = None;
        let (context, runtime, engine) = match prepare_caya(&job.source, job.deadline) {
            Ok((context, runtime)) => (context, runtime, Engine::Caya),
            Err(ResolverError::UnsupportedPlayer) => {
                let (context, runtime) = prepare_ejs(&job.source, &key, cache_dir, job.deadline)?;
                (context, runtime, Engine::Ejs)
            }
            Err(error) => return Err(error),
        };
        *loaded = Some(Loaded {
            context,
            runtime,
            source: source.clone(),
            digest: key,
            engine,
        });
    }
    let loaded = loaded.as_mut().ok_or(ResolverError::RuntimeFailure)?;
    loaded.source = source;
    watch(&loaded.runtime, job.deadline);
    let (signature, n) = loaded.context.with(|ctx| match loaded.engine {
        Engine::Caya => caya_transform(&ctx, job),
        Engine::Ejs => ejs_transform(&ctx, job),
    })?;
    let signature = if job.signature.is_empty() {
        String::new()
    } else {
        checked_transform(&job.signature, signature, signature_token)?
    };
    let n = job
        .n
        .as_deref()
        .map(|input| checked_transform(input, n, challenge_token))
        .transpose()?;
    check_deadline(job.deadline)?;
    Ok((signature, n))
}

pub(super) fn challenge_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_TOKEN_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

pub(super) fn signature_token(value: &str) -> bool {
    // Padding can appear inside the scrambled value and is escaped by query_pairs_mut.
    !value.is_empty()
        && value.len() <= MAX_TOKEN_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.=".contains(&byte))
}

fn checked_transform(
    input: &str,
    value: Option<String>,
    valid: fn(&str) -> bool,
) -> Result<String> {
    value
        .filter(|value| valid(value) && value != input && !value.starts_with("enhanced_except_"))
        .ok_or(ResolverError::InvalidResult)
}

#[test]
fn signatures_accept_scrambled_padding_without_expanding_the_challenge_alphabet() {
    assert!(signature_token("a=B0_-."));
    assert!(!signature_token("a&b"));
    assert!(!signature_token("a%3Db"));
    assert!(!challenge_token("a=b"));
    assert!(checked_transform("a=b", Some("ba=".into()), signature_token).is_ok());
}

fn check_deadline(deadline: Instant) -> Result<()> {
    if Instant::now() >= deadline {
        Err(ResolverError::TimedOut)
    } else {
        Ok(())
    }
}

fn watch(runtime: &Runtime, deadline: Instant) {
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
}

fn runtime(deadline: Instant) -> Result<Runtime> {
    check_deadline(deadline)?;
    let runtime = Runtime::new().map_err(|_| ResolverError::RuntimeFailure)?;
    runtime.set_memory_limit(MAX_HEAP_BYTES);
    runtime.set_max_stack_size(MAX_STACK_BYTES);
    watch(&runtime, deadline);
    // QuickJS starts without any filesystem, socket, process, or module-loader bindings.
    Ok(runtime)
}

fn js<T>(ctx: &Ctx<'_>, result: rquickjs::Result<T>, deadline: Instant) -> Result<T> {
    result.map_err(|error| {
        if matches!(error, rquickjs::Error::Exception) {
            let _ = ctx.catch();
        }
        check_deadline(deadline)
            .err()
            .unwrap_or(ResolverError::RuntimeFailure)
    })
}

fn prepare_caya(source: &str, deadline: Instant) -> Result<(Context, Runtime)> {
    const CLOSURE_EXIT: &str = "})(_yt_player);";
    let mut matches = CAYA_WRAPPER.captures_iter(source);
    let name = matches
        .next()
        .and_then(|capture| capture.get(1))
        .ok_or(ResolverError::UnsupportedPlayer)?
        .as_str();
    if matches.next().is_some() {
        return Err(ResolverError::UnsupportedPlayer);
    }
    let (prefix, suffix) = source
        .split_once(CLOSURE_EXIT)
        .ok_or(ResolverError::UnsupportedPlayer)?;
    if suffix.contains(CLOSURE_EXIT) {
        return Err(ResolverError::UnsupportedPlayer);
    }
    let wrapped = format!(
        "{};globalThis.__swiftify_player_transform = {name};{CLOSURE_EXIT}{suffix}",
        prefix.replacen("var window=this;", "var window=globalThis;", 1),
    );
    let runtime = runtime(deadline)?;
    let context = Context::full(&runtime).map_err(|_| ResolverError::RuntimeFailure)?;
    context.with(|ctx| {
        js(&ctx, ctx.eval::<(), _>(CAYA_SUPPORT), deadline)?;
        js(&ctx, ctx.eval::<(), _>(wrapped), deadline)?;
        let exported: Value = js(
            &ctx,
            ctx.globals().get("__swiftify_player_transform"),
            deadline,
        )?;
        if !exported.is_function() {
            return Err(ResolverError::UnsupportedPlayer);
        }
        Ok(())
    })?;
    Ok((context, runtime))
}

fn caya_transform(ctx: &Ctx<'_>, job: &Job) -> Result<(Option<String>, Option<String>)> {
    let solve: Function = js(
        ctx,
        ctx.globals().get("__swiftify_caya_solve"),
        job.deadline,
    )?;
    let result: Object = js(
        ctx,
        solve.call((
            job.n.as_deref().unwrap_or(""),
            job.signature_parameter.as_str(),
            job.signature.as_str(),
        )),
        job.deadline,
    )?;
    Ok((
        js(ctx, result.get("signature"), job.deadline)?,
        js(ctx, result.get("n"), job.deadline)?,
    ))
}

fn bundle_key(source: &str) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(EJS_ABI);
    digest.update(EJS_LIB.as_bytes());
    digest.update(EJS_CORE.as_bytes());
    digest.update(source.as_bytes());
    digest.finalize().into()
}

fn prepare_ejs(
    source: &str,
    key: &[u8; 32],
    cache_dir: Option<&Path>,
    deadline: Instant,
) -> Result<(Context, Runtime)> {
    let runtime = runtime(deadline)?;
    let cached = cache_dir.and_then(|directory| cache::read(directory, key));
    let (extracted, was_cached) = match cached {
        Some(extracted) => (extracted, true),
        None => (extract_ejs(&runtime, source, deadline)?, false),
    };
    runtime.run_gc();
    let context = Context::full(&runtime).map_err(|_| ResolverError::RuntimeFailure)?;
    context.with(|ctx| {
        let code = format!(
            "var _r = {{n: null, sig: null}};\n(function (_result) {{\n{extracted}\n}})(_r);"
        );
        js(&ctx, ctx.eval::<(), _>(code), deadline)?;
        let exports: Object = js(&ctx, ctx.globals().get("_r"), deadline)?;
        let signature: Value = js(&ctx, exports.get("sig"), deadline)?;
        let n: Value = js(&ctx, exports.get("n"), deadline)?;
        if !signature.is_function() || !n.is_function() {
            return Err(ResolverError::UnsupportedPlayer);
        }
        Ok(())
    })?;
    if let Some(directory) = cache_dir.filter(|_| !was_cached && Instant::now() < deadline) {
        cache::write(directory, key, &extracted);
    }
    Ok((context, runtime))
}

fn extract_ejs(runtime: &Runtime, source: &str, deadline: Instant) -> Result<String> {
    let context = Context::full(runtime).map_err(|_| ResolverError::RuntimeFailure)?;
    context.with(|ctx| {
        js(&ctx, ctx.eval::<(), _>(EJS_LIB), deadline)?;
        js(&ctx, ctx.eval::<(), _>("Object.assign(globalThis, lib);"), deadline)?;
        js(&ctx, ctx.eval::<(), _>(EJS_CORE), deadline)?;
        js(&ctx, ctx.globals().set("swiftifySource", source), deadline)?;
        let extracted: Value = js(&ctx, ctx.eval(
            "jsc({type:'player',player:swiftifySource,output_preprocessed:true,requests:[]}).preprocessed_player",
        ), deadline)?;
        let source = extracted.into_string().ok_or(ResolverError::UnsupportedPlayer)?;
        let text = js(&ctx, source.to_string(), deadline)?;
        if text.is_empty() || text.len() > MAX_SOURCE_BYTES {
            return Err(ResolverError::UnsupportedPlayer);
        }
        Ok(text)
    })
}

fn ejs_transform(ctx: &Ctx<'_>, job: &Job) -> Result<(Option<String>, Option<String>)> {
    let exports: Object = js(ctx, ctx.globals().get("_r"), job.deadline)?;
    let call = |key, input: &str| -> Result<String> {
        let solve: Function = js(ctx, exports.get(key), job.deadline)?;
        js(ctx, solve.call((input,)), job.deadline)
    };
    let signature = (!job.signature.is_empty())
        .then(|| call("sig", &job.signature))
        .transpose()?;
    let n = job.n.as_deref().map(|n| call("n", n)).transpose()?;
    Ok((signature, n))
}

#[cfg(unix)]
mod cache {
    use std::fs::{self, OpenOptions};
    use std::io::{self, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::path::Path;

    use sha2::{Digest, Sha256};

    use super::MAX_SOURCE_BYTES;

    const DIRECTORY: &str = "youtube-player-resolver";
    const ENTRY: &str = "extracted-v1";
    const HEADER_BYTES: usize = 32 + 32;
    const MAX_FILE_BYTES: usize = HEADER_BYTES + MAX_SOURCE_BYTES;

    fn private(metadata: &fs::Metadata) -> bool {
        // SAFETY: geteuid takes no arguments and returns the process effective UID.
        metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o077 == 0
    }

    pub(super) fn read(root: &Path, key: &[u8; 32]) -> Option<String> {
        let directory = root.join(DIRECTORY);
        let metadata = fs::symlink_metadata(&directory).ok()?;
        if !metadata.is_dir() || !private(&metadata) {
            return None;
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(directory.join(ENTRY))
            .ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || !private(&metadata) || metadata.len() > MAX_FILE_BYTES as u64 {
            return None;
        }
        let mut bytes = Vec::new();
        file.take((MAX_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        let (header, source) = bytes.split_at_checked(HEADER_BYTES)?;
        if &header[..32] != key || source.is_empty() || source.len() > MAX_SOURCE_BYTES {
            return None;
        }
        let source_hash: [u8; 32] = Sha256::digest(source).into();
        if header[32..] != source_hash {
            return None;
        }
        String::from_utf8(bytes.into_iter().skip(HEADER_BYTES).collect()).ok()
    }

    pub(super) fn write(root: &Path, key: &[u8; 32], source: &str) {
        fn replace(root: &Path, key: &[u8; 32], source: &str) -> io::Result<()> {
            let directory = root.join(DIRECTORY);
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&directory)?;
            let metadata = fs::symlink_metadata(&directory)?;
            if !metadata.is_dir() || !private(&metadata) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let mut pending = tempfile::NamedTempFile::new_in(&directory)?;
            pending.write_all(key)?;
            pending.write_all(&Sha256::digest(source.as_bytes()))?;
            pending.write_all(source.as_bytes())?;
            pending.as_file().sync_all()?;
            pending.persist(directory.join(ENTRY))?;
            Ok(())
        }

        let _ = replace(root, key, source);
    }
}

#[cfg(not(unix))]
mod cache {
    use std::path::Path;

    pub(super) fn read(_: &Path, _: &[u8; 32]) -> Option<String> {
        None
    }

    pub(super) fn write(_: &Path, _: &[u8; 32], _: &str) {}
}
