// SPDX-License-Identifier: GPL-3.0-or-later

//! Cookie-free, seekable reads of one authorized CDN audio object.

use std::{
    collections::VecDeque,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use reqwest::{
    Client, StatusCode, Url,
    header::{ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, HeaderMap, RANGE},
};
use swiftify_native_audio::media::{MediaCancellation, MediaInput, MediaProvider};
use tokio::{runtime::Handle, time};

const BLOCK_BYTES: u64 = 64 * 1024;
/// the first 24 seconds of a song at 256 kbps, and a little over
const CACHED_BLOCKS: usize = 14;
const DEADLINE: Duration = Duration::from_secs(3);
const CANCEL_POLL: Duration = Duration::from_millis(10);

#[derive(Clone)]
pub(crate) struct HttpAudio {
    object: Arc<RemoteObject>,
}

impl HttpAudio {
    /// The client must disable redirects, automatic decoding, retries, and
    /// credential defaults. Session headers are applied to Music requests only.
    pub(crate) fn new(
        client: Client,
        url: Url,
        len: u64,
        extension: &str,
        handle: Handle,
        index_range: Option<(u64, u64)>,
    ) -> Result<Self, String> {
        let extension = match extension {
            "webm" => "webm",
            "m4a" => "m4a",
            _ => return Err("unsupported audio container".into()),
        };
        if !valid_cdn_url(&url) || len == 0 {
            return Err("invalid audio locator".into());
        }
        let index_blocks = index_range
            .filter(|&(start, end)| start <= end && end < len)
            .map(|(start, end)| {
                let first = start / BLOCK_BYTES;
                (first, (end / BLOCK_BYTES).min(first + 1))
            });
        Ok(Self {
            object: Arc::new(RemoteObject {
                client,
                url,
                len,
                extension,
                handle,
                index_blocks,
                cache: Mutex::new(BlockCache::new(len, index_blocks)),
                miss: tokio::sync::Mutex::new(()),
                denied: AtomicBool::new(false),
            }),
        })
    }

    pub(crate) fn prebuffer(&self, cancellation: &MediaCancellation) -> io::Result<()> {
        self.object.block(0, cancellation)?;
        if let Some((first, last)) = self.object.index_blocks {
            for block in first..=last {
                self.object.block(block, cancellation)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn valid_cdn_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.domain().is_some_and(|domain| {
            domain == "googlevideo.com" || domain.ends_with(".googlevideo.com")
        })
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.path() == "/videoplayback"
        && url.as_str().len() <= 16 * 1024
}

impl MediaProvider for HttpAudio {
    fn open(&self) -> io::Result<MediaInput> {
        self.open_cancellable(MediaCancellation::default())
    }

    fn open_cancellable(&self, cancellation: MediaCancellation) -> io::Result<MediaInput> {
        self.object.check(&cancellation)?;
        if let Some((first, last)) = self.object.index_blocks {
            for block in first..=last {
                self.object.block(block, &cancellation)?;
            }
        }
        let reader = HttpReader {
            object: Arc::clone(&self.object),
            position: 0,
            cancellation,
            terminal: None,
        };
        Ok(MediaInput::new(
            reader,
            Some(self.object.len),
            Some(self.object.extension.to_owned()),
        ))
    }
}

struct RemoteObject {
    client: Client,
    url: Url,
    len: u64,
    extension: &'static str,
    handle: Handle,
    index_blocks: Option<(u64, u64)>,
    cache: Mutex<BlockCache>,
    miss: tokio::sync::Mutex<()>,
    denied: AtomicBool,
}

impl RemoteObject {
    fn check(&self, cancellation: &MediaCancellation) -> io::Result<()> {
        if cancellation.is_cancelled() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        if self.denied.load(Ordering::Acquire) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn cached(&self, index: u64) -> Option<Arc<[u8]>> {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(index)
    }

    fn block(&self, index: u64, cancellation: &MediaCancellation) -> io::Result<Arc<[u8]>> {
        self.check(cancellation)?;
        if let Some(block) = self.cached(index) {
            return Ok(block);
        }

        // Decoder preparation runs in spawn_blocking; playback reads on the
        // PCM producer thread. Neither the audio callback nor the async
        // control runtime performs synchronous network I/O.
        self.handle.block_on(async {
            let fetch = time::timeout(DEADLINE, async {
                // At most one in-flight request per locator, including the old
                // and new decoders while a seek is being prepared.
                let _miss = self.miss.lock().await;
                self.check(cancellation)?;
                if let Some(block) = self.cached(index) {
                    return Ok(block);
                }
                let block = self.fetch(index).await?;
                self.check(cancellation)?;
                self.cache
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(index, Arc::clone(&block));
                Ok(block)
            });
            tokio::select! {
                biased;
                _ = cancelled(cancellation) => Err(io::ErrorKind::ConnectionAborted.into()),
                result = fetch => result.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())),
            }
        })
    }

    async fn fetch(&self, index: u64) -> io::Result<Arc<[u8]>> {
        let start = index * BLOCK_BYTES;
        let end = start.saturating_add(BLOCK_BYTES - 1).min(self.len - 1);
        let wanted = (end - start + 1) as usize;
        let mut response = self
            .client
            .get(self.url.clone())
            .header(RANGE, format!("bytes={start}-{end}"))
            .header(ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(request_error)?;

        match response.status() {
            StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::PROXY_AUTHENTICATION_REQUIRED
            | StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS => {
                self.denied.store(true, Ordering::Release);
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            StatusCode::PARTIAL_CONTENT => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        if !valid_response(response.headers(), start, end, self.len) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut block = Vec::with_capacity(wanted);
        while let Some(chunk) = response.chunk().await.map_err(request_error)? {
            if chunk.len() > wanted - block.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            block.extend_from_slice(&chunk);
        }
        if block.len() != wanted {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Arc::from(block))
    }
}

async fn cancelled(cancellation: &MediaCancellation) {
    while !cancellation.is_cancelled() {
        time::sleep(CANCEL_POLL).await;
    }
}

fn request_error(error: reqwest::Error) -> io::Error {
    // Reqwest errors can include the signed URL. Keep only a static category.
    let kind = if error.is_timeout() {
        io::ErrorKind::TimedOut
    } else if error.is_connect() {
        io::ErrorKind::ConnectionRefused
    } else if error.is_body() {
        io::ErrorKind::UnexpectedEof
    } else {
        io::ErrorKind::ConnectionAborted
    };
    kind.into()
}

fn valid_response(headers: &HeaderMap, start: u64, end: u64, len: u64) -> bool {
    let mut ranges = headers.get_all(CONTENT_RANGE).iter();
    let expected = format!("bytes {start}-{end}/{len}");
    ranges.next().and_then(|value| value.to_str().ok()) == Some(expected.as_str())
        && ranges.next().is_none()
        && headers
            .get_all(CONTENT_ENCODING)
            .iter()
            .all(|value| value.as_bytes().eq_ignore_ascii_case(b"identity"))
        && headers.get(CONTENT_LENGTH).is_none_or(|value| {
            value.to_str().ok().and_then(|raw| raw.parse().ok()) == Some(end - start + 1)
        })
}

struct BlockCache {
    entries: VecDeque<(u64, Arc<[u8]>)>,
    tail: u64,
    index: Option<(u64, u64)>,
}

impl BlockCache {
    fn new(len: u64, index: Option<(u64, u64)>) -> Self {
        Self {
            entries: VecDeque::with_capacity(CACHED_BLOCKS),
            tail: (len - 1) / BLOCK_BYTES,
            index,
        }
    }

    fn get(&mut self, index: u64) -> Option<Arc<[u8]>> {
        let position = self.entries.iter().position(|(key, _)| *key == index)?;
        let entry = self.entries.remove(position)?;
        let block = Arc::clone(&entry.1);
        self.entries.push_front(entry);
        Some(block)
    }

    fn insert(&mut self, index: u64, block: Arc<[u8]>) {
        if self.entries.len() == CACHED_BLOCKS {
            // Keep MP4 initialization, the advertised index, and the tail
            // where an unadvertised moov box can reside.
            let tail_start = self.tail.saturating_sub(1);
            let position = self.entries.iter().rposition(|(key, _)| {
                *key != 0
                    && *key < tail_start
                    && self
                        .index
                        .is_none_or(|(start, end)| !(start..=end).contains(key))
            });
            if let Some(position) = position {
                self.entries.remove(position);
            } else {
                return;
            }
        }
        self.entries.push_front((index, block));
    }
}

struct HttpReader {
    object: Arc<RemoteObject>,
    position: u64,
    cancellation: MediaCancellation,
    terminal: Option<io::ErrorKind>,
}

impl Read for HttpReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        self.object.check(&self.cancellation)?;
        if let Some(kind) = self.terminal {
            return Err(kind.into());
        }
        if self.position >= self.object.len {
            return Ok(0);
        }

        let index = self.position / BLOCK_BYTES;
        let block = self
            .object
            .block(index, &self.cancellation)
            .inspect_err(|error| {
                self.terminal = Some(error.kind());
            })?;
        let offset = (self.position % BLOCK_BYTES) as usize;
        let count = buffer.len().min(block.len() - offset);
        buffer[..count].copy_from_slice(&block[offset..offset + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for HttpReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.object.check(&self.cancellation)?;
        self.position = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.object.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
        sync::mpsc,
        thread,
    };

    #[test]
    fn only_direct_https_cdn_locators_are_allowed() {
        let valid = "https://rr1---sn-example.googlevideo.com/videoplayback?sig=test";
        assert!(valid_cdn_url(&Url::parse(valid).unwrap()));
        for invalid in [
            "http://rr1.googlevideo.com/videoplayback",
            "https://googlevideo.com.evil.example/videoplayback",
            "https://badgooglevideo.com/videoplayback",
            "https://1234@googlevideo.com/videoplayback",
            "https://googlevideo.com:8080/videoplayback",
            "https://googlevideo.com/redirect",
            "https://googlevideo.com/videoplayback#fragment",
        ] {
            assert!(!valid_cdn_url(&Url::parse(invalid).unwrap()), "{invalid}");
        }
    }

    #[test]
    fn ranges_reject_shifted_duplicate_and_encoded_responses() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_RANGE, "bytes 65536-65635/65636".parse().unwrap());
        assert!(valid_response(&headers, 65_536, 65_635, 65_636));
        assert!(!valid_response(&headers, 65_535, 65_635, 65_636));
        assert!(!valid_response(&headers, 65_536, 65_635, 65_637));
        headers.insert(CONTENT_ENCODING, "gzip".parse().unwrap());
        assert!(!valid_response(&headers, 65_536, 65_635, 65_636));
        headers.remove(CONTENT_ENCODING);
        headers.insert(CONTENT_LENGTH, "101".parse().unwrap());
        assert!(!valid_response(&headers, 65_536, 65_635, 65_636));
        headers.remove(CONTENT_LENGTH);
        headers.append(CONTENT_RANGE, "bytes 65536-65635/65636".parse().unwrap());
        assert!(!valid_response(&headers, 65_536, 65_635, 65_636));
    }

    #[test]
    fn cache_retains_index_and_tail_without_growing() {
        let mut cache = BlockCache::new(24 * BLOCK_BYTES, Some((3, 4)));
        for index in [0, 3, 4, 22, 23].into_iter().chain(5..22) {
            cache.insert(index, Arc::from(vec![index as u8]));
            assert!(cache.entries.len() <= CACHED_BLOCKS);
        }
        for index in [0, 3, 4, 22, 23] {
            assert_eq!(cache.get(index).unwrap().as_ref(), &[index as u8]);
        }
        assert!(cache.get(5).is_none());
        assert!(cache.get(21).is_some());
    }

    fn test_provider(
        respond: impl FnOnce(TcpStream) + Send + 'static,
    ) -> (tokio::runtime::Runtime, HttpAudio, thread::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = Url::parse(&format!("http://{}/media", listener.local_addr().unwrap())).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(DEADLINE)).unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut request = String::new();
            loop {
                let n = reader.read_line(&mut request).unwrap();
                assert_ne!(n, 0);
                if request.ends_with("\r\n\r\n") {
                    break;
                }
            }
            let request = request.to_ascii_lowercase();
            assert!(request.contains("range: bytes=0-7\r\n"));
            assert!(request.contains("accept-encoding: identity\r\n"));
            assert!(!request.contains("\r\ncookie:"));
            assert!(!request.contains("\r\nauthorization:"));
            respond(stream);
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let source = HttpAudio {
            object: Arc::new(RemoteObject {
                client: Client::builder()
                    .no_proxy()
                    .retry(reqwest::retry::never())
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .unwrap(),
                url,
                len: 8,
                extension: "m4a",
                handle: runtime.handle().clone(),
                index_blocks: None,
                cache: Mutex::new(BlockCache::new(8, None)),
                miss: tokio::sync::Mutex::new(()),
                denied: AtomicBool::new(false),
            }),
        };
        (runtime, source, server)
    }

    #[test]
    fn reopening_reuses_covered_bytes_and_keeps_readers_independent() {
        let (_runtime, source, server) = test_provider(|mut stream| {
            stream.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-7/8\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh").unwrap();
        });
        let mut old = source.open().unwrap();
        let mut first_two = [0; 2];
        old.read_exact(&mut first_two).unwrap();
        assert_eq!(&first_two, b"ab");
        server.join().unwrap();

        let mut replacement = source.open().unwrap();
        replacement.seek(SeekFrom::End(-2)).unwrap();
        let mut tail = Vec::new();
        replacement.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, b"gh");
        old.read_exact(&mut first_two).unwrap();
        assert_eq!(&first_two, b"cd");
    }

    #[test]
    fn explicit_refusal_is_persistent_across_reopen() {
        let (_runtime, source, server) = test_provider(|mut stream| {
            stream
                .write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });
        let mut first = source.open().unwrap();
        assert_eq!(
            first.read(&mut [0; 1]).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        server.join().unwrap();
        assert_eq!(
            source.open().err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn cancellation_interrupts_a_blocked_response() {
        let (requested, wait_for_request) = mpsc::channel();
        let (release_server, wait_to_close) = mpsc::channel();
        let (_runtime, source, server) = test_provider(move |_stream| {
            requested.send(()).unwrap();
            let _ = wait_to_close.recv_timeout(DEADLINE);
        });
        let cancellation = MediaCancellation::default();
        let mut reader = source.open_cancellable(cancellation.clone()).unwrap();
        let (send, receive) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = reader.read(&mut [0; 1]).map_err(|error| error.kind());
            send.send(result).unwrap();
        });
        wait_for_request.recv_timeout(DEADLINE).unwrap();
        cancellation.cancel();
        let result = receive.recv_timeout(Duration::from_millis(500));
        release_server.send(()).unwrap();
        server.join().unwrap();
        worker.join().unwrap();
        assert_eq!(result.unwrap(), Err(io::ErrorKind::ConnectionAborted));
    }
}
