# Use Seek from Lidarr: design

Status: approved.

## Intent

The user runs Lidarr and `seekd` on the same Kubernetes cluster. Lidarr knows which albums are missing; Soulseek often has them. Lidarr should search Soulseek and download through `seekd` by itself, without a plugin or a helper program next to it.

## Goals

- Lidarr's automatic and interactive album searches return folders found on Soulseek.
- Lidarr grabs one, follows its progress, imports it, and cleans up.
- When a download fails or gets stuck, Lidarr hears it, blocklists that release and picks another.
- It works with a stock Lidarr 3.x, set up in its own settings screens.

## Non-goals

- Finding new releases by itself. Soulseek has no feed of new files, so Lidarr's RSS sync finds nothing here.
- Whole discographies as one release, or single tracks.
- Sonarr, Radarr, or other programs that speak the same APIs.
- A settings page in Seek's apps. It's set up where `seekd` is hosted.

## Must not happen

- Lidarr's key opens anything but these two APIs, or `seekd`'s access token is needed in Lidarr.
- `seekd` deletes a file that Lidarr's download didn't create.
- Lidarr searching for hundreds of missing albums gets the Soulseek account blocked for searching too fast.
- A folder with other music is passed off as the album asked for.

## Approaches

1. **Chosen by the user: `seekd` answers as a Newznab indexer and a SABnzbd download client.** Works with a stock Lidarr, and both APIs are old and stable.
2. `seekd` imitates slskd, for Lidarr's Slskd plugin. Fits Soulseek better, but needs the plugin, and `seekd` would follow slskd's API as it changes.
3. A Lidarr plugin of our own. The best fit, but a separate C# project.

Torznab with qBittorrent also works on a stock Lidarr, but means faking torrents and seeding for no gain.

## Design

### Turning it on

`SEEK_LIDARR_API_KEY` (`--lidarr-api-key`, and `_FILE` for a mounted secret) turns both APIs on; without it their paths answer 404. The key is separate from the access token because Lidarr puts it in URLs. It's compared in constant time and never logged. No database is needed. The Helm chart gets `lidarr.enabled` with an existing secret and key.

| | Path | In Lidarr |
|---|---|---|
| Indexer | `/lidarr/newznab/api` | Newznab, URL `http://HOST:PORT/lidarr/newznab`, API path `/api` |
| Download client | `/lidarr/sabnzbd/api` | SABnzbd, host, port, URL base `/lidarr/sabnzbd`, category `music` |

### Searching

- `t=caps` offers music search with `q,artist,album`, in categories 3000, 3010 (MP3) and 3040 (lossless), with `searchEngine="raw"` so names arrive unchanged. Lidarr uses music search only when `q` is listed too, and sends it empty. Plain text search is off: without a separate artist and album there's no safe title to give a result.
- `t=music` with an album runs one Soulseek search for artist and album, and collects answers for 15 seconds. "Various Artists" is left out of the search words.
- `t=music` without artist and album is Lidarr's connection test and RSS sync. It gets one fixed placeholder item that matches no artist, because the test fails on an empty answer. Grabbing it fails.
- An artist-only search returns nothing.
- Files are grouped by user and folder; `CD1`, `Disc 2` and the like count with the folder above them.
- Numbered discs have to be complete from the first on: `CD1` alone is half an album. Lidarr sends the year only when an album is named after its artist; then a folder from another year is refused.
- A folder is returned only when it's clearly the album. Its own name, without the artist, year, format, disc number and edition words such as "Deluxe" or "Remastered", has to equal the album title, so *Greatest Hits II* isn't offered for *Greatest Hits*. The words of the artist's name have to be in the path as well, or for Various Artists a word such as "VA" or "Soundtrack". An album named after its artist needs more than a folder with the artist's name, which often holds all their music. That also means every track matched the search, so the list of files is complete.
- It needs at least half as many tracks as the most common count among the folders found.
- Folders of users with a free upload slot are returned. Only if there are none, the ones with a queue are, at most the 10 shortest. Lidarr can't see queues, so it can't choose on them.
- The title is `ARTIST - ALBUM (YEAR) [QUALITY]`, with the names Lidarr asked for, the year when the folder's path has one, and quality from the files: `FLAC`, `FLAC 24bit`, `MP3 320`, `MP3 VBR V0` and so on, spelled the way Lidarr reads them. A folder of mixed quality gets the lowest.
- The publish date is made from the user and folder, always the same and long ago. Lidarr blocklists by title and exact date, so a date of "now" would let it grab the same failed folder again.
- At most 30 searches start in 220 seconds, counted over everyone who uses this `seekd`, since the server sees one account and is reported to block those that go much faster. Only Lidarr's searches wait: up to 60 seconds for room, then 429. Lidarr switches an indexer off for a while after a 429 and skips the albums it was searching for, so that's the last resort. A bulk search runs one album at a time and stays below the limit by itself.
- When `seekd` isn't logged in to Soulseek, a search is an error, not an empty answer, so Lidarr shows the indexer as failing.

### Downloading

The `.nzb` is a small valid file that carries the user, the title and the audio files the search found, with their sizes. Lidarr posts it to the SABnzbd side, which downloads exactly those files and remembers them as a job. Asking the user for the folder's contents instead isn't reliable: some clients leave out subfolders, and with them the discs.

Every job gets a folder of its own, `lidarr/TITLE JOB-ID` in the downloads folder, with a subfolder per disc. Lidarr deletes the whole folder it's given after importing, so it must never be one that also holds something the user downloaded. This needs a new engine command, a download with a folder to put it in; names are cleaned like all others, so it can't leave the downloads folder.

Jobs are kept in `lidarr.json` in the data folder, so they survive a restart like the download queue does.

A job's state follows from its transfers, the ones that write into its folder, and from the list of files it expects. It remembers which files finished, so "Clear finished" in Seek doesn't fail an album halfway.

| Transfers | Lidarr sees |
|---|---|
| Any waiting or running | Queued or downloading, with size left and time left |
| All files done | Completed, with the folder's path |
| A file failed for good, was removed in Seek before it finished, or is already being downloaded by hand | Failed, with the reason |
| Nothing received for 2 hours, not counting time logged out of Soulseek or with a file paused | Failed; what's left is cancelled |

Covers and log files aren't downloaded; Lidarr gets artwork elsewhere.

When Lidarr itself refuses to import an album, it stays in Lidarr's queue for the user to settle, as with any download client. Offering only clear matches keeps that rare.

- `mode=queue`, `history`, `version`, `get_config`, `fullstatus` and `addfile` answer what Lidarr reads from them. The version is a real SABnzbd one that Lidarr accepts. `get_config` names one category, `music`, and the downloads folder.
- Removing a job drops its transfers from Seek's list. With `del_files`, `seekd` also deletes the files the job wrote. Either way it removes the job's folder when it's empty.
- Downloads started from Lidarr show in Seek's apps like any other.

### On this cluster

Seek and Lidarr already mount the same NAS share, at `/downloads` and `/mnt/content/downloads`. No volume changes are needed, only a remote path mapping in Lidarr: host `seek.seek.svc.cluster.local`, remote `/downloads/`, local `/mnt/content/downloads/`. Lidarr talks to Seek inside the cluster, so the key never crosses the internet.

Checked against Lidarr 3.1.6 in a container: both Test buttons, a search, a refused download that was blocklisted and replaced, an import and the clean-up.

Changes in the `flux` repository: the key in the encrypted `seek-auth` secret, and `lidarr.enabled` in the release. Adding the indexer, download client and path mapping in Lidarr is done by hand.

Lidarr's Usenet retention has to stay at 0, its default, or it rejects the made-up dates as too old.

The public hostname serves these paths too, behind the same key.

## Tests

- Search: grouping, disc folders, similar and self-titled albums, quality names, stable dates, the search limit, and the placeholder.
- Jobs: each row of the table, a restart halfway, and removal that leaves other files alone.
- End to end: a real `seekd` against the fake server and a fake peer, driven with the requests Lidarr sends (taken from its source): test, search, fetch, add, poll, remove.
- By hand: a real Lidarr in a container against that `seekd`, through its own Test buttons, a search and an import. Then one album on the cluster.

## Documentation

`docs/hosting.md` gets a section on setting up Lidarr, with the path mapping. `docs/architecture.md` describes the two APIs and the jobs.

## The builder's calls

Marked here so they can be changed: only clear matches, 15 seconds per search, free slots first, a folder per job, 2 hours before a silent download fails, 30 searches in 220 seconds, one category named `music`, and jobs in a file rather than the database.
