//! Turns search results into releases Lidarr can choose from: one per user
//! and album folder, and only folders that are clearly the album asked for.
//! Lidarr can't check that itself, since every title carries the names it
//! asked for, and an album it refuses to import later stays stuck in its
//! queue.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use slsk_core::api::{RemoteFile, SearchResult};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::quality;

/// The most releases one search returns, which is one page to Lidarr.
const MAX_RELEASES: usize = 100;
/// How many busy users are offered when nobody has a free upload slot.
const MAX_QUEUED: usize = 10;

const VARIOUS_ARTISTS: &str = "various artists";

/// 2010-01-01. Lidarr prefers newer releases, but anything this old counts
/// as equally old.
pub const FIRST_PUBLISHED: Duration = Duration::from_hours(14_610 * 24);
const PUBLISHED_WITHIN_SECS: u64 = 365 * 24 * 3600;

/// Words that say which edition or format a folder holds, not which album.
/// "Bonus" and "remasters" aren't among them: a folder of only bonus tracks
/// or a compilation of remasters is something else.
const EDITION_WORDS: &[&str] = &[
    "aac",
    "alac",
    "anniversary",
    "ape",
    "bit",
    "cbr",
    "cd",
    "cdrip",
    "deluxe",
    "digital",
    "edition",
    "eu",
    "expanded",
    "explicit",
    "flac",
    "hi",
    "hires",
    "import",
    "japan",
    "japanese",
    "kbps",
    "khz",
    "limited",
    "lossless",
    "lp",
    "m4a",
    "mp3",
    "ogg",
    "opus",
    "original",
    "reissue",
    "remaster",
    "remastered",
    "res",
    "rip",
    "special",
    "uk",
    "usa",
    "v0",
    "v2",
    "vbr",
    "vinyl",
    "vinylrip",
    "vorbis",
    "wav",
    "web",
];
const NUMBER_SUFFIXES: &[&str] = &[
    "bit", "khz", "kbps", "k", "cd", "lp", "st", "nd", "rd", "th",
];
const BITRATES: &[&str] = &["128", "160", "192", "224", "256", "320"];
const BIT_DEPTHS: &[&str] = &["16", "24", "32"];
const SAMPLE_RATES: &[&str] = &["44", "48", "88", "96", "176", "192"];
const CODECS: &[&str] = &["aac", "cbr", "flac", "mp3", "ogg", "opus", "vbr"];
const UNITS: &[&str] = &["bit", "kbps", "khz"];

/// What a compilation's path says, since it has no artist to go by.
const COMPILATION_WORDS: &[&str] = &[
    "compilation",
    "compilations",
    "ost",
    "soundtrack",
    "soundtracks",
    "va",
    "various",
];

/// The album Lidarr asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub artist: String,
    pub album: String,
    /// Lidarr sends it only for an album named after its artist.
    pub year: Option<u16>,
}

impl Wanted {
    fn by_various_artists(&self) -> bool {
        self.artist.trim().eq_ignore_ascii_case(VARIOUS_ARTISTS)
    }

    /// What to search Soulseek for, or `None` when the album's title has no
    /// letters or digits to search for.
    pub fn query(&self) -> Option<String> {
        if words(&self.album).is_empty() {
            return None;
        }
        let artist = if self.by_various_artists() {
            ""
        } else {
            &self.artist
        };
        let mut seen = HashSet::new();
        let query: Vec<&str> = artist
            .split(|c: char| !c.is_alphanumeric())
            .chain(self.album.split(|c: char| !c.is_alphanumeric()))
            .filter(|word| !word.is_empty())
            .filter(|word| seen.insert(word.to_lowercase()))
            .collect();
        let telling: Vec<&str> = query
            .iter()
            .copied()
            .filter(|word| !is_filler(&word.to_lowercase()))
            .collect();
        Some(if telling.is_empty() { query } else { telling }.join(" "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The same for the same user, folder and title, whenever it's found.
    pub id: String,
    pub title: String,
    pub username: String,
    pub size: u64,
    /// Made up, but always the same: Lidarr recognises a release that failed
    /// before by its title and this date.
    pub published: SystemTime,
    pub category: u16,
    pub files: Vec<ReleaseFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFile {
    pub file: RemoteFile,
    pub disc: Option<u32>,
}

/// A user's folder with the audio files the search found in it. Discs count
/// with the album's folder.
struct Folder {
    username: String,
    path: String,
    slot_free: bool,
    queue_length: u32,
    avg_speed: u32,
    files: Vec<ReleaseFile>,
}

pub fn releases(wanted: &Wanted, results: Vec<SearchResult>) -> Vec<Release> {
    let mut found: Vec<(Folder, Option<u16>)> = folders(results)
        .into_iter()
        .filter(|folder| has_every_disc(&folder.files))
        .filter_map(|folder| {
            let year = matches(wanted, &folder)?;
            Some((folder, year))
        })
        .collect();
    let usual = usual_track_count(found.iter().map(|(folder, _)| folder.files.len()));
    found.retain(|(folder, _)| folder.files.len() * 2 >= usual);

    if found.iter().any(|(folder, _)| folder.slot_free) {
        found.retain(|(folder, _)| folder.slot_free);
        found.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.avg_speed));
        found.truncate(MAX_RELEASES);
    } else {
        found.sort_by_key(|(folder, _)| folder.queue_length);
        found.truncate(MAX_QUEUED);
    }
    found
        .into_iter()
        .filter_map(|(folder, year)| release(wanted, folder, year))
        .collect()
}

/// The engine stops passing results on at `limit`, wherever that is in a
/// user's answer, so that user's folders may lack tracks.
pub fn drop_cut_short(mut results: Vec<SearchResult>, limit: usize) -> Vec<SearchResult> {
    if results.len() >= limit
        && let Some(last) = results.last().map(|result| result.username.clone())
    {
        results.retain(|result| result.username != last);
    }
    results
}

fn release(wanted: &Wanted, folder: Folder, year: Option<u16>) -> Option<Release> {
    let quality = quality::lowest(folder.files.iter().map(|file| &file.file))?;
    let year = year.map_or_else(String::new, |year| format!(" ({year})"));
    let title = format!(
        "{} - {}{year} [{}]",
        wanted.artist.trim(),
        wanted.album.trim(),
        quality.label
    );
    let hash = stable_hash(&[&folder.username, &folder.path, &title]);
    Some(Release {
        id: format!("{hash:016x}"),
        title,
        username: folder.username,
        size: folder.files.iter().map(|file| file.file.size).sum(),
        published: UNIX_EPOCH + FIRST_PUBLISHED + Duration::from_secs(hash % PUBLISHED_WITHIN_SECS),
        category: quality.category,
        files: folder.files,
    })
}

/// FNV-1a. The standard hasher may change between Rust releases, which would
/// change the dates Lidarr's blocklist goes by.
fn stable_hash(parts: &[&str]) -> u64 {
    parts
        .iter()
        .flat_map(|part| part.bytes().chain([0]))
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

fn folders(results: Vec<SearchResult>) -> Vec<Folder> {
    let mut folders: BTreeMap<(String, String), Folder> = BTreeMap::new();
    let mut seen = HashSet::new();
    for result in results {
        if quality::of(&result.file).is_none()
            || !seen.insert((result.username.clone(), result.file.path.clone()))
        {
            continue;
        }
        let (path, disc) = album_folder(result.file.folder());
        folders
            .entry((result.username.clone(), path.clone()))
            .or_insert_with(|| Folder {
                username: result.username,
                path,
                slot_free: result.slot_free,
                queue_length: result.queue_length,
                avg_speed: result.avg_speed,
                files: Vec::new(),
            })
            .files
            .push(ReleaseFile {
                file: result.file,
                disc,
            });
    }
    let mut folders: Vec<Folder> = folders.into_values().collect();
    for folder in &mut folders {
        folder
            .files
            .sort_by(|a, b| (a.disc, &a.file.path).cmp(&(b.disc, &b.file.path)));
    }
    folders
}

/// The folder that holds the whole album, and which disc `folder` is:
/// `Album\CD1` and `Album (CD1)` are both disc 1 of `Album`.
fn album_folder(folder: &str) -> (String, Option<u32>) {
    let (parent, name) = folder.rsplit_once('\\').unwrap_or(("", folder));
    if !parent.is_empty()
        && let Some(disc) = leading_disc(name)
    {
        return (parent.to_owned(), Some(disc));
    }
    if let Some((album, disc)) = labelled_disc(name) {
        let path = if parent.is_empty() {
            album
        } else {
            format!("{parent}\\{album}")
        };
        return (path, Some(disc));
    }
    (folder.to_owned(), None)
}

const DISC_WORDS: &[&str] = &["cd", "disc", "disk"];

/// `CD1`, `Disc 2`, `CD 02 - Live`.
fn leading_disc(name: &str) -> Option<u32> {
    let words = words(name);
    let first = words.first()?;
    let digits = DISC_WORDS
        .iter()
        .find_map(|disc| first.strip_prefix(disc))?;
    disc_number(if digits.is_empty() {
        words.get(1)?
    } else {
        digits
    })
}

/// `Album CD1`, `Album (Disc 2) [FLAC]`, with the name without the disc.
fn labelled_disc(name: &str) -> Option<(String, u32)> {
    let lowercase = name.to_ascii_lowercase();
    DISC_WORDS
        .iter()
        .flat_map(|word| lowercase.match_indices(word))
        .find_map(|(at, word)| {
            let before = &name[..at];
            if before.ends_with(char::is_alphanumeric) {
                return None;
            }
            let rest = name[at + word.len()..].trim_start_matches([' ', '.', '_', '-', '#']);
            let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            if after.starts_with(char::is_alphanumeric) {
                return None;
            }
            let disc = disc_number(&rest[..rest.len() - after.len()])?;
            let before = before.trim_end_matches([' ', '-', '_', '(', '[', '{', ',', '.']);
            let after = after.trim_start_matches([' ', '-', '_', ')', ']', '}', ',', '.']);
            let album = format!("{before} {after}").trim().to_owned();
            (!before.is_empty()).then_some((album, disc))
        })
}

fn disc_number(digits: &str) -> Option<u32> {
    if digits.len() > 2 {
        return None;
    }
    digits.parse().ok().filter(|&number| number > 0)
}

/// Numbered discs run from 1 without a gap. One numbered disc on its own is
/// part of an album, unless the first disc is the folder itself.
fn has_every_disc(files: &[ReleaseFile]) -> bool {
    let mut discs: BTreeSet<u32> = files.iter().filter_map(|file| file.disc).collect();
    if discs.is_empty() {
        return true;
    }
    if files.iter().any(|file| file.disc.is_none()) {
        discs.insert(1);
    }
    discs.len() > 1
        && discs
            .iter()
            .zip(1..)
            .all(|(&disc, expected)| disc == expected)
}

/// The most common number of tracks; the higher one when tied.
fn usual_track_count(counts: impl Iterator<Item = usize>) -> usize {
    let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
    for count in counts {
        *seen.entry(count).or_default() += 1;
    }
    seen.into_iter()
        .max_by_key(|&(count, times)| (times, count))
        .map_or(0, |(count, _)| count)
}

/// Whether `folder` is clearly the album, with the year in its name if it
/// has one.
#[allow(clippy::option_option)]
fn matches(wanted: &Wanted, folder: &Folder) -> Option<Option<u16>> {
    let various = wanted.by_various_artists();
    let artist = words(&wanted.artist);
    let album = words(&wanted.album);
    if artist.is_empty() || album.is_empty() {
        return None;
    }
    let by_artist = |file: &ReleaseFile| {
        let path: HashSet<String> = every_word(&file.file.path).into_iter().collect();
        if various {
            COMPILATION_WORDS.iter().any(|word| path.contains(*word))
        } else {
            artist.iter().all(|word| path.contains(word))
        }
    };
    if !folder.files.iter().all(by_artist) {
        return None;
    }
    let (parents, name) = folder.path.rsplit_once('\\').unwrap_or(("", &folder.path));
    if has_year_range(name) && !has_year_range(&wanted.album) {
        return None;
    }
    let name = words(name);
    let last_parent = words(parents.rsplit('\\').next().unwrap_or_default());
    (0..=name.len().checked_sub(album.len())?)
        .filter(|&at| name[at..at + album.len()] == album[..])
        .find_map(|at| {
            let before = &name[..at];
            let after = &name[at + album.len()..];
            let is_the_artist = |word: &String| artist.contains(word) || (various && word == "va");
            let says_nothing_else = [before, after].iter().all(|rest| {
                (0..rest.len())
                    .all(|at| is_the_artist(&rest[at]) || describes_the_edition(rest, at))
            });
            if !says_nothing_else {
                return None;
            }
            let rest = || before.iter().chain(after);
            let years: Vec<u16> = rest()
                .filter(|word| !is_the_artist(word))
                .filter_map(|word| year(word))
                .collect();
            let another_year = wanted.year.is_some_and(|wanted| {
                !years.is_empty() && years.iter().all(|year| year.abs_diff(wanted) > 1)
            });
            // `Music\Weezer` is where someone keeps everything by Weezer.
            let may_be_all_their_music = album == artist
                && years.is_empty()
                && !rest().any(is_the_artist)
                && !artist.iter().all(|word| last_parent.contains(word));
            (!another_year && !may_be_all_their_music).then(|| years.first().copied())
        })
}

/// Whether the word at `at` only says which edition or format it is. A
/// number counts only when what's next to it shows it isn't a volume, as in
/// `Chicago 16`.
fn describes_the_edition(words: &[String], at: usize) -> bool {
    let word = words[at].as_str();
    let is_one_of = |at: Option<usize>, list: &[&str]| {
        at.and_then(|at| words.get(at))
            .is_some_and(|word| list.contains(&word.as_str()))
    };
    let previous = at.checked_sub(1);
    let next = Some(at + 1);
    if year(word).is_some() || EDITION_WORDS.contains(&word) || BITRATES.contains(&word) {
        return true;
    }
    if BIT_DEPTHS.contains(&word) || SAMPLE_RATES.contains(&word) {
        return is_one_of(next, UNITS)
            || is_one_of(previous, CODECS)
            || (BIT_DEPTHS.contains(&word) && is_one_of(next, SAMPLE_RATES))
            || (SAMPLE_RATES.contains(&word)
                && (is_one_of(previous, BIT_DEPTHS)
                    || is_one_of(next, &["1", "2", "4", "1khz", "2khz", "4khz"])));
    }
    // The end of a sample rate such as 44.1 kHz.
    if matches!(word, "1" | "2" | "4") {
        return is_one_of(previous, &["44", "88", "176"]);
    }
    NUMBER_SUFFIXES.iter().any(|suffix| {
        word.strip_suffix(suffix).is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
    })
}

/// `1967-1970`: a compilation of those years. `(1997) [2016 Remaster]` isn't
/// one.
fn has_year_range(name: &str) -> bool {
    let mut numbers = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .filter(|word| year(word).is_some())
        .map(|word| {
            let start = word.as_ptr() as usize - name.as_ptr() as usize;
            (start, start + word.len())
        });
    let Some((_, mut end)) = numbers.next() else {
        return false;
    };
    numbers.any(|(start, next_end)| {
        let between = &name[end..start];
        end = next_end;
        between
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '~' | '_'))
    })
}

fn year(word: &str) -> Option<u16> {
    (word.len() == 4)
        .then(|| word.parse().ok())
        .flatten()
        .filter(|year| (1900..2100).contains(year))
}

/// People leave these out or write them differently.
fn is_filler(word: &str) -> bool {
    matches!(word, "the" | "and")
}

/// Lowercase words without accents, apostrophes and filler, so names compare
/// equal however they're written.
fn words(text: &str) -> Vec<String> {
    let all = every_word(text);
    if all.iter().all(|word| is_filler(word)) {
        return all;
    }
    all.into_iter().filter(|word| !is_filler(word)).collect()
}

fn every_word(text: &str) -> Vec<String> {
    let plain: String = text
        .nfkd()
        .filter(|c| !is_combining_mark(*c) && !matches!(c, '\'' | '’' | '‘' | '`' | '´'))
        .flat_map(char::to_lowercase)
        .collect();
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use slsk_core::api::FileAttributes;

    use super::*;

    fn wanted(artist: &str, album: &str) -> Wanted {
        Wanted {
            artist: artist.into(),
            album: album.into(),
            year: None,
        }
    }

    fn result(username: &str, path: &str) -> SearchResult {
        SearchResult {
            username: username.into(),
            file: RemoteFile {
                path: path.into(),
                size: 100,
                attributes: FileAttributes::default(),
            },
            slot_free: true,
            avg_speed: 1000,
            queue_length: 0,
        }
    }

    fn album(username: &str, folder: &str, tracks: usize) -> Vec<SearchResult> {
        (1..=tracks)
            .map(|track| result(username, &format!("{folder}\\{track:02} Song.flac")))
            .collect()
    }

    fn found(wanted: &Wanted, folders: &[&str]) -> Vec<Release> {
        releases(
            wanted,
            folders
                .iter()
                .flat_map(|folder| album("bob", folder, 10))
                .collect(),
        )
    }

    #[test]
    fn folders_that_are_the_album_are_offered() {
        let okc = wanted("Radiohead", "OK Computer");
        for folder in [
            "Music\\Radiohead\\OK Computer",
            "Radiohead - OK Computer (1997) [FLAC]",
            "Music\\Radiohead\\1997 - OK Computer",
            "Music\\Radiohead\\OK Computer (Deluxe Edition)",
            "Music\\Radiohead\\OK.Computer.1997.24bit-44.1kHz",
            "Music\\Radiohead\\(1997) Ok Computer [2016 Remaster] [24-96]",
            "Music\\Radiohead\\[1997] OK Computer 20th Anniversary Edition",
            "Music\\Radiohead\\OK Computer (1997) [2016 Remaster] [320]",
            "Music\\Radiohead\\OK Computer [FLAC 16-44.1]",
        ] {
            assert_eq!(found(&okc, &[folder]).len(), 1, "{folder}");
        }
    }

    #[test]
    fn folders_that_might_be_something_else_are_left_out() {
        for (artist, album, folder) in [
            ("Queen", "Greatest Hits", "Queen\\Greatest Hits II"),
            ("Queen", "Greatest Hits", "Queen\\Greatest Hits 2"),
            ("Weezer", "Weezer", "Weezer\\2005 - Make Believe"),
            ("Weezer", "Weezer", "Weezer - Pinkerton"),
            ("Queen", "Greatest Hits", "ABBA\\Greatest Hits"),
            (
                "Radiohead",
                "OK Computer",
                "Radiohead\\OK Computer Tour Live",
            ),
            (
                "Taylor Swift",
                "1989",
                "Taylor Swift\\1989 (Taylor's Version)",
            ),
            ("Taylor Swift", "1989", "Taylor Swift\\Red"),
            ("Peter Gabriel", "Peter Gabriel", "Peter Gabriel - Us"),
            ("The Beatles", "The Beatles", "The Beatles - 1967-1970"),
            ("Led Zeppelin", "Led Zeppelin", "Led Zeppelin - Remasters"),
            ("Chicago", "Chicago", "Chicago\\Chicago 16"),
            ("Chicago", "Chicago", "Chicago\\Chicago 16 [FLAC]"),
            (
                "Radiohead",
                "OK Computer",
                "Radiohead\\OK Computer (Bonus CD)",
            ),
            (
                "Radiohead",
                "OK Computer",
                "Radiohead\\OK Computer - Bonus Tracks",
            ),
            (
                "Black Sabbath",
                "Greatest Hits",
                "Black Sabbath\\Greatest Hits 1970-1978",
            ),
            ("Weezer", "Weezer", "Music\\Weezer"),
            ("Weezer", "Weezer", "Music\\Weezer [FLAC]"),
            ("Various Artists", "Greatest Hits", "Queen\\Greatest Hits"),
            ("Various Artists", "Now 42", "VA\\Now 42 44"),
        ] {
            let releases = found(&wanted(artist, album), &[folder]);
            assert!(releases.is_empty(), "{folder}: {releases:?}");
        }
    }

    #[test]
    fn spelling_differences_do_not_matter() {
        for (artist, album, folder) in [
            ("Sigur Rós", "Ágætis byrjun", "Sigur Ros\\Ágætis Byrjun"),
            (
                "Simon & Garfunkel",
                "Bookends",
                "Simon and Garfunkel\\Bookends",
            ),
            ("The Beatles", "Abbey Road", "Beatles\\Abbey Road"),
            ("The The", "Soul Mining", "The The - Soul Mining"),
            (
                "The Beatles",
                "1967-1970",
                "The Beatles\\1967 - 1970 (1973)",
            ),
            ("Guns N’ Roses", "Don't Cry", "Guns N' Roses\\Dont Cry"),
        ] {
            assert_eq!(
                found(&wanted(artist, album), &[folder]).len(),
                1,
                "{folder}"
            );
        }
    }

    #[test]
    fn an_album_named_after_its_artist_needs_the_right_year() {
        let mut blue = wanted("Weezer", "Weezer");
        blue.year = Some(1994);
        assert_eq!(found(&blue, &["Weezer\\Weezer (1994)"]).len(), 1);
        assert_eq!(found(&blue, &["Weezer\\Weezer"]).len(), 1);
        assert_eq!(found(&blue, &["Weezer\\Weezer (2001)"]), []);

        let mut the_1975 = wanted("The 1975", "The 1975");
        the_1975.year = Some(2013);
        for (folder, title) in [
            ("The 1975 - The 1975 [FLAC]", "The 1975 - The 1975 [FLAC]"),
            (
                "The 1975 - The 1975 (2013)",
                "The 1975 - The 1975 (2013) [FLAC]",
            ),
        ] {
            assert_eq!(found(&the_1975, &[folder])[0].title, title);
        }
    }

    #[test]
    fn discs_are_one_album_and_half_an_album_is_none() {
        let wall = wanted("Pink Floyd", "The Wall");
        for discs in [
            ["Pink Floyd\\The Wall\\CD1", "Pink Floyd\\The Wall\\CD2"],
            [
                "Pink Floyd\\The Wall\\Disc 1",
                "Pink Floyd\\The Wall\\Disc 2 - Side",
            ],
            ["Pink Floyd\\The Wall (CD1)", "Pink Floyd\\The Wall (CD2)"],
            [
                "Pink Floyd\\The Wall [1979] Disc 01",
                "Pink Floyd\\The Wall [1979] Disc 02",
            ],
            ["Pink Floyd\\The Wall", "Pink Floyd\\The Wall\\CD2"],
            [
                "Pink Floyd\\The Wall (CD1) [FLAC]",
                "Pink Floyd\\The Wall (CD2) [FLAC]",
            ],
            [
                "Pink Floyd\\The Wall Disc 1 (1979)",
                "Pink Floyd\\The Wall Disc 2 (1979)",
            ],
        ] {
            let releases = found(&wall, &discs);
            assert_eq!(releases.len(), 1, "{discs:?}");
            assert_eq!(releases[0].files.len(), 20, "{discs:?}");
            assert_eq!(releases[0].files.last().unwrap().disc, Some(2), "{discs:?}");
        }
        for discs in [
            &["Pink Floyd\\The Wall\\CD1"][..],
            &["Pink Floyd\\The Wall CD2"],
            &["Pink Floyd\\The Wall\\CD1", "Pink Floyd\\The Wall\\CD3"],
        ] {
            assert!(found(&wall, discs).is_empty(), "{discs:?}");
        }
    }

    #[test]
    fn folders_with_far_fewer_tracks_than_usual_are_left_out() {
        let mut results = album("bob", "Air\\Moon Safari", 10);
        results.extend(album("erin", "Air\\Moon Safari", 10));
        results.extend(album("dave", "Air\\Moon Safari", 5));
        results.extend(album("carol", "Air\\Moon Safari", 4));
        let users: BTreeSet<String> = releases(&wanted("Air", "Moon Safari"), results)
            .into_iter()
            .map(|release| release.username)
            .collect();
        assert_eq!(users, ["bob", "dave", "erin"].map(String::from).into());
    }

    #[test]
    fn busy_users_are_offered_only_when_nobody_is_free() {
        let air = wanted("Air", "Moon Safari");
        let mut busy: Vec<SearchResult> = (0..15)
            .map(|number| {
                let mut result = result(&format!("user{number}"), "Air\\Moon Safari\\1.flac");
                result.slot_free = false;
                result.queue_length = 100 - number;
                result
            })
            .collect();
        let offered = releases(&air, busy.clone());
        assert_eq!(offered.len(), 10);
        assert_eq!(offered[0].username, "user14");
        busy.push(result("free", "Air\\Moon Safari\\1.flac"));
        let offered = releases(&air, busy);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].username, "free");
    }

    #[test]
    fn a_release_looks_the_same_every_time_and_differs_between_users() {
        let air = wanted("Air", "Moon Safari");
        let folder = "Air\\1998 - Moon Safari";
        let first = found(&air, &[folder]).remove(0);
        assert_eq!(first, found(&air, &[folder]).remove(0));
        assert_eq!(first.title, "Air - Moon Safari (1998) [FLAC]");
        assert_eq!(first.size, 1000);
        assert_eq!(first.category, 3040);
        let other = releases(&air, album("erin", folder, 10)).remove(0);
        assert_eq!(other.title, first.title);
        assert_ne!(other.id, first.id);
        assert_ne!(other.published, first.published);
        assert_eq!(stable_hash(&["a"]), 0x089b_e207_b544_f1e4);
    }

    #[test]
    fn a_user_whose_results_were_cut_short_is_left_out() {
        let mut results = album("bob", "Air\\Moon Safari", 10);
        results.extend(album("erin", "Air\\Moon Safari", 6));
        let kept = drop_cut_short(results.clone(), 16);
        assert!(kept.iter().all(|result| result.username == "bob"));
        assert_eq!(kept.len(), 10);
        assert_eq!(drop_cut_short(results.clone(), 17), results);
    }

    #[test]
    fn covers_and_duplicate_results_are_ignored() {
        let mut results = album("bob", "Air\\Moon Safari", 10);
        results.extend(album("bob", "Air\\Moon Safari", 10));
        results.push(result("bob", "Air\\Moon Safari\\cover.jpg"));
        let releases = releases(&wanted("Air", "Moon Safari"), results);
        assert_eq!(releases[0].files.len(), 10);
    }

    #[test]
    fn the_query_holds_each_telling_word_once() {
        let query = |artist, album| wanted(artist, album).query();
        assert_eq!(
            query("AC/DC", "Back in Black").unwrap(),
            "AC DC Back in Black"
        );
        assert_eq!(query("Weezer", "Weezer").unwrap(), "Weezer");
        assert_eq!(
            query("The Beatles", "Let It Be").unwrap(),
            "Beatles Let It Be"
        );
        assert_eq!(query("Various Artists", "Now 42").unwrap(), "Now 42");
        assert_eq!(query("The The", "The").unwrap(), "The");
        assert_eq!(query("Sigur Rós", "( )"), None);
    }

    #[test]
    fn compilations_need_no_artist() {
        let now = wanted("Various Artists", "Now 42");
        assert_eq!(found(&now, &["Music\\VA - Now 42 (1999)"]).len(), 1);
    }
}
