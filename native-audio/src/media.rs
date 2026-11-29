// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Opens independent readers for the same recording. The player can keep the
/// previous reader active while preparing a new one for a seek.
pub trait MediaProvider: Send + Sync {
    fn open(&self) -> io::Result<MediaInput>;

    /// A provider with interruptible I/O can retain this token in its reader.
    /// Reads and seeks must still have a deadline if the transport cannot wake
    /// promptly. File providers can use the default implementation.
    fn open_cancellable(&self, _cancellation: MediaCancellation) -> io::Result<MediaInput> {
        self.open()
    }
}

/// Cancellation for one opened reader. Reopening the same media receives a
/// different token, so cancelling a previous decoder leaves its replacement alone.
#[derive(Clone, Default)]
pub struct MediaCancellation(Arc<AtomicBool>);

impl MediaCancellation {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn check(&self) -> io::Result<()> {
        if self.is_cancelled() {
            // Interrupted would invite format readers to retry immediately.
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        Ok(())
    }
}

trait ReadSeek: Read + Seek + Send + Sync {}
impl<T: Read + Seek + Send + Sync> ReadSeek for T {}

/// A seekable stream starting at its first byte. Length and extension are
/// optional. Remote implementations must bound read and seek times.
pub struct MediaInput {
    reader: Box<dyn ReadSeek>,
    pub(crate) byte_len: Option<u64>,
    pub(crate) extension: Option<String>,
    pub(crate) failure: ReadFailure,
    pub(crate) seek_failure: ReadFailure,
    cancellation: MediaCancellation,
}

impl MediaInput {
    pub fn new(
        reader: impl Read + Seek + Send + Sync + 'static,
        byte_len: Option<u64>,
        extension: Option<String>,
    ) -> Self {
        Self {
            reader: Box::new(reader),
            byte_len,
            extension,
            failure: ReadFailure::default(),
            seek_failure: ReadFailure::default(),
            cancellation: MediaCancellation::default(),
        }
    }

    /// Observe a decoder's terminal read errors without retaining input details.
    pub fn read_failure(&self) -> ReadFailure {
        self.failure.clone()
    }

    pub fn seek_failure(&self) -> ReadFailure {
        self.seek_failure.clone()
    }

    pub fn with_cancellation(mut self, cancellation: MediaCancellation) -> Self {
        self.cancellation = cancellation;
        self
    }
}

impl Read for MediaInput {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.cancellation.check()?;
        self.reader.read(buffer).inspect_err(|error| {
            if error.kind() != io::ErrorKind::Interrupted {
                self.failure.record(error.kind());
            }
        })
    }
}

impl Seek for MediaInput {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.cancellation.check()?;
        self.reader.seek(position).inspect_err(|error| {
            if error.kind() != io::ErrorKind::Interrupted {
                self.seek_failure.record(error.kind());
            }
        })
    }
}

impl symphonia::core::io::MediaSource for MediaInput {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        self.byte_len
    }
}

/// Keeps the first terminal failure without copying credential-bearing details.
#[derive(Clone, Default)]
pub struct ReadFailure(Arc<Mutex<Option<io::ErrorKind>>>);

impl ReadFailure {
    pub(crate) fn record(&self, kind: io::ErrorKind) {
        if let Ok(mut failure) = self.0.lock() {
            failure.get_or_insert(kind);
        }
    }

    pub fn kind(&self) -> Option<io::ErrorKind> {
        self.0.lock().ok().and_then(|failure| *failure)
    }

    pub fn clear(&self) {
        if let Ok(mut failure) = self.0.lock() {
            *failure = None;
        }
    }
}

#[cfg(feature = "player")]
pub(crate) struct FileMedia(pub(crate) std::path::PathBuf);

#[cfg(feature = "player")]
impl MediaProvider for FileMedia {
    fn open(&self) -> io::Result<MediaInput> {
        open_regular_file(&self.0)
    }
}

pub fn open_regular_file(path: &Path) -> io::Result<MediaInput> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_owned);
    Ok(MediaInput::new(file, Some(length), extension))
}
