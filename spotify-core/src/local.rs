/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! music files of the person's own, outside spotify: what a file's tags say
//! about it, its cover, and how long it runs. it plays straight from disk
//! (SpotifyCore::play_file_as).

use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::{self, Seek, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, FileType, TaggedFileExt},
    id3::v2::{Frame, SyncTextContentType, SynchronizedTextFrame, TimestampFormat},
    mpeg::MpegFile,
    picture::{MimeType, Picture, PictureType},
    probe::Probe,
    tag::{Accessor, ItemKey, Tag, TagType},
};
use serde::{Deserialize, Serialize};
use swiftify_native_audio::symphonia::core::{
    common::Limit,
    formats::{FormatOptions, FormatReader, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::{MetadataContainer, MetadataOptions, RawValue, StandardTag, StandardVisualKey, Visual},
    units::TimeBase,
};

/// the file extensions the decoder plays
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "webm", "mka", "m4a", "mp4", "aac", "alac", "wav", "aif", "aiff",
];

/// the names a cover kept beside the files of an album goes by
const FOLDER_COVERS: &[&str] = &["cover", "folder", "front", "album", "albumart", "artwork"];
pub(crate) const MAX_COVER_BYTES: usize = 32 * 1024 * 1024;
const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// what a file says about itself. anything it does not say is left out, for
/// the front end to fill in from the file's name and folder.
#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub duration_ms: u64,
    /// whether it has any lyrics in it, which `read_lyrics` reads
    pub has_lyrics: bool,
    /// the cover: one embedded in the file, written out into the artwork
    /// folder under a name taken from its contents, or one kept beside it
    pub artwork_path: Option<String>,
}

/// what an edit changes in a file's tags: each field given is set, one given
/// empty is cleared, and one left out stays as it is
#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct TagEdits {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub date: Option<String>,
    /// as typed: a number, or empty to clear it
    pub track_number: Option<String>,
    pub disc_number: Option<String>,
    /// takes every picture out; a new cover given as well goes in after
    pub remove_artwork: bool,
}

/// writes `edits` into the file at `path`, with `artwork` (an image's bytes)
/// as its front cover when given. it is written into a copy beside the file,
/// which takes the file's place only once it is whole: a write that fails
/// leaves the song as it was
pub fn write_tags(path: &Path, edits: &TagEdits, artwork: Option<&[u8]>) -> Result<(), String> {
    if artwork.is_some_and(|bytes| bytes.len() > MAX_COVER_BYTES) {
        return Err("the cover is too large".to_owned());
    }
    let real_path = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let before = fs::symlink_metadata(&real_path).map_err(|error| error.to_string())?;
    if !before.is_file() {
        return Err("the track is not a regular file".to_owned());
    }
    let mut source = fs::File::open(&real_path).map_err(|error| error.to_string())?;
    let mut file = Probe::new(&mut source)
        .guess_file_type()
        .map_err(|error| error.to_string())?
        .read()
        .map_err(|error| format!("could not read the tags of {}: {error}", path.display()))?;
    let file_type = file.file_type();

    // every tag the file keeps that can be written, its usual one, and for
    // wav the list the player itself reads: all say the same afterwards
    let mut kinds: Vec<TagType> = file.tags().iter().map(Tag::tag_type).collect();
    kinds.push(file.primary_tag_type());
    if file_type == FileType::Wav {
        kinds.push(TagType::RiffInfo);
    }
    kinds.retain(|kind| file_type.tag_support(*kind).is_writable());
    kinds.dedup();
    let mut seen = Vec::new();
    kinds.retain(|kind| {
        let new = !seen.contains(kind);
        seen.push(*kind);
        new
    });
    if kinds.is_empty() {
        return Err(format!("{} cannot hold tags", path.display()));
    }

    for kind in kinds {
        let mut tag = file.remove(kind).unwrap_or_else(|| Tag::new(kind));
        apply_edits(&mut tag, edits, artwork);
        file.insert_tag(tag);
    }

    let write = |mut source: fs::File| -> Result<(), Box<dyn std::error::Error>> {
        let directory = real_path.parent().unwrap_or(Path::new("."));
        let mut partial = tempfile::Builder::new()
            .prefix(".swiftify-tags-")
            .tempfile_in(directory)?;
        source.rewind()?;
        io::copy(&mut source, partial.as_file_mut())?;
        partial.as_file_mut().rewind()?;
        file.save_to(partial.as_file_mut(), WriteOptions::default())?;
        let current = fs::symlink_metadata(&real_path)?;
        if !same_file(&before, &current) {
            return Err(io::Error::other("the track changed during tag editing").into());
        }
        partial.as_file().set_permissions(before.permissions())?;
        partial.as_file().sync_all()?;
        // Windows requires the destination handle to be closed before replacement.
        #[cfg(windows)]
        drop(source);
        partial.persist(&real_path)?;
        Ok(())
    };
    write(source).map_err(|error| format!("could not write the tags of {}: {error}", path.display()))
}

fn same_file(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return false;
        }
    }
    after.is_file() && before.len() == after.len() && before.modified().ok() == after.modified().ok()
}

fn apply_edits(tag: &mut Tag, edits: &TagEdits, artwork: Option<&[u8]>) {
    fn text(value: &Option<String>) -> Option<Option<String>> {
        value.as_ref().map(|value| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        })
    }
    if let Some(value) = text(&edits.title) {
        match value {
            Some(value) => tag.set_title(value),
            None => tag.remove_title(),
        }
    }
    if let Some(value) = text(&edits.artist) {
        match value {
            Some(value) => tag.set_artist(value),
            None => tag.remove_artist(),
        }
    }
    if let Some(value) = text(&edits.album) {
        match value {
            Some(value) => tag.set_album(value),
            None => tag.remove_album(),
        }
    }
    if let Some(value) = text(&edits.genre) {
        match value {
            Some(value) => tag.set_genre(value),
            None => tag.remove_genre(),
        }
    }
    for (key, value) in [
        (ItemKey::AlbumArtist, &edits.album_artist),
        (ItemKey::RecordingDate, &edits.date),
    ] {
        if let Some(value) = text(value) {
            tag.remove_key(key);
            if let Some(value) = value {
                tag.insert_text(key, value);
            }
        }
    }
    if let Some(value) = text(&edits.track_number) {
        match value.as_deref().and_then(leading_number) {
            Some(number) => tag.set_track(number),
            None => tag.remove_track(),
        }
    }
    if let Some(value) = text(&edits.disc_number) {
        match value.as_deref().and_then(leading_number) {
            Some(number) => tag.set_disk(number),
            None => tag.remove_disk(),
        }
    }
    if edits.remove_artwork {
        while tag.picture_count() > 0 {
            tag.remove_picture(0);
        }
    }
    if let Some(bytes) = artwork.filter(|bytes| !bytes.is_empty()) {
        tag.remove_picture_type(PictureType::CoverFront);
        let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            MimeType::Png
        } else {
            MimeType::Jpeg
        };
        tag.push_picture(
            Picture::unchecked(bytes.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build(),
        );
    }
}

/// what lofty reads where symphonia does not, filling only what is still
/// missing: the tags of a wav's LIST INFO chunk (Symphonia 0.6.1's wav
/// reader reads them and then drops them) and, when asked for, the front
/// cover, which some files keep where symphonia does not look (a wav's id3
/// chunk)
fn lofty_fill(path: &Path, tags: &mut LocalTags, want_cover: bool) -> Option<Visual> {
    let file = Probe::open(path).ok()?.read().ok()?;
    for tag in file.tags() {
        let text = |key| tag.get_string(key).map(clean).filter(|text| !text.is_empty());
        let fill = |field: &mut Option<String>, value: Option<String>| {
            if field.is_none() {
                *field = value;
            }
        };
        fill(&mut tags.title, text(ItemKey::TrackTitle));
        fill(&mut tags.artist, text(ItemKey::TrackArtist));
        fill(&mut tags.album, text(ItemKey::AlbumTitle));
        fill(&mut tags.album_artist, text(ItemKey::AlbumArtist));
        fill(&mut tags.genre, text(ItemKey::Genre));
        fill(&mut tags.date, text(ItemKey::RecordingDate).or_else(|| text(ItemKey::Year)));
        tags.track_number = tags
            .track_number
            .or_else(|| text(ItemKey::TrackNumber).as_deref().and_then(leading_number));
        tags.disc_number = tags
            .disc_number
            .or_else(|| text(ItemKey::DiscNumber).as_deref().and_then(leading_number));
    }
    if !want_cover {
        return None;
    }
    let picture = file.tags().iter().find_map(|tag| {
        tag.get_picture_type(PictureType::CoverFront)
            .or_else(|| tag.pictures().first())
    })?;
    if picture.data().len() > MAX_COVER_BYTES {
        return None;
    }
    Some(Visual {
        media_type: Some(
            picture
                .mime_type()
                .map(|mime| mime.as_str().to_owned())
                .unwrap_or_else(|| "image/jpeg".to_owned()),
        ),
        dimensions: None,
        color_mode: None,
        usage: Some(StandardVisualKey::FrontCover),
        tags: Vec::new(),
        data: picture.data().to_vec().into_boxed_slice(),
    })
}

fn open(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let info = fs::metadata(path).map_err(|error| error.to_string())?;
    if !info.is_file() {
        return Err("the track is not a regular file".to_owned());
    }
    let file = fs::File::open(path)
        .map_err(|error| format!("could not open {}: {error}", path.display()))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }
    // the decoder's own probe: what plays is what has its tags read
    swiftify_native_audio::decode::probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default()
                .limit_tag_bytes(Limit::Maximum(2 * 1024 * 1024))
                .limit_visual_bytes(Limit::Maximum(MAX_COVER_BYTES)),
        )
        .map_err(|error| format!("could not read {}: {error}", path.display()))
}

/// the tags of the file at `path`, with an embedded cover written into
/// `artwork_dir` when there is one
pub fn read_tags(path: &Path, artwork_dir: Option<&Path>) -> Result<LocalTags, String> {
    if !path.is_file() {
        return Err("the track is not a regular file".to_owned());
    }
    let mut format = open(path)?;
    let mut tags = LocalTags::default();

    // whichever says a thing first: the newest revision (the container's
    // own tags: vorbis comments, mp4 atoms) before older ones (an mp3's
    // id3v2, read ahead of the container), and the whole file's tags before
    // the track's
    let track = format.default_track(TrackType::Audio).map(|track| u64::from(track.id));
    let mut cover: Option<Visual> = None;
    let mut metadata = format.metadata();
    let older: Vec<_> = std::iter::from_fn(|| metadata.pop()).collect();
    for revision in metadata.current().into_iter().chain(older.iter().rev()) {
        apply(&mut tags, &revision.media, &mut cover);
        for per_track in &revision.per_track {
            if Some(per_track.track_id) == track {
                apply(&mut tags, &per_track.metadata, &mut cover);
            }
        }
    }

    tags.duration_ms = duration_ms(format.as_mut());
    tags.has_lyrics = read_lyrics(path).is_some();
    let want_cover = cover.is_none() && artwork_dir.is_some();
    if want_cover || (tags.title.is_none() && tags.artist.is_none() && tags.album.is_none()) {
        let found = lofty_fill(path, &mut tags, want_cover);
        cover = cover.or(found);
    }
    tags.artwork_path = match (cover, artwork_dir) {
        (Some(visual), Some(directory)) => write_cover(&visual, directory).ok(),
        _ => None,
    }
    .or_else(|| folder_cover(path))
    .map(|cover| cover.to_string_lossy().into_owned());
    Ok(tags)
}

/// the lyrics kept in the file at `path`, as LRC, TTML or plain text: timed
/// ones rather than others
pub fn read_lyrics(path: &Path) -> Option<String> {
    let mut format = open(path).ok()?;
    let mut found = Vec::new();
    let mut gather = |container: &MetadataContainer| {
        for tag in &container.tags {
            let text = match (&tag.std, &tag.raw.value) {
                (Some(StandardTag::Lyrics(text)), _) => text.as_str(),
                (None, RawValue::String(text))
                    if matches!(
                        tag.raw.key.to_ascii_lowercase().as_str(),
                        "lyrics" | "unsyncedlyrics" | "syncedlyrics" | "txxx:lyrics" | "txxx:syncedlyrics"
                    ) =>
                {
                    text.as_str()
                }
                _ => continue,
            };
            let text = text.trim_matches(|character: char| character.is_whitespace() || character == '\0');
            if !text.is_empty() {
                found.push(text.replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
    };
    let mut metadata = format.metadata();
    while let Some(revision) = metadata.pop() {
        gather(&revision.media);
        revision.per_track.iter().for_each(|track| gather(&track.metadata));
    }
    if let Some(revision) = metadata.current() {
        gather(&revision.media);
        revision.per_track.iter().for_each(|track| gather(&track.metadata));
    }
    if found.is_empty() && let Ok(file) = Probe::open(path).and_then(|probe| probe.read()) {
        found.extend(file.tags().iter().flat_map(|tag| {
            [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
                .into_iter()
                .filter_map(|key| tag.get_string(key).map(str::trim))
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        }));
    }
    if let Some(timed) = found.iter().position(|text| is_timed(text)) {
        return Some(found.swap_remove(timed));
    }
    synchronised_text(path).or_else(|| found.into_iter().next())
}

/// whether lyrics are TTML, or LRC that says when its lines are sung
fn is_timed(text: &str) -> bool {
    if text.trim_start().starts_with('<') {
        return text.contains("<tt");
    }
    let stamped = |line: &&str| {
        let stamp = line.trim_start().strip_prefix('[').and_then(|rest| rest.split_once(']'));
        stamp.is_some_and(|(stamp, _)| {
            stamp.split_once(':').is_some_and(|(minutes, seconds)| {
                !minutes.is_empty()
                    && minutes.bytes().all(|byte| byte.is_ascii_digit())
                    && seconds.starts_with(|first: char| first.is_ascii_digit())
            })
        })
    };
    text.lines().filter(stamped).nth(1).is_some()
}

/// an mp3's SYLT frame as LRC. what begins with a line break, or any
/// of it when nothing does, begins a line; the rest are its words.
fn synchronised_text(path: &Path) -> Option<String> {
    if Probe::open(path).ok()?.guess_file_type().ok()?.file_type() != Some(FileType::Mpeg) {
        return None;
    }
    let options = ParseOptions::new().read_properties(false).read_cover_art(false);
    let file = MpegFile::read_from(&mut fs::File::open(path).ok()?, options).ok()?;
    let frames = file.id3v2()?.into_iter().filter_map(|frame| match frame {
        Frame::Binary(frame) if frame.id().as_str() == "SYLT" => {
            SynchronizedTextFrame::parse(&frame.data, frame.flags()).ok()
        }
        _ => None,
    });
    let mut frames = frames.filter(|frame| {
        frame.content_type == SyncTextContentType::Lyrics && frame.timestamp_format == TimestampFormat::MS
    });
    let words = frames.next()?.content;
    let stamp = |ms: u32| format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000);
    let broken = words.iter().any(|(_, text)| text.starts_with(['\n', '\r']));
    let mut lyrics = String::new();
    for (at, text) in &words {
        let begins = !broken || lyrics.is_empty() || text.starts_with(['\n', '\r']);
        let text = text.trim_matches(['\n', '\r', '\0']).replace(['\n', '\r'], " ");
        if begins {
            if !lyrics.is_empty() {
                lyrics.push('\n');
            }
            lyrics.push_str(&format!("[{}]", stamp(*at)));
        }
        if broken && !text.is_empty() {
            lyrics.push_str(&format!("<{}>", stamp(*at)));
        }
        lyrics.push_str(&text);
    }
    (!lyrics.is_empty()).then_some(lyrics)
}

/// how long the file at `path` runs, for a decoder that cannot say
pub fn measure_duration_ms(path: &Path) -> Option<u64> {
    let mut format = open(path).ok()?;
    Some(duration_ms(format.as_mut())).filter(|duration| *duration > 0)
}

/// which replaygain value a file plays at, and what is added to it: the
/// track's or the album's (Quod Libet, Auxio, fooyin and foobar2000 let the
/// listener choose), a pre-amp on top, and an adjustment for files without
/// tags. both adjustments stay within ±15 dB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGainPolicy {
    pub prefer_album: bool,
    pub preamp_db: f32,
    pub untagged_db: f32,
}

impl ReplayGainPolicy {
    pub fn new(prefer_album: bool, preamp_db: f32, untagged_db: f32) -> Self {
        let bounded = |db: f32| if db.is_finite() { db.clamp(-15.0, 15.0) } else { 0.0 };
        Self { prefer_album, preamp_db: bounded(preamp_db), untagged_db: bounded(untagged_db) }
    }
}

/// what a file's replaygain tags say, each value as it was found
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ReplayGainTags {
    track_gain: Option<f32>,
    album_gain: Option<f32>,
    track_peak: Option<f32>,
    album_peak: Option<f32>,
}

impl ReplayGainTags {
    /// the linear gain `policy` asks for: the preferred value when the file
    /// has it and the other one when not, each with its own peak, capped so
    /// nothing clips. a file with neither takes the untagged adjustment.
    fn gain(&self, policy: ReplayGainPolicy) -> f32 {
        let album = self.album_gain.map(|gain| (gain, self.album_peak.or(self.track_peak)));
        let track = self.track_gain.map(|gain| (gain, self.track_peak.or(self.album_peak)));
        let chosen = if policy.prefer_album { album.or(track) } else { track.or(album) };
        let Some((gain_db, peak)) = chosen else {
            return 10f32.powf(policy.untagged_db / 20.0).clamp(0.0, 4.0);
        };
        let peak = peak.filter(|peak| *peak > 0.0).unwrap_or(1.0);
        (10f32.powf((gain_db + policy.preamp_db) / 20.0)).min(1.0 / peak).clamp(0.0, 4.0)
    }
}

/// the linear gain a file's replaygain tags ask for under `policy`, capped at
/// its peak so nothing clips
pub fn replay_gain(path: &Path, policy: ReplayGainPolicy) -> f32 {
    let Ok(file) = Probe::open(path).and_then(|probe| probe.read()) else {
        return ReplayGainTags::default().gain(policy);
    };
    let find = |key: ItemKey| {
        file.tags()
            .iter()
            .find_map(|tag| tag.get_string(key))
            .and_then(parse_replay_gain_value)
    };
    ReplayGainTags {
        track_gain: find(ItemKey::ReplayGainTrackGain),
        album_gain: find(ItemKey::ReplayGainAlbumGain),
        track_peak: find(ItemKey::ReplayGainTrackPeak),
        album_peak: find(ItemKey::ReplayGainAlbumPeak),
    }
    .gain(policy)
}

fn parse_replay_gain_value(text: &str) -> Option<f32> {
    let trimmed = text
        .trim()
        .trim_end_matches(|character: char| character.is_ascii_alphabetic() || character.is_whitespace());
    trimmed.parse::<f32>().ok().filter(|value| value.is_finite())
}

fn apply(tags: &mut LocalTags, container: &MetadataContainer, cover: &mut Option<Visual>) {
    let set = |field: &mut Option<String>, text: &str| {
        let text = clean(text);
        if field.is_none() && !text.is_empty() {
            *field = Some(text);
        }
    };
    for tag in &container.tags {
        match &tag.std {
            Some(StandardTag::TrackTitle(text)) => set(&mut tags.title, text),
            Some(StandardTag::Artist(text)) => set(&mut tags.artist, text),
            Some(StandardTag::Album(text)) => set(&mut tags.album, text),
            Some(StandardTag::AlbumArtist(text)) => set(&mut tags.album_artist, text),
            Some(StandardTag::Genre(text)) => set(&mut tags.genre, text),
            Some(
                StandardTag::ReleaseDate(text)
                | StandardTag::RecordingDate(text)
                | StandardTag::OriginalReleaseDate(text),
            ) => set(&mut tags.date, text),
            Some(
                StandardTag::ReleaseYear(year)
                | StandardTag::RecordingYear(year)
                | StandardTag::OriginalReleaseYear(year),
            ) => set(&mut tags.date, &year.to_string()),
            Some(StandardTag::TrackNumber(number)) => {
                tags.track_number = tags.track_number.or_else(|| positive(*number));
            }
            Some(StandardTag::DiscNumber(number)) => {
                tags.disc_number = tags.disc_number.or_else(|| positive(*number));
            }
            Some(_) => {}
            None => {
                // a few writers name the track number in ways symphonia does
                // not know: wav's "ITRK", and plain "TRACK" comments
                if matches!(
                    tag.raw.key.to_ascii_lowercase().as_str(),
                    "itrk" | "track" | "tracknumber"
                ) && let RawValue::String(text) = &tag.raw.value
                {
                    tags.track_number = tags.track_number.or_else(|| leading_number(text));
                }
            }
        }
    }
    if cover.is_none() {
        // the front cover, or failing that whatever picture there is
        let visuals = &container.visuals;
        *cover = visuals
            .iter()
            .find(|visual| visual.usage == Some(StandardVisualKey::FrontCover))
            .or_else(|| visuals.first())
            .filter(|visual| !visual.data.is_empty())
            .cloned();
    }
}

/// id3 strings may carry their terminator
fn clean(text: &str) -> String {
    text.trim_matches(|character: char| character == '\0' || character.is_whitespace())
        .to_owned()
}

fn positive(number: u64) -> Option<u32> {
    u32::try_from(number).ok().filter(|number| *number > 0)
}

/// "3", "03" and "3/12" are all track three
fn leading_number(text: &str) -> Option<u32> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|number| *number > 0)
}

fn duration_ms(format: &mut dyn FormatReader) -> u64 {
    let Some(track) = format.default_track(TrackType::Audio) else {
        return 0;
    };
    let id = track.id;
    let rate = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .and_then(|params| params.sample_rate)
        .filter(|rate| *rate > 0);
    if let Some(rate) = rate
        && let Some(duration) = swiftify_native_audio::decode::container_duration(format, track, rate)
    {
        return duration.as_millis().try_into().unwrap_or(0);
    }
    // nothing in the container says (a variable rate mp3 without a header):
    // read the packets, which reads the file without decoding it, to where
    // the last one ends
    let Some(time_base) = track.time_base.or_else(|| rate.and_then(|rate| TimeBase::try_new(1, rate))) else {
        return 0;
    };
    let mut end = 0i64;
    let deadline = Instant::now() + Duration::from_secs(2);
    for _ in 0..1_000_000 {
        if Instant::now() >= deadline {
            break;
        }
        match format.next_packet() {
            Ok(Some(packet)) if packet.track_id == id => {
                let duration = i64::try_from(packet.dur.get()).unwrap_or(i64::MAX);
                end = end.max(packet.pts.get().saturating_add(duration));
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => {
                let end = u64::try_from(end).unwrap_or(0);
                return time_base
                    .calc_duration(end.into())
                    .map_or(0, |time| u64::try_from(time.as_nanos() / 1_000_000).unwrap_or(0));
            }
        }
    }
    // A partial traversal is not a duration.
    0
}

fn write_cover(visual: &Visual, directory: &Path) -> io::Result<PathBuf> {
    let extension = match visual.media_type.as_deref().unwrap_or_default() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "jpg",
    };
    // named by what it holds: an album's tracks all share one file
    let mut hasher = DefaultHasher::new();
    visual.data.hash(&mut hasher);
    let path = directory.join(format!("{:016x}.{extension}", hasher.finish()));
    if visual.data.len() > MAX_COVER_BYTES {
        return Err(io::Error::other("the cover is too large"));
    }
    fs::create_dir_all(directory)?;
    match fs::symlink_metadata(&path) {
        Ok(info) if info.is_file() => return Ok(path),
        Ok(_) => return Err(io::Error::other("invalid artwork cache entry")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut partial = tempfile::NamedTempFile::new_in(directory)?;
    partial.write_all(&visual.data)?;
    match partial.persist_noclobber(&path) {
        Ok(_) => {}
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists
            && fs::symlink_metadata(&path).is_ok_and(|info| info.is_file()) => {}
        Err(error) => return Err(error.error),
    }
    Ok(path)
}

/// a cover kept as a picture in the album's folder
fn folder_cover(path: &Path) -> Option<PathBuf> {
    let folder = path.parent()?;
    let entries = fs::read_dir(folder).ok()?;
    let mut found: Option<(usize, PathBuf)> = None;
    for entry in entries.take(20_000).flatten() {
        let candidate = entry.path();
        let (Some(stem), Some(extension)) = (
            candidate.file_stem().and_then(|stem| stem.to_str()),
            candidate
                .extension()
                .and_then(|extension| extension.to_str()),
        ) else {
            continue;
        };
        if !IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()) {
            continue;
        }
        let stem = stem.to_ascii_lowercase();
        // in the order of the list: a "cover" beats a "folder"
        if let Some(rank) = FOLDER_COVERS.iter().position(|name| stem == *name)
            && found.as_ref().is_none_or(|(best, _)| rank < *best)
            && fs::symlink_metadata(&candidate).is_ok_and(|info| {
                info.is_file() && info.len() <= MAX_COVER_BYTES as u64
            })
        {
            found = Some((rank, candidate));
        }
    }
    found.map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a second of silence as a 16-bit wav, with a LIST INFO chunk of tags
    fn tagged_wav(path: &Path) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for _ in 0..44_100 * 2 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();

        // hound writes no tags; a LIST INFO chunk goes in ahead of the data,
        // where readers look for it
        let info = |id: &[u8; 4], text: &str| {
            let mut bytes = id.to_vec();
            let mut value = text.as_bytes().to_vec();
            value.push(0);
            if value.len() % 2 == 1 {
                value.push(0);
            }
            bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
            bytes.extend(value);
            bytes
        };
        let mut list = b"INFO".to_vec();
        list.extend(info(b"INAM", "Smooth Operator"));
        list.extend(info(b"IART", "Sade"));
        list.extend(info(b"IPRD", "Diamond Life"));
        list.extend(info(b"ITRK", "4/9"));
        list.extend(info(b"IGNR", "Soul"));
        let mut chunk = b"LIST".to_vec();
        chunk.extend_from_slice(&(list.len() as u32).to_le_bytes());
        chunk.extend(list);

        let mut bytes = fs::read(path).unwrap();
        let data = bytes
            .windows(4)
            .position(|window| window == b"data")
            .unwrap();
        bytes.splice(data..data, chunk);
        let riff_size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_tagged_file_says_what_it_is_and_how_long_it_runs() {
        let directory = std::env::temp_dir().join(format!("swiftify-local-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("04 smooth.wav");
        tagged_wav(&path);

        let tags = read_tags(&path, None).unwrap();
        assert_eq!(tags.title.as_deref(), Some("Smooth Operator"));
        assert_eq!(tags.artist.as_deref(), Some("Sade"));
        assert_eq!(tags.album.as_deref(), Some("Diamond Life"));
        assert_eq!(tags.track_number, Some(4));
        assert_eq!(tags.genre.as_deref(), Some("Soul"));
        assert!(
            (990..=1010).contains(&tags.duration_ms),
            "{}",
            tags.duration_ms
        );
        assert_eq!(tags.artwork_path, None);

        // a cover beside it is found, and preferred by name
        fs::write(directory.join("folder.png"), b"png").unwrap();
        fs::write(directory.join("Cover.jpg"), b"jpg").unwrap();
        let tags = read_tags(&path, None).unwrap();
        assert!(tags.artwork_path.unwrap().ends_with("Cover.jpg"));

        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn edits_are_written_into_the_file_and_read_back() {
        let directory = std::env::temp_dir().join(format!("swiftify-edit-{}", std::process::id()));
        let artwork = directory.join("artwork");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("04 smooth.wav");
        tagged_wav(&path);
        let cover = [0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4, 5, 6, 7, 8];

        let edits = TagEdits {
            title: Some("Your Love Is King".to_owned()),
            artist: Some("  Sade  ".to_owned()),
            album_artist: Some("Sade".to_owned()),
            track_number: Some("2".to_owned()),
            disc_number: Some("1".to_owned()),
            // left out: the album stays as it was
            ..TagEdits::default()
        };
        write_tags(&path, &edits, Some(&cover)).unwrap();
        let tags = read_tags(&path, Some(&artwork)).unwrap();
        assert_eq!(tags.title.as_deref(), Some("Your Love Is King"));
        assert_eq!(tags.artist.as_deref(), Some("Sade"));
        assert_eq!(tags.album.as_deref(), Some("Diamond Life"));
        assert_eq!(tags.track_number, Some(2));
        assert!(
            (990..=1010).contains(&tags.duration_ms),
            "{}",
            tags.duration_ms
        );
        let kept = tags.artwork_path.expect("the cover reads back");
        assert_eq!(fs::read(kept).unwrap(), cover);
        // and nothing is left beside it
        let leftovers: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".swiftify-tags-")
            })
            .collect();
        assert!(leftovers.is_empty());

        // emptied, a field goes; the cover can go too
        let edits = TagEdits {
            genre: Some(String::new()),
            remove_artwork: true,
            ..TagEdits::default()
        };
        write_tags(&path, &edits, None).unwrap();
        let tags = read_tags(&path, Some(&artwork)).unwrap();
        assert_eq!(tags.genre, None);
        assert_eq!(tags.title.as_deref(), Some("Your Love Is King"));
        assert_eq!(tags.artwork_path, None);

        // a file that is not music is refused, and left alone
        let other = directory.join("notes.mp3");
        fs::write(&other, b"not music").unwrap();
        assert!(write_tags(&other, &TagEdits::default(), None).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"not music");

        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn track_numbers_come_in_several_spellings() {
        assert_eq!(leading_number("3"), Some(3));
        assert_eq!(leading_number("03/12"), Some(3));
        assert_eq!(leading_number(" 7 "), Some(7));
        assert_eq!(leading_number("side b"), None);
        assert_eq!(leading_number("0"), None);
    }

    #[test]
    fn durations_leave_out_encoder_delay_and_padding() {
        // Symphonia 0.5 counted an mp3's LAME delay and padding and Ogg
        // Vorbis's priming as music: 5041 and 5005 ms for five seconds.
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../native-audio/tests/audio");
        for file in ["sweep.mp3", "sweep.ogg", "sweep.flac"] {
            let tags = read_tags(&fixtures.join(file), None).unwrap();
            assert_eq!(tags.duration_ms, 1000, "{file}");
        }
    }

    #[test]
    fn a_file_that_is_not_music_is_refused() {
        let path =
            std::env::temp_dir().join(format!("swiftify-not-music-{}.mp3", std::process::id()));
        fs::write(&path, b"this is not an mp3").unwrap();
        assert!(read_tags(&path, None).is_err());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn replay_gain_follows_the_preferred_value_with_its_own_peak() {
        let tags = ReplayGainTags {
            track_gain: Some(-6.0),
            album_gain: Some(-3.0),
            track_peak: Some(0.5),
            album_peak: Some(0.9),
        };
        let db = |gain: f32| 20.0 * gain.log10();
        let track = ReplayGainPolicy::new(false, 0.0, 0.0);
        let album = ReplayGainPolicy::new(true, 0.0, 0.0);
        assert!((db(tags.gain(track)) + 6.0).abs() < 1e-3);
        assert!((db(tags.gain(album)) + 3.0).abs() < 1e-3);
        // the pre-amp adds to the tag, up to what the peak allows
        assert!((db(tags.gain(ReplayGainPolicy::new(false, 4.0, 0.0))) + 2.0).abs() < 1e-3);
        assert!((tags.gain(ReplayGainPolicy::new(true, 12.0, 0.0)) - 1.0 / 0.9).abs() < 1e-4);
        // a missing preferred value falls back to the other, with the peak that goes with it
        let track_only = ReplayGainTags { track_gain: Some(-6.0), track_peak: Some(0.5), ..Default::default() };
        assert!((db(track_only.gain(album)) + 6.0).abs() < 1e-3);
        // no tags: the untagged adjustment alone, kept within ±15 dB
        let none = ReplayGainTags::default();
        assert_eq!(none.gain(track), 1.0);
        assert!((db(none.gain(ReplayGainPolicy::new(false, 6.0, -5.0))) + 5.0).abs() < 1e-3);
        assert!((db(none.gain(ReplayGainPolicy::new(false, 0.0, -40.0))) + 15.0).abs() < 1e-3);
        assert_eq!(ReplayGainPolicy::new(false, f32::NAN, f32::INFINITY), ReplayGainPolicy::default());
    }

    #[test]
    fn replay_gain_values_are_parsed_with_or_without_db_suffix() {
        assert_eq!(parse_replay_gain_value("-6.5 dB"), Some(-6.5));
        assert_eq!(parse_replay_gain_value("+2.10 dB"), Some(2.1));
        assert_eq!(parse_replay_gain_value("0.988553"), Some(0.988553));
        assert_eq!(parse_replay_gain_value("not a gain"), None);
    }

    /// a song with `frame` as all of its ID3 tag
    fn song_with_frame(directory: &Path, id: &[u8; 4], frame: &[u8]) -> PathBuf {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../native-audio/tests/audio");
        let song = fs::read_dir(fixtures)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|extension| extension == "mp3"))
            .unwrap();
        let synchsafe = |size: usize| [21, 14, 7, 0].map(|shift| (size >> shift) as u8 & 0x7F);
        let mut bytes = b"ID3\x04\0\0".to_vec();
        bytes.extend(synchsafe(frame.len() + 10));
        bytes.extend(id);
        bytes.extend(synchsafe(frame.len()));
        bytes.extend([0, 0]);
        bytes.extend(frame);
        bytes.extend(fs::read(song).unwrap());
        let path = directory.join("song.mp3");
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn lyrics_kept_in_a_file_are_read() {
        let directory = tempfile::tempdir().unwrap();
        let plain = song_with_frame(directory.path(), b"USLT", b"\x03eng\0One line\r\nand another");
        assert_eq!(read_lyrics(&plain).as_deref(), Some("One line\nand another"));

        let timed = song_with_frame(directory.path(), b"USLT", b"\x03eng\0[00:01.00]One line\n[00:02.50]Two");
        assert!(is_timed(&read_lyrics(&timed).unwrap()));

        // lines, and then lines of words
        let mut frame = b"\x03eng\x02\x01\0".to_vec();
        for (text, at) in [("One line", 1_000_u32), ("Two", 62_500)] {
            frame.extend(text.as_bytes());
            frame.push(0);
            frame.extend(at.to_be_bytes());
        }
        let lines = song_with_frame(directory.path(), b"SYLT", &frame);
        assert_eq!(read_lyrics(&lines).as_deref(), Some("[00:01.000]One line\n[01:02.500]Two"));
        let mut frame = b"\x03eng\x02\x01\0".to_vec();
        for (text, at) in [("One ", 1_000_u32), ("line", 1_500), ("\nTwo", 2_000)] {
            frame.extend(text.as_bytes());
            frame.push(0);
            frame.extend(at.to_be_bytes());
        }
        let words = song_with_frame(directory.path(), b"SYLT", &frame);
        assert_eq!(
            read_lyrics(&words).as_deref(),
            Some("[00:01.000]<00:01.000>One <00:01.500>line\n[00:02.000]<00:02.000>Two")
        );

        let silent = directory.path().join("silent.wav");
        tagged_wav(&silent);
        assert_eq!(read_lyrics(&silent), None);
        assert_eq!(read_lyrics(Path::new("/nowhere.mp3")), None);
        assert!(!is_timed("[Chorus]\nSing\n[Verse 2: Someone]\nAgain"));
    }
}
