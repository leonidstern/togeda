//! Project Audio files and folders (was web/scripts/folders-test.mjs): two people import, make folders and move files
//! offline, merge, and see the same list. Undo brings a deleted file back; deleting a folder keeps its files.
use togeda_project::edit::{Editor, Env};

fn h(c: &str) -> String { c.repeat(64) }
fn view(ed: &Editor) -> String {
    let s = ed.song();
    let mut files: Vec<(String, String, Option<String>)> = s.files.iter().filter(|f| !f.deleted)
        .map(|f| (f.hash[..2].to_string(), f.name.clone(), s.folders.iter().find(|d| Some(&d.id) == f.folder.as_ref()).map(|d| d.name.clone()))).collect();
    files.sort();
    format!("{files:?} {:?}", s.folders.iter().map(|d| d.name.clone()).collect::<Vec<_>>())
}
fn folder_of(ed: &Editor, c: &str) -> Option<String> { ed.song().files.iter().find(|f| f.hash == h(c)).and_then(|f| f.folder.clone()) }
fn listed(ed: &Editor, c: &str) -> bool { ed.song().files.iter().any(|f| f.hash == h(c) && !f.deleted) }
fn sync(a: &Editor, b: &Editor) {
    a.doc.import(&b.doc.export(loro::ExportMode::updates(&a.doc.oplog_vv())).unwrap()).unwrap();
    b.doc.import(&a.doc.export(loro::ExportMode::updates(&b.doc.oplog_vv())).unwrap()).unwrap();
}

#[test]
fn two_people_file_audio_into_folders_offline_and_see_the_same_list() {
    let mut anna = Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000));
    anna.doc.set_peer_id(1).unwrap();
    let mut ben = Editor::new(loro::LoroDoc::new(), None, "ben", Env::fixed_from(1_700_000_000_000.0, 2000));
    ben.doc.set_peer_id(2).unwrap();
    anna.add_file(&h("a"), "Kick", 48000.0, None, true);
    anna.add_file(&h("b"), "Snare", 48000.0, None, true);
    sync(&anna, &ben);
    assert!(ben.song().files.iter().any(|f| f.hash == h("b") && f.name == "Snare"), "an unused import is listed for the other person");

    let drums = anna.add_folder("Drums");
    anna.move_files(&[h("a")], Some(&drums));
    ben.add_file(&h("c"), "Vox", 96000.0, None, true);
    let vocals = ben.add_folder("Vocals");
    ben.move_files(&[h("c")], Some(&vocals));
    sync(&anna, &ben);
    assert_eq!(view(&anna), view(&ben), "both see the same list after merging");
    assert_eq!((folder_of(&anna, "a"), folder_of(&anna, "c")), (Some(drums.clone()), Some(vocals.clone())));

    anna.add_file(&h("d"), "Hat", 48000.0, Some(&drums), true);
    anna.add_file(&h("d"), "Hat", 48000.0, None, true);
    assert_eq!(folder_of(&anna, "d"), Some(drums.clone()), "a file imported into a folder stays there");

    anna.delete_files(&[h("b")]);
    assert!(!listed(&anna, "b"), "delete takes a file out of the list");
    anna.undo();
    assert!(listed(&anna, "b"), "undo brings it back");
    anna.delete_files(&[h("b")]);
    anna.add_file(&h("b"), "Snare again", 48000.0, None, true);
    assert!(anna.song().files.iter().any(|f| f.hash == h("b") && !f.deleted && f.name == "Snare again"), "importing a deleted file again lists it");

    anna.rename_folder(&drums, "Drum Kit");
    assert!(anna.song().folders.iter().any(|d| d.name == "Drum Kit"));
    anna.delete_folder(&drums);
    assert!(folder_of(&anna, "a").is_none() && folder_of(&anna, "d").is_none() && !anna.song().folders.iter().any(|d| d.id == drums), "deleting a folder keeps its files at the top");

    // A bad value from a peer is skipped, not shown.
    ben.doc.get_map("files").insert(&h("e"), loro::LoroValue::from(3)).unwrap();
    ben.doc.get_map("folders").insert("x", loro::LoroValue::from("Bad")).unwrap();
    ben.doc.commit();
    let s = ben.song();
    assert!(!s.files.iter().any(|f| f.hash == h("e")) && !s.folders.iter().any(|d| d.id == "x"), "bad values are skipped");
}
