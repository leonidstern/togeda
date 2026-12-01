//! Which toolbar items show at a width (web Toolbar.tsx: "what goes, in order, while the toolbar doesn't fit").
//! Items come most important first; whole items drop off the end, never a cut or squeezed one. Widths in px.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item { pub id: &'static str, pub w: f32 }

/// The items that fit in `room`: the first `must` always show, then each next one while it fits; the first that
/// doesn't fit ends the list (so a small item never jumps ahead of a bigger, more important one).
pub fn shown(items: &[Item], room: f32, must: usize) -> Vec<&'static str> {
    let mut used = 0.0;
    let mut out = vec![];
    for (i, it) in items.iter().enumerate() {
        if i >= must && used + it.w > room { break; }
        used += it.w;
        out.push(it.id);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const ITEMS: [Item; 4] = [Item { id: "name", w: 100.0 }, Item { id: "play", w: 80.0 }, Item { id: "snap", w: 120.0 }, Item { id: "info", w: 30.0 }];

    #[test]
    fn whole_items_drop_off_the_end_and_the_must_haves_stay() {
        assert_eq!(shown(&ITEMS, 1000.0, 2), ["name", "play", "snap", "info"]);
        assert_eq!(shown(&ITEMS, 310.0, 2), ["name", "play", "snap"]);
        assert_eq!(shown(&ITEMS, 250.0, 2), ["name", "play"], "the small info does not jump ahead of snap");
        assert_eq!(shown(&ITEMS, 10.0, 2), ["name", "play"]);
        assert!(shown(&[], 10.0, 2).is_empty());
    }
}
