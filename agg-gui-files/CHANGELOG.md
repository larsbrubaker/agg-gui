# Changelog

All notable changes to `agg-gui-files` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [0.0.10] - 2026-12-26

### Fixed

- A `DiskFolder` shows a file as its header only when its whole name is `index.md`, in any case. A
  file whose name merely ended so (`x-index.md`) counted too, and `Index.md` did not.
- Two items with one name trashed at the same moment into a trash directory set with
  `set_trash_directory` could both pick the same free name, and the second move replaced the
  first item (a folder failed instead); two restores to one path at once could likewise overwrite
  each other, or an item the user had just made there. A trash into the directory and a restore
  now claim the name first (an empty file or folder, made only if nothing is there): a trash takes
  the next free numbered name, and a restore whose path is taken fails and leaves the item in the
  trash. Where a folder can't be renamed onto its empty placeholder (Windows on a FAT or exFAT
  volume), the placeholder is given up and the folder renamed onto the name; should something take
  the name in that instant, the trash tries the next name and a restore fails, never replacing
  what took it.

## [0.0.9]

### Added

- `ListingFailure::Unavailable`: the folder is not available and asking again gives the same
  answer (a server saying it is gone or not open to this user, a system folder never read).
  `Other` now means a failure that listing again may get past (no answer, a server error, an
  unreadable answer).

### Fixed

- A `DiskFolder` whose listing is only a message now says its listing failed
  (`last_load_failed`, `listing_failure`): a missing folder, or one that could not be read, is
  `Other` (a drive reconnected, the folder put back or a permission granted lists it when asked
  again, so agg-gui-file-browser offers Try Again); a restricted Windows system folder is
  `Unavailable` (it is never read, whatever the user does). A good listing clears it. The folder
  tree, which treats a failed listing as unknown rather than empty, now does so for these
  folders too.

### Changed

- **Breaking:** `ListingFailure` has a new variant. An app that matches it exhaustively adds an
  arm, and a folder that knows its listing was refused for good answers `Unavailable` rather
  than `Other` (agg-gui-file-browser offers Try Again only for `Other`).

## [0.0.8]

### Added

- `disk::PollingWatch`, the desktop monitor's watch as a type of its own: `has_first_listing`
  and `wait_for_first_listing` say when its baseline listing has been taken (a change made
  before it is part of the baseline and is not reported), and `PollingWatch::start` polls any
  listing function the same way. `PollingDirectoryMonitor::watch_directory` answers it for a
  directory; `DirectoryMonitor::watch` boxes the same watch.

### Changed

- `PollingDirectoryMonitor::watch` returns at once without reading the disk: the first listing
  is taken on the watch's own thread, so asking to watch a folder on a network share that is
  away no longer holds up the calling thread (the UI) for the share's timeout.
- A directory that cannot be read when the watch starts (missing, or on a share that is away)
  is watched all the same: `watch` answers `Some` (it was `None`), and the watch reports once
  the directory can be read. `None` now means only that nothing can be watched (the browser, or
  no thread for the watch), so a caller that retried a `None` watch can drop its retry. A
  directory readable from the start still does not report its first listing.
- `disk::DiskFolder::activate` no longer checks on the calling thread that its folder exists
  (a disk read that a network share that is away holds for its timeout): it asks the registered
  monitor for a watch whatever the folder's state, so a folder that is away when it is shown
  relists once it comes back.
- Being unreadable is a state of the listing of its own: a watched directory going away reports
  even when it was empty (an empty one went unreported before), and reports again when it comes
  back.
- On Windows, the trash's calls (`SHFileOperationW`, `GetLongPathNameW` and
  `SHQueryRecycleBinW`) go through the new `agg-os` crate, which the `disk` feature now depends
  on there, in place of `windows-sys` directly; the crate has no unsafe code left and its manifest
  forbids it. No change in behavior.

### Fixed

- A watch dropped while one of its listings is running (a slow share) no longer reports what
  that listing finds: the watch's thread checks again after each listing that it is still
  wanted.
- Moving an item to a trash directory set with `set_trash_directory`, and restoring it, works
  when that directory is on another volume than the item: where the rename reports a
  cross-device move, the item is copied and the original removed, and a copy that fails leaves
  the original in place. Before, both failed (a test's trash under the system temp folder and
  its files on another drive, as on GitHub's Windows runners).
- A folder holding a symbolic link or a special file (a named pipe, a socket, a device) is not
  moved across volumes: the move fails and the item stays where it is.

## [0.0.7] - 2026-11-07

### Added

- `Item::into_container_link`: a shared item as the shared `FolderLink` it is, so a list holding
  a folder row only as an item (a search's results) can treat it as a folder row everywhere.
  Defaults to `None`; every `FolderLink` in this crate answers `Some(self)`, and an app's own
  `FolderLink` types should too (as they should `as_container_link`), or a search leaves them
  out of its results.

### Fixed

- A search finds folders by their names, not only items: a folder whose name holds every term
  of the query ("Card Holder" for "card") is a result, its folder row (its `FolderLink`, which
  opens the folder), found below the search root as deep as the walk goes, and reported before
  the items of the folder that lists it (once per path that reaches it, as items are). A folder
  on disk searching itself reports a matching sub-folder as a `disk::DiskFolderLink`, skipping
  the folders its walk skips (hidden, `$` and links), and, with the `zip` feature, a matching
  zip file as the `zip_folder::ZipFolderLink` its listing shows (it was never reported before).
  A sectioned folder's sections are still searched, never results, at the root or below. A
  folder row that does not answer `as_container_link` and `into_container_link` is never
  reported, so no folder shows as a file. A consumer that treats every search result as a file
  now sees folder rows among them; `Item::as_container_link` tells them apart.

## [0.0.6] - 2026-11-04

### Added

- `SearchResultsFolder::load_wait_timer_threads`: how many timer threads bounding this search's
  waits for a late listing are running. Other searches in the process do not move it, so a test
  can watch one search's timer start and end while other tests run beside it; the process-wide
  `live_load_wait_timer_threads` is unchanged.

## [0.0.5] - 2026-11-03

### Added

- `disk::disk_key_within`: whether a folder on disk, by its location key, is another or inside
  it, compared part by part (a name that only starts the same, "Designs2" beside "Designs", is
  beside it; a drive letter in either case names one drive), for an app's Move rules.
- `disk::disk_key_path`: the path a disk location key names.

### Changed

- A folder on disk's location key (`disk_location_key`, and the archive half of
  `zip_location_key`) is the crate's own text: the path's parts each followed by "/", names
  escaped ("%25", "%2F", "%00", "%XX" for bytes that are not text) and a drive letter upper case,
  so `c:\x` and `C:\x` are one folder. Keys live only in memory; nothing saved changes.

## [0.0.4] - 2026-11-02

### Added

- `MemoryFolder`'s recorded writes keep IDs and record undo steps: `move_in_recorded` from
  another memory folder takes the very files and folders across (a folder joining the place it
  lands in; a taken name numbered, given back on undo), and `rename_recorded`,
  `create_folder_recorded` (nothing recorded for a folder already there) and `remove_recorded`
  (the removed entries kept to put back) each hand back a step whose undo and redo finish at
  once. A move from a folder not in memory stays the unrecorded add-then-remove. Every step
  handed back on undo and redo keeps describing the write as first recorded ("Moved gear.stl to
  Brackets"), as the disk's steps do; undoing a new folder takes it away only while it is
  empty, otherwise failing with "the folder isn't empty", as on disk.
- `HistoryStep` documents that `undo` and `redo` call their `done` exactly once.
- `ENGLISH_TEXTS` gains "Removed {0}" and "Removed {0} items" (a memory removal's step).

## [0.0.3] - 2026-11-02

### Added

- The `disk` feature: folders on the computer's disk, from MatterCAD's library. `disk::DiskFolder`
  lists a folder's sub-folders by name and the files its `DiskRules` accept by path, reads its
  `index.md` as the header, lists a message row for a folder it cannot read, and answers
  `place()` (the computer) and `location_key()` (`disk_location_key`, its path). It is a
  `WritableFolder`: `add` (content copied in under a free name, `CreateFolderItem` folders made),
  `remove` (to the system trash), `rename`, and `move_items` (renamed across between two folders
  on disk, copied in with the originals kept from anywhere else), with `move_from_disk`,
  `rename_on_disk` and `remove_to_trash` answering what they did (`MovedPath`, `TrashedItem`)
  and `copy_items_in`. `disk::DiskFolderLink` is a sub-folder's row, carrying the rules to the
  folder it opens; `disk::DiskFile` a file, with `set_name` and `subscribe_file_renamed`.
- `disk::DiskRules` (`lists_file`, `read_only`, default false) and `disk::AllFiles`. A
  read-only folder's `allow_action` refuses everything and each write fails before touching the
  disk with "This folder can't be changed" (the caller names the folder).
- Live refresh: a showing `DiskFolder` (`activate` to `deactivate`/`dispose`) watches its folder
  through the registered `DirectoryMonitor` (`set_directory_monitor`, `directory_monitor`;
  `PollingDirectoryMonitor` polls each `POLL_INTERVAL` natively and watches nothing in the
  browser) and relists half a second after the last outside change, at `pump_live_refresh`
  (`directory_contents_changed`, `pending_refresh`, `RefreshInterval`). Its own writes run with
  the watch off.
- The tree arrow's quick look: `has_child_containers` on `DiskFolder` and `DiskFolderLink`
  (`folder_has_child_containers`; `DiskFolderLink::with_child_containers_unknown`; a network share
  answers `None`).
- Copies that keep the originals: `DiskFolder::copy_in_async` (awaiting content, copying a folder
  that is not on disk down whole) and `WritableFolder::copy_in` (that copy as a task; the folder
  it was started from relists at its next `pump_live_refresh`), `DiskFolder::add_async`, and the
  copy tree: `CopyNode`, `gather`, `gather_item`, `read_dir_node`, `write_node`,
  `sanitize_file_name`. A folder from another place that lists later is awaited through
  `folder_listing`.
- Recorded writes on `DiskFolder`: `move_in_recorded` (the moves from another folder on disk,
  the copies from anywhere else), `rename_recorded`, `create_folder_recorded` (only a new folder)
  and `remove_recorded` hand back `disk::DiskStep`, a `HistoryStep` that undoes and redoes on disk
  (moves back under the old name, renames back, removes the new folder while it is empty,
  restores from the trash; never overwriting, keeping only what came back). `copy_in` records its
  copies, which an undo sends to the trash.
- Disk search: `DiskFolder` is a `SearchProvider` walking every folder below it for the files its
  rules list (`file_name_contains_filter`, `SEARCH_BATCH_SIZE`, `MAX_SEARCH_DEPTH`).
- `disk::ComputerFolder`: Downloads, Desktop and Documents (from the app's `ComputerFolders`) and
  the drives (`drive_roots`, `ComputerFolders::with_this_computers_drives`); a search covers the
  user's folders only.
- Disk item IDs (`disk_item_id`, `disk_item_id_at`, `round_trip_utc`) are MatterCAD's, text for
  text, so a thumbnail cache keyed by them keeps working.
- The system trash: `move_to_trash`, `restore_from_trash`, `set_trash_directory` (tests),
  `move_to_system_trash`, the freedesktop trash (`move_to_freedesktop_trash`) and the Recycle Bin
  record reader (`parse_recycle_bin_record`, `newest_recycle_bin_match`).
- `folder_listing` (`FolderListing`): loads a folder and awaits its listing, waking on
  content-changed until its load is no longer pending; answers the folder or its
  `ListingFailure`, or `ListingFailure::Other` once `FOLDER_LISTING_TIMEOUT` (60 s) has passed
  (`folder_listing_within` takes another limit; `live_folder_listing_timer_threads`).
- `ENGLISH_TEXTS` lists the disk provider's texts.

- The `zip` feature: a `.zip` file browsed as a read-only folder, from MatterCAD's library.
  `zip_folder::ZipFolder` lists one directory level of an archive (files in archive order,
  folders in the order first seen; a missing archive lists a missing-file row, an unreadable one
  an error row); `zip_folder::ZipFolderLink` is the row of an archive or a directory inside it
  (read-only, `tile_icon` `zip_folder.png`); `zip_folder::ZipEntry` one file, read out on demand,
  with MatterCAD's IDs. Both answer no place and `zip_location_key` (the archive, a NUL, the
  directory). `lists_as_zip_folder`: with `disk` too, a folder on disk lists its zip files as
  folders, the tree's quick look counts them, and a search does not report them as files.

### Changed

- With `zip` on, depends on `zip` 2.4 (Deflate only, pure Rust) and `indexmap` 2.
- With `disk` on, depends on `objc2-foundation` on macOS and `windows-sys` on Windows (the system
  trash); neither compiles C.

## [0.0.2] - 2026-11-01

### Added

- Providers any app can list, from MatterCAD's library: `MessageItem` (a row that only shows a
  message, with `loading` and `missing_file`), `FolderData` (the state a plain folder keeps),
  `DynamicFolder` (filled by a `FolderInitializer` when it loads), `DynamicFolderLink` (a row
  whose folder a `FolderCreator` or `OptionalFolderCreator` makes when opened, with `NO_FOLDER`;
  its `place()` makes that folder on each call), and `SearchResultsFolder` with `SearchSection`
  and `SearchOrigin` (a search across folders in sections; `with_content_files` takes the app's
  `ContentFileTest`; `MAX_FALLBACK_DEPTH`, `ASYNC_LOAD_TIMEOUT`, `live_load_wait_timer_threads`).
- `WakeTimer`: the deadline that bounds a wait, a thread natively and nothing in the browser.
- `MemoryFolder`, `MemoryFolderLink` and `MemoryFile`: a writable folder in memory for tests and
  demos, raising content-changed after each change.
- `Spawner::log_error` (default: logs nothing): a failure work already handled, for the app's
  log; a failed search section is logged through it.
- `ENGLISH_TEXTS` lists the providers' texts.

### Changed

- Depends on `web-time` (the search's deadline reads the clock, which std cannot in the browser).

## [0.0.1] - 2026-11-01

### Added

- The folder and item model of agg-gui's file browser, from MatterCAD's library:
  `Folder`, `FolderLink`, `Item`, `Asset`, `AssetStream`, `Thumbnail` (whose
  `get_thumbnail` yields a `Picture`), `ContentChangedEvent`, `ListingFailure`
  and `LoadError`.
- `WritableFolder` with `ContainerActions`, the default move
  (`add_then_remove`), `names_of_items_gone_from_source`, `CreateFolderItem`,
  and the recorded forms `move_in_recorded`, `rename_recorded`,
  `create_folder_recorded` and `remove_recorded` (defaults record nothing) and
  `copy_in` (default: no copy of its own).
- `HistoryStep`, `Recorded`, `StepOutcome` and `StepDone`: recorded changes
  that take themselves back now or later.
- `Item::as_asset`, and `place()` / `location_key()` on `Folder` and
  `FolderLink` with `PlaceId` (`PlaceId::COMPUTER`).
- Search (`SearchProvider`, `SearchCancel`, `SearchReport`, `SearchFuture`,
  `yield_now`, `name_matches` with the app's content-file test as a parameter)
  and sort (`SortBehavior`, `SortKey` with the stored flag numbers,
  `sort_items`, `culture_compare`, `system_time_ticks`).
- `Picture` (straight-alpha RGBA, top row first), `Spawner` and `LocalTask`.
- The translation hook: `tr`, `set_translator` and `ENGLISH_TEXTS`.
