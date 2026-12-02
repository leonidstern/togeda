//! The project's plug-ins this computer doesn't have (web missingPlugins.ts, MissingBar.tsx; Pro Tools' Opening a
//! Session with Missing Plugins): said once when a project opens and listed in the Audio panel. Per person: what is
//! missing depends on this Mac, nothing goes into the project, and it is information only, never a gate.
use project::types::{Song, Track};

/// A plug-in the project uses that isn't installed here: its name, the tracks it is on, and who added it.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing { pub plugin: String, pub name: String, pub tracks: Vec<(String, String)>, pub by: Vec<String> }

/// The missing plug-ins, by name; None while it can't be known (the app isn't there or still reading its plug-ins).
/// A plug-in on an inactive track loads nothing, so it never counts. Main is named "Main".
pub fn missing(song: &Song, installed: &[String], known: bool) -> Option<Vec<Missing>> {
    if !known { return None; }
    let mut out: Vec<Missing> = vec![];
    let main = song.main.as_ref().map(|t| Track { name: "Main".into(), ..t.clone() });
    for t in song.tracks.iter().chain(&song.returns).chain(main.as_ref()) {
        if t.off { continue; }
        for s in &t.fx {
            if s.plugin.is_empty() || installed.iter().any(|i| i == &s.plugin) { continue; }
            let i = match out.iter().position(|m| m.plugin == s.plugin) {
                Some(i) => i,
                None => { out.push(Missing { plugin: s.plugin.clone(), name: s.name.clone(), tracks: vec![], by: vec![] }); out.len() - 1 }
            };
            let m = &mut out[i];
            if !m.tracks.iter().any(|(id, _)| id == &t.id) { m.tracks.push((t.id.clone(), t.name.clone())); }
            if !s.by.is_empty() && !m.by.contains(&s.by) { m.by.push(s.by.clone()); }
        }
    }
    out.sort_by_key(|m| m.name.to_lowercase());
    Some(out)
}

/// The missing plug-ins as the app's connection says: its scan (once it sent one and isn't scanning) and, so a format
/// hidden from the picker still counts as installed, every slot the app runs or loads.
pub fn of_live(song: &Song, live: &crate::session::Live) -> Option<Vec<Missing>> {
    let p = live.plugins.lock().unwrap();
    let c = live.chains.lock().unwrap();
    let ran: Vec<String> = c.status.values().flatten().filter(|s| s.status != "missing").map(|s| s.plugin.clone()).collect();
    let ids: Vec<String> = p.list.iter().map(|d| d.id.clone()).collect();
    missing(song, &installed_ids(&ids, &p.hidden, &ran), p.count > 0 && !p.scanning)
}

/// Every plug-in id this Mac has: the listed ones, the ones hidden from the picker (Settings), and the slots that run.
pub fn installed_ids(listed: &[String], hidden: &[String], running: &[String]) -> Vec<String> {
    listed.iter().chain(hidden).chain(running).cloned().collect()
}

/// "Pro-Q 4 on Vocals and Bass"
pub fn where_words(m: &Missing) -> String {
    let n: Vec<&str> = m.tracks.iter().map(|(_, n)| n.as_str()).collect();
    let on = match n.as_slice() { [] => String::new(), [a] => a.to_string(), [rest @ .., last] => format!("{} and {last}", rest.join(", ")) };
    format!("{} on {on}", m.name)
}

/// The bar's sentence (MissingBar.tsx).
pub fn bar_words(list: &[Missing]) -> String {
    let n = list.len();
    let tracks: std::collections::HashSet<&str> = list.iter().flat_map(|m| m.tracks.iter().map(|(id, _)| id.as_str())).collect();
    let words = list.iter().take(3).map(where_words).collect::<Vec<_>>().join(", ") + &if n > 3 { format!(", and {} more", n - 3) } else { String::new() };
    let (it, be) = if n == 1 { ("it", "1 plug-in isn't".to_string()) } else { ("them", format!("{n} plug-ins aren't")) };
    format!("{be} on this Mac: {words}. {} without {it}. Install {it}, or ask whoever added {it} to Commit Track.",
        if tracks.len() == 1 { "That track plays" } else { "Those tracks play" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::types::FxSlot;
    fn slot(plugin: &str, name: &str, by: &str) -> FxSlot { FxSlot { key: format!("k{plugin}"), plugin: plugin.into(), name: name.into(), by: by.into(), ..Default::default() } }
    fn song() -> Song {
        let mut s = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        s.returns.clear();
        s.tracks = vec![
            Track { id: "a".into(), name: "Vocals".into(), fx: vec![slot("AU:q", "Pro-Q 4", "Anna"), slot("AU:ok", "Fine", "")], ..Default::default() },
            Track { id: "b".into(), name: "Bass".into(), fx: vec![slot("AU:q", "Pro-Q 4", "Ben")], ..Default::default() },
            Track { id: "c".into(), name: "Off".into(), off: true, fx: vec![slot("AU:z", "Zed", "")], ..Default::default() },
        ];
        s.main = Some(Track { id: "m".into(), name: "Master".into(), fx: vec![slot("AU:w", "Wide", "")], ..Default::default() });
        s
    }
    #[test]
    fn a_plug_in_in_a_hidden_format_is_installed() {
        let s = song();
        let ids = installed_ids(&["AU:ok".into()], &["AU:q".into()], &[]);
        let m = missing(&s, &ids, true).unwrap();
        assert!(m.iter().all(|x| x.plugin != "AU:q"));
        assert_eq!(missing(&s, &installed_ids(&["AU:ok".into()], &[], &[]), true).unwrap().iter().filter(|x| x.plugin == "AU:q").count(), 1);
    }
    #[test]
    fn unknown_until_the_app_has_read_its_plug_ins() {
        assert_eq!(missing(&song(), &[], false), None);
    }
    #[test]
    fn missing_ones_are_listed_once_with_their_tracks() {
        let m = missing(&song(), &["AU:ok".to_string()], true).unwrap();
        assert_eq!(m.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Pro-Q 4", "Wide"]);
        assert_eq!(m[0].tracks.len(), 2);
        assert_eq!(m[0].by, ["Anna", "Ben"]);
        assert_eq!(m[1].tracks, [("m".to_string(), "Main".to_string())], "Main is named Main; an inactive track loads nothing");
    }
    #[test]
    fn the_words_follow_the_web_bar() {
        let m = missing(&song(), &[], true).unwrap();
        assert_eq!(where_words(&m[1]), "Pro-Q 4 on Vocals and Bass");
        let one = missing(&song(), &["AU:q".into(), "AU:ok".into()], true).unwrap();
        assert_eq!(bar_words(&one), "1 plug-in isn't on this Mac: Wide on Main. That track plays without it. Install it, or ask whoever added it to Commit Track.");
        assert!(bar_words(&m).starts_with("3 plug-ins aren't on this Mac: Fine on Vocals, Pro-Q 4 on Vocals and Bass, Wide on Main. Those tracks play"));
    }
}
