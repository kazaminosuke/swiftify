// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use reqwest::{
    Client, RequestBuilder, Url,
    header::{
        ACCEPT, ACCEPT_ENCODING, ACCEPT_LANGUAGE, AUTHORIZATION, COOKIE, HeaderValue, ORIGIN,
        REFERER, SET_COOKIE, USER_AGENT,
    },
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};
use tokio::sync::Mutex;

use super::{YoutubeError, is_video_id};

const MUSIC: &str = "https://music.youtube.com";
const ANONYMOUS_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const VALID_COOKIES: &[&str] = &[
    "APISID",
    "HSID",
    "SAPISID",
    "SID",
    "SIDCC",
    "SSID",
    "LOGIN_INFO",
    "PREF",
    "VISITOR_INFO1_LIVE",
    "VISITOR_PRIVACY_METADATA",
    "YSC",
    "__Secure-ROLLOUT_TOKEN",
    "__Secure-YNID",
    "__Secure-1PAPISID",
    "__Secure-1PSID",
    "__Secure-1PSIDCC",
    "__Secure-1PSIDTS",
    "__Secure-3PAPISID",
    "__Secure-3PSID",
    "__Secure-3PSIDCC",
    "__Secure-3PSIDTS",
];
const VISITOR_COOKIES: &[&str] = &[
    "VISITOR_INFO1_LIVE",
    "VISITOR_PRIVACY_METADATA",
    "YSC",
    "__Secure-ROLLOUT_TOKEN",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Auth {
    cookies: BTreeMap<String, String>,
    user_agent: String,
}

impl Auth {
    pub(super) fn parse(raw: &str) -> Result<Self, YoutubeError> {
        if raw.len() > 32_768 {
            return Err(YoutubeError::InvalidRequest);
        }
        let auth: Self = serde_json::from_str(raw).map_err(|_| YoutubeError::InvalidRequest)?;
        if !auth
            .cookies
            .iter()
            .all(|(key, value)| VALID_COOKIES.contains(&key.as_str()) && valid_cookie(value))
            || !(auth.cookies.contains_key("SAPISID")
                || auth.cookies.contains_key("__Secure-3PAPISID"))
            || !(10..=250).contains(&auth.user_agent.len())
            || !auth.user_agent.bytes().all(|b| (b' '..=b'~').contains(&b))
        {
            return Err(YoutubeError::InvalidRequest);
        }
        Ok(auth)
    }

    fn authorization(&self) -> Result<HeaderValue, YoutubeError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| YoutubeError::Credentials)?
            .as_secs();
        let parts = [
            ("SAPISIDHASH", "SAPISID"),
            ("SAPISID1PHASH", "__Secure-1PAPISID"),
            ("SAPISID3PHASH", "__Secure-3PAPISID"),
        ]
        .iter()
        .filter_map(|(scheme, key)| {
            let cookie = self.cookies.get(*key)?;
            let digest = Sha1::digest(format!("{now} {cookie} {MUSIC}"));
            use std::fmt::Write;
            let mut value = format!("{scheme} {now}_");
            for byte in digest {
                write!(value, "{byte:02x}").ok()?;
            }
            Some(value)
        })
        .collect::<Vec<_>>()
        .join(" ");
        sensitive_header(&parts)
    }
}

fn valid_cookie(value: &str) -> bool {
    (1..=4096).contains(&value.len())
        && value.bytes().all(
            |byte| matches!(byte, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e),
        )
}

fn cookie_header(cookies: &BTreeMap<String, String>) -> Result<HeaderValue, YoutubeError> {
    let text = cookies
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    sensitive_header(&text)
}

fn sensitive_header(value: &str) -> Result<HeaderValue, YoutubeError> {
    let mut value = HeaderValue::from_str(value).map_err(|_| YoutubeError::InvalidRequest)?;
    value.set_sensitive(true);
    Ok(value)
}

pub(super) struct Transport {
    pub(super) client: Client,
    pub(super) lyric_requests: super::lrclib::Requests,
    prefer_japanese: AtomicBool,
    locale_generation: AtomicU64,
    bundle: Mutex<Option<(Url, Arc<Bundle>)>>,
    timestamp: regex::Regex,
}

pub(super) struct Bundle {
    pub(super) source: Arc<str>,
    pub(super) timestamp: u64,
}

impl Transport {
    pub(super) fn new() -> Result<Self, YoutubeError> {
        let mut defaults = reqwest::header::HeaderMap::new();
        defaults.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        let client = Client::builder()
            .default_headers(defaults)
            .https_only(true)
            // This host's Music route resets HTTP/2 streams before any status.
            .http1_only()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .connect_timeout(Duration::from_secs(7))
            .timeout(Duration::from_secs(18))
            .build()
            .map_err(|_| YoutubeError::Network)?;
        let timestamp =
            regex::Regex::new(r#"["']?\b(?:signatureTimestamp|sts)["']?\s*:\s*([0-9]{5,10})\b"#)
                .map_err(|_| YoutubeError::Player)?;
        Ok(Self {
            client,
            lyric_requests: super::lrclib::Requests::new(),
            prefer_japanese: AtomicBool::new(false),
            locale_generation: AtomicU64::new(0),
            timestamp,
            bundle: Mutex::new(None),
        })
    }

    pub(super) fn set_locale(&self, language: &str) {
        let next = language.trim().to_ascii_lowercase().starts_with("ja");
        if self.prefer_japanese.swap(next, Ordering::AcqRel) != next {
            self.locale_generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub(super) fn prefer_japanese(&self) -> bool {
        self.prefer_japanese.load(Ordering::Acquire)
    }

    fn accept_language(&self) -> &'static str {
        if self.prefer_japanese() {
            "ja-JP,ja;q=0.9,en-US;q=0.7,en;q=0.5"
        } else {
            "en-US,en;q=0.9"
        }
    }

    pub(super) async fn bundle(&self, config: &Config) -> Result<Arc<Bundle>, YoutubeError> {
        let url = config.player.as_ref().ok_or(YoutubeError::Player)?;
        let mut cached = self.bundle.lock().await;
        if let Some((previous, bundle)) = &*cached
            && previous == url
        {
            return Ok(bundle.clone());
        }
        let response = send(
            self.client
                .get(url.clone())
                .header(USER_AGENT, ANONYMOUS_AGENT),
        )
        .await?;
        let source = String::from_utf8(read_bounded(response, 8 * 1024 * 1024).await?)
            .map_err(|_| YoutubeError::Player)?;
        let timestamps: BTreeSet<_> = self
            .timestamp
            .captures_iter(&source)
            .filter_map(|item| item[1].parse().ok())
            .collect();
        if timestamps.len() != 1 {
            return Err(YoutubeError::Player);
        }
        let timestamp = *timestamps.first().ok_or(YoutubeError::Player)?;
        let bundle = Arc::new(Bundle {
            source: Arc::from(source),
            timestamp,
        });
        *cached = Some((url.clone(), bundle.clone()));
        Ok(bundle)
    }
}

pub(super) struct Config {
    client: Value,
    user: Value,
    account_index: String,
    public_key: Option<String>,
    player: Option<Url>,
    visitor: BTreeMap<String, String>,
    locale_generation: u64,
}

pub(super) struct Session {
    transport: Arc<Transport>,
    auth: Option<Auth>,
    config: Mutex<Option<(Instant, Arc<Config>)>>,
}

impl Session {
    pub(super) fn new(transport: Arc<Transport>, auth: Option<Auth>) -> Self {
        Self {
            transport,
            auth,
            config: Mutex::new(None),
        }
    }

    pub(super) fn is_authenticated(&self) -> bool {
        self.auth.is_some()
    }

    pub(super) fn transport(&self) -> &Transport {
        &self.transport
    }

    pub(super) async fn fallback_lyrics(&self, request: &Value) -> Result<Value, YoutubeError> {
        super::lrclib::lookup(self, request).await
    }

    pub(super) async fn bootstrap(
        &self,
        video_id: Option<&str>,
    ) -> Result<Arc<Config>, YoutubeError> {
        let mut cache = self.config.lock().await;
        let locale_generation = self.transport.locale_generation.load(Ordering::Acquire);
        if let Some((created, config)) = &*cache
            && created.elapsed() < Duration::from_secs(600)
            && config.locale_generation == locale_generation
            && (video_id.is_none() || config.player.is_some())
        {
            return Ok(config.clone());
        }
        let uri = if let Some(video_id) = video_id {
            watch_url(video_id)?
        } else {
            Url::parse(MUSIC).map_err(|_| YoutubeError::InvalidRequest)?
        };
        let mut request = self
            .transport
            .client
            .get(uri)
            .header(ACCEPT, "text/html")
            .header(ACCEPT_LANGUAGE, self.transport.accept_language())
            .header(USER_AGENT, self.agent());
        if let Some(auth) = &self.auth {
            request = request.header(COOKIE, cookie_header(&auth.cookies)?);
        }
        #[cfg(test)]
        self.transport.lyric_requests.catalogue_started.fetch_add(1, Ordering::Relaxed);
        let response = send(request).await?;
        let mut visitor = BTreeMap::new();
        if self.auth.is_none() {
            for value in response.headers().get_all(SET_COOKIE) {
                let pair = value
                    .to_str()
                    .ok()
                    .and_then(|text| text.split(';').next())
                    .and_then(|text| text.split_once('='));
                if let Some((key, value)) = pair
                    && VISITOR_COOKIES.contains(&key)
                    && valid_cookie(value)
                {
                    visitor.insert(key.to_owned(), value.to_owned());
                }
            }
        }
        let bytes = read_bounded(response, 5 * 1024 * 1024).await?;
        let html = std::str::from_utf8(&bytes).map_err(|_| YoutubeError::Response)?;
        let mut fields = parse_config(html);
        // Account validation uses the Music home page and is independent of content availability.
        if self.auth.is_some() && fields.get("LOGGED_IN") != Some(&Value::Bool(true)) {
            return Err(YoutubeError::Credentials);
        }
        let player = fields
            .get("PLAYER_JS_URL")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .or_else(|| {
                fields
                    .get("WEB_PLAYER_CONTEXT_CONFIGS")?
                    .pointer("/WEB_PLAYER_CONTEXT_CONFIG_ID_MUSIC_WATCH/jsUrl")?
                    .as_str()
            })
            .and_then(player_url);
        let public_key = fields
            .get("INNERTUBE_API_KEY")
            .and_then(Value::as_str)
            .filter(|key| {
                key.len() <= 96
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
            .map(str::to_owned);
        let account_index = match fields.get("SESSION_INDEX") {
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_u64().map(|n| n.to_string()))
                .ok_or(YoutubeError::Response)?,
            None => "0".to_owned(),
        };
        if account_index.is_empty()
            || account_index.len() > 5
            || !account_index.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(YoutubeError::Response);
        }
        let mut context = fields
            .remove("INNERTUBE_CONTEXT")
            .ok_or(YoutubeError::Response)?;
        let client = context
            .get_mut("client")
            .and_then(Value::as_object_mut)
            .ok_or(YoutubeError::Response)?;
        if client.get("clientName").and_then(Value::as_str) != Some("WEB_REMIX")
            || !client
                .get("clientVersion")
                .and_then(Value::as_str)
                .is_some_and(valid_version)
        {
            return Err(YoutubeError::Response);
        }
        client.remove("remoteHost");
        let client = Value::Object(std::mem::take(client));
        let user = if self.auth.is_some() {
            context
                .get_mut("user")
                .map(std::mem::take)
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}))
        } else {
            json!({})
        };
        let config = Arc::new(Config {
            client,
            user,
            account_index,
            public_key,
            player,
            visitor,
            locale_generation,
        });
        *cache = Some((Instant::now(), config.clone()));
        Ok(config)
    }

    pub(super) async fn post(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
        body: Value,
    ) -> Result<Value, YoutubeError> {
        let config = self.bootstrap(None).await?;
        self.post_with(&config, endpoint, params, body, None, false)
            .await
    }

    pub(super) async fn timed_lyrics(&self, browse_id: &str) -> Result<Value, YoutubeError> {
        let config = self.bootstrap(None).await?;
        self.post_with(
            &config,
            "browse",
            &[],
            json!({"browseId": browse_id}),
            None,
            true,
        )
        .await
    }

    pub(super) async fn post_with(
        &self,
        config: &Config,
        endpoint: &str,
        params: &[(&str, &str)],
        mut body: Value,
        video_id: Option<&str>,
        anonymous_mobile_lyrics: bool,
    ) -> Result<Value, YoutubeError> {
        if matches!(
            endpoint,
            "playlist/create"
                | "playlist/delete"
                | "browse/edit_playlist"
                | "like/like"
                | "like/dislike"
                | "like/removelike"
                | "feedback"
                | "subscription/subscribe"
                | "subscription/unsubscribe"
                | "account/account_menu"
        ) && (self.auth.is_none() || anonymous_mobile_lyrics)
        {
            return Err(YoutubeError::Unavailable);
        }
        if !matches!(
            endpoint,
            "player"
                | "search"
                | "music/get_search_suggestions"
                | "browse"
                | "next"
                | "like/like"
                | "like/dislike"
                | "like/removelike"
                | "feedback"
                | "account/account_menu"
                | "subscription/subscribe"
                | "subscription/unsubscribe"
                | "playlist/create"
                | "playlist/delete"
                | "browse/edit_playlist"
        ) || params.len() > 12
            || params.iter().any(|(key, val)| {
                !matches!(*key, "continuation" | "ctoken" | "type" | "itct") || val.len() > 16_384
            })
        {
            return Err(YoutubeError::InvalidRequest);
        }
        let mut url = Url::parse(&format!("{MUSIC}/youtubei/v1/{endpoint}"))
            .map_err(|_| YoutubeError::InvalidRequest)?;
        url.query_pairs_mut()
            .append_pair("prettyPrint", "false")
            .extend_pairs(params);
        if let Some(key) = &config.public_key {
            url.query_pairs_mut().append_pair("key", key);
        }
        let mut client = config.client.clone();
        let (name, auth, agent) = if anonymous_mobile_lyrics {
            client["clientName"] = json!("ANDROID_MUSIC");
            client["clientVersion"] = json!("7.21.50");
            if let Some(client) = client.as_object_mut() {
                client.remove("visitorData");
            }
            // This is a separate lyrics representation. Keep signed-in cookies and visitor IDs on WEB_REMIX.
            ("21", None, ANONYMOUS_AGENT)
        } else {
            if self.transport.prefer_japanese() {
                client["hl"] = json!("ja");
                client["gl"] = json!("JP");
            }
            ("67", self.auth.as_ref(), self.agent())
        };
        let mut request = self
            .transport
            .client
            .post(url)
            .header(ACCEPT, "application/json")
            .header(ACCEPT_LANGUAGE, self.transport.accept_language())
            .header(USER_AGENT, agent)
            .header(ORIGIN, MUSIC)
            .header("X-Origin", MUSIC)
            .header("X-YouTube-Client-Name", name)
            .header(
                "X-YouTube-Client-Version",
                client["clientVersion"]
                    .as_str()
                    .ok_or(YoutubeError::Response)?,
            );
        if let Some(video_id) = video_id {
            request = request.header(REFERER, watch_url(video_id)?.as_str());
        }
        if let Some(visitor) = client["visitorData"].as_str() {
            request = request.header("X-Goog-Visitor-Id", sensitive_header(visitor)?);
        }
        if let Some(auth) = auth {
            request = request
                .header(COOKIE, cookie_header(&auth.cookies)?)
                .header(AUTHORIZATION, auth.authorization()?)
                .header("X-Goog-Authuser", &config.account_index)
                .header("X-Youtube-Bootstrap-Logged-In", "true");
        } else if !anonymous_mobile_lyrics && !config.visitor.is_empty() {
            request = request.header(COOKIE, cookie_header(&config.visitor)?);
        }
        body.as_object_mut().ok_or(YoutubeError::InvalidRequest)?.insert("context".into(), json!({
            "client": client, "user": if auth.is_some() { config.user.clone() } else { json!({}) },
            "request": {"useSsl": true}
        }));
        #[cfg(test)]
        self.transport.lyric_requests.catalogue_started.fetch_add(1, Ordering::Relaxed);
        let bytes = read_bounded(send(request.json(&body)).await?, 5 * 1024 * 1024).await?;
        let payload: Value = serde_json::from_slice(&bytes).map_err(|_| YoutubeError::Response)?;
        if let Some(error) = payload.get("error") {
            return Err(match error.get("code").and_then(Value::as_u64) {
                Some(401 | 403 | 429 | 451) => YoutubeError::Denied,
                Some(404 | 410) => YoutubeError::Unavailable,
                _ => YoutubeError::Response,
            });
        }
        if !payload.is_object() {
            return Err(YoutubeError::Response);
        }
        Ok(payload)
    }

    pub(super) async fn send_playback_history(
        &self,
        tracking_url: &str,
        params: &[(&str, &str)],
    ) -> Result<(), YoutubeError> {
        let auth = self.auth.as_ref().ok_or(YoutubeError::Unavailable)?;
        let config = self.bootstrap(None).await?;
        let mut url = validate_history_url(tracking_url)?;
        if params.len() > 12
            || params
                .iter()
                .any(|(key, val)| key.is_empty() || val.len() > 4096)
        {
            return Err(YoutubeError::InvalidRequest);
        }
        url.query_pairs_mut().extend_pairs(params);
        let mut request = self
            .transport
            .client
            .get(url)
            .header(ACCEPT_LANGUAGE, self.transport.accept_language())
            .header(USER_AGENT, self.agent())
            .header(ORIGIN, MUSIC)
            .header(REFERER, format!("{MUSIC}/"))
            .header(COOKIE, cookie_header(&auth.cookies)?)
            .header(AUTHORIZATION, auth.authorization()?)
            .header("X-Goog-Authuser", &config.account_index);
        if let Some(visitor) = config.client["visitorData"].as_str() {
            request = request.header("X-Goog-Visitor-Id", sensitive_header(visitor)?);
        }
        if let Some(response) = send_allow_no_content(request).await? {
            let _ = read_bounded(response, 64 * 1024).await?;
        }
        Ok(())
    }

    fn agent(&self) -> &str {
        self.auth
            .as_ref()
            .map_or(ANONYMOUS_AGENT, |auth| &auth.user_agent)
    }
}

fn valid_version(version: &str) -> bool {
    (4..=32).contains(&version.len()) && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn validate_history_url(raw: &str) -> Result<Url, YoutubeError> {
    let url = Url::parse(raw).map_err(|_| YoutubeError::InvalidRequest)?;
    if raw.len() <= 4096
        && url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && matches!(url.host_str(), Some("s.youtube.com" | "music.youtube.com"))
        && url.path() == "/api/stats/playback"
    {
        Ok(url)
    } else {
        Err(YoutubeError::InvalidRequest)
    }
}

fn watch_url(video_id: &str) -> Result<Url, YoutubeError> {
    if !is_video_id(video_id) {
        return Err(YoutubeError::InvalidRequest);
    }
    Url::parse(&format!("{MUSIC}/watch?v={video_id}")).map_err(|_| YoutubeError::InvalidRequest)
}

fn parse_config(html: &str) -> Map<String, Value> {
    let mut fields = Map::new();
    for (_, after_name) in html.match_indices("ytcfg.set").filter_map(|(start, name)| {
        let previous = html[..start].chars().next_back();
        (!previous.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'))
            .then(|| (start, &html[start + name.len()..]))
    }) {
        let Some(json) = after_name
            .trim_start()
            .strip_prefix('(')
            .map(str::trim_start)
            .filter(|text| text.starts_with('{'))
        else {
            continue;
        };
        let mut decoder =
            serde_json::Deserializer::from_str(json).into_iter::<Map<String, Value>>();
        if let Some(Ok(data)) = decoder.next()
            && json[decoder.byte_offset()..].trim_start().starts_with(')')
        {
            fields.extend(data);
        }
    }
    fields
}

fn player_url(path: &str) -> Option<Url> {
    if !path.bytes().all(|b| b.is_ascii_graphic()) || path.contains("..") || path.contains('\\') {
        return None;
    }
    let url = Url::parse(MUSIC).ok()?.join(path).ok()?;
    let script = url.path().strip_prefix("/s/player/")?;
    let (id, rest) = script.split_once('/')?;
    if url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some("music.youtube.com" | "www.youtube.com")
        )
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        && rest.ends_with(".js")
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        Some(url)
    } else {
        None
    }
}

async fn send_allow_no_content(
    request: RequestBuilder,
) -> Result<Option<reqwest::Response>, YoutubeError> {
    let response = request.send().await.map_err(|_| YoutubeError::Network)?;
    match response.status().as_u16() {
        200 => Ok(Some(response)),
        204 => Ok(None),
        300..=399 | 401 | 403 | 429 | 451 => Err(YoutubeError::Denied),
        404 | 410 => Err(YoutubeError::Unavailable),
        500..=599 => Err(YoutubeError::Network),
        code => Err(YoutubeError::HttpStatus(code)),
    }
}

async fn send(request: RequestBuilder) -> Result<reqwest::Response, YoutubeError> {
    send_allow_no_content(request)
        .await?
        .ok_or(YoutubeError::HttpStatus(204))
}

pub(super) async fn read_bounded(
    mut response: reqwest::Response,
    cap: usize,
) -> Result<Vec<u8>, YoutubeError> {
    if response
        .content_length()
        .is_some_and(|length| length > cap as u64)
    {
        return Err(YoutubeError::Response);
    }
    let mut result = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| YoutubeError::Network)? {
        if chunk.len() > cap - result.len() {
            return Err(YoutubeError::Response);
        }
        result.extend_from_slice(&chunk);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_reads_json_objects_without_executing_html() {
        let fields = parse_config(
            r#"ytcfg.set({"one": "})"}); xytcfg.set({"bad": 1}); ytcfg.set({"two": true}); ytcfg.set({"bad": 2}, "a");"#,
        );
        assert_eq!(fields.get("one"), Some(&json!("})")));
        assert_eq!(fields.get("two"), Some(&json!(true)));
        assert!(!fields.contains_key("bad"));
    }

    #[test]
    fn player_urls_and_cookie_attributes_are_restricted() {
        assert!(player_url("/s/player/m8/player-plasma-ias.vflset/en_US/base.js").is_some());
        for bad in [
            "//elsewhere.example/s/player/a/base.js",
            "/s/player/a/../b.js",
            "/s/player/b/base.js?a=1",
            "https://user@www.youtube.com/s/player/a/base.js",
            "/s/player/a%2Fb/base.js",
        ] {
            assert!(player_url(bad).is_none(), "{bad}");
        }
        let auth =
            Auth::parse(r#"{"cookies":{"SAPISID":"text","SID":"x"},"userAgent":"Firefox/test"}"#);
        assert!(
            auth.is_ok_and(|auth| cookie_header(&auth.cookies).is_ok_and(|v| v.is_sensitive()))
        );
        for bad in [
            r#"{"cookies":{"SAPISID":"a;b"},"userAgent":"Firefox/test"}"#,
            r#"{"cookies":{"SAPISID":"a","Other":"b"},"userAgent":"Firefox/test"}"#,
        ] {
            assert!(Auth::parse(bad).is_err());
        }
    }

    #[test]
    fn history_tracking_urls_are_restricted_to_youtube_playback_stats() {
        assert!(validate_history_url("https://s.youtube.com/api/stats/playback?ns=yt&el=detailpage").is_ok());
        assert!(validate_history_url("https://music.youtube.com/api/stats/playback?el=detailpage").is_ok());
        for bad in [
            "http://s.youtube.com/api/stats/playback",
            "https://evil.example/api/stats/playback",
            "https://s.youtube.com/api/stats/watchtime",
            "https://user@s.youtube.com/api/stats/playback",
            "https://s.youtube.com:8443/api/stats/playback",
            "https://s.youtube.com/api/stats/playback#frag",
        ] {
            assert!(validate_history_url(bad).is_err(), "{bad}");
        }
    }
}
