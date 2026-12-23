//! What a folder on disk lists: its sub-folders by name and the files its rules accept by path,
//! its `index.md` as the header, a message row saying why a folder it cannot read is empty (and
//! its listing failing: one missing may come back, a restricted one never lists), and the same
//! rules carried down to the folders its rows open.

use std::rc::Rc;

use agg_gui_files::disk::{AllFiles, DiskFile, DiskFolder};
use agg_gui_files::{Folder, Item, ListingFailure, MessageItem};

use super::temp::{stl_only, TempDir};

fn names_of_items(folder: &DiskFolder) -> Vec<String> {
    folder
        .items()
        .iter()
        .map(|i| i.name().to_string())
        .collect()
}

fn names_of_folders(folder: &DiskFolder) -> Vec<String> {
    folder
        .child_containers()
        .iter()
        .map(|l| l.name().to_string())
        .collect()
}

#[test]
fn a_folder_lists_its_folders_and_the_files_its_rules_accept() {
    let dir = TempDir::new();
    dir.file("b.stl", b"b");
    dir.file("A.STL", b"a");
    dir.file("notes.txt", b"not listed");
    dir.file("index.md", b"# Brackets");
    dir.folder("zeta");
    dir.folder("Alpha");
    let mut folder = DiskFolder::new(dir.path(), stl_only());
    folder.load();
    assert_eq!(names_of_items(&folder), ["A.STL", "b.stl"]);
    assert_eq!(names_of_folders(&folder), ["Alpha", "zeta"]);
    assert_eq!(folder.header_markdown(), "# Brackets");
    let first = folder.items()[0].clone();
    let file = first
        .as_any()
        .and_then(|a| a.downcast_ref::<DiskFile>())
        .expect("a listed file is a DiskFile");
    assert_eq!(file.file_path(), dir.path().join("A.STL"));
    assert_eq!(file.file_size(), 1);
    let stream = first.as_asset_stream().expect("a file streams");
    assert_eq!(stream.get_stream().expect("readable"), Some(b"a".to_vec()));
    assert_eq!(
        first.as_asset().expect("a file is content").content_type(),
        "stl"
    );
}

#[test]
fn every_file_lists_under_rules_that_accept_all() {
    let dir = TempDir::new();
    dir.file("notes.txt", b"t");
    dir.file("part.stl", b"s");
    let mut folder = DiskFolder::new(dir.path(), Rc::new(AllFiles));
    folder.load();
    assert_eq!(names_of_items(&folder), ["notes.txt", "part.stl"]);
}

#[test]
fn a_sub_folder_opens_with_the_same_rules() {
    let dir = TempDir::new();
    let inner = dir.folder("Inner");
    std::fs::write(inner.join("deep.stl"), b"d").expect("written");
    std::fs::write(inner.join("deep.txt"), b"t").expect("written");
    let mut folder = DiskFolder::new(dir.path(), stl_only());
    folder.load();
    let link = folder.child_containers()[0].clone();
    let mut opened = link.get_container().expect("a folder row opens");
    opened.load();
    assert_eq!(opened.name(), "Inner");
    let names: Vec<String> = opened
        .items()
        .iter()
        .map(|i| i.name().to_string())
        .collect();
    assert_eq!(names, ["deep.stl"]);
}

#[test]
fn a_missing_folder_lists_a_row_saying_so() {
    let dir = TempDir::new();
    let mut folder = DiskFolder::new(dir.path().join("Gone"), stl_only());
    folder.load();
    assert!(folder.child_containers().is_empty());
    let items = folder.items();
    assert_eq!(items.len(), 1);
    assert!(items[0]
        .as_any()
        .is_some_and(|a| a.downcast_ref::<MessageItem>().is_some()));
    assert_eq!(items[0].name(), "Missing directory: Gone");
}

#[test]
fn extra_items_list_after_the_folders_own_files() {
    let dir = TempDir::new();
    dir.file("part.stl", b"s");
    let extra: Rc<dyn Item> = Rc::new(MessageItem::new("Built-in tool"));
    let mut folder = DiskFolder::new(dir.path(), stl_only()).with_extra_items(vec![extra]);
    folder.load();
    assert_eq!(names_of_items(&folder), ["part.stl", "Built-in tool"]);
}

#[test]
fn a_removed_index_takes_its_header_with_it() {
    let dir = TempDir::new();
    let index = dir.file("index.md", b"About");
    let mut folder = DiskFolder::new(dir.path(), stl_only());
    folder.load();
    assert_eq!(folder.header_markdown(), "About");
    std::fs::remove_file(index).expect("removed");
    folder.load();
    assert_eq!(folder.header_markdown(), "");
}

#[test]
fn only_a_file_named_index_md_is_the_header() {
    for (name, header) in [
        ("x-index.md", ""),
        ("index.md.txt", ""),
        ("Index.MD", "About"),
    ] {
        let dir = TempDir::new();
        dir.file(name, b"About");
        let mut folder = DiskFolder::new(dir.path(), stl_only());
        folder.load();
        assert_eq!(folder.header_markdown(), header, "{name}");
    }
}

#[test]
fn a_missing_folder_fails_its_listing_until_it_is_back() {
    let dir = TempDir::new();
    let path = dir.path().join("Brackets");
    let mut folder = DiskFolder::new(&path, stl_only());
    folder.load();
    assert!(folder.last_load_failed());
    assert_eq!(
        folder.listing_failure(),
        Some(ListingFailure::Other),
        "a drive reconnected or the folder put back lists it"
    );
    std::fs::create_dir(&path).expect("the folder is back");
    std::fs::write(path.join("Arm.stl"), b"solid arm").expect("its design");
    folder.load();
    assert!(!folder.last_load_failed());
    assert_eq!(folder.listing_failure(), None);
    assert_eq!(names_of_items(&folder), ["Arm.stl"]);
}

#[test]
fn a_restricted_folder_is_unavailable() {
    // A Windows system folder the browser never reads, whatever is on the disk.
    let dir = TempDir::new();
    let path = std::path::PathBuf::from(format!("{}\\$Recycle.Bin", dir.path().display()));
    let mut folder = DiskFolder::new(path, stl_only());
    folder.load();
    assert!(folder.last_load_failed());
    assert_eq!(folder.listing_failure(), Some(ListingFailure::Unavailable));
}
