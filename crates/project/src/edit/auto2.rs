//! Automation lane switches the GPUI lanes need and `auto.rs` doesn't have: Read or Off (model.ts setAutoRead).
use super::*;

impl Editor {
    /// A lane's Read switch (shared, as Mute is): off lanes keep their points but don't play. One commit. False when the
    /// track is protected or isn't there. Other keys of the lane's meta stay as they are.
    pub fn set_auto_read(&mut self, node: &str, target: &str, read: bool) -> bool {
        if self.shut(node) { return false; }
        let Some(n) = self.node(node) else { return false };
        let d = self.data(n);
        let key = format!("auto:{target}");
        let mut pairs: Vec<(String, LoroValue)> = match getv(&d, &key) {
            Some(LoroValue::Map(m)) => m.iter().filter(|(k, _)| k.as_str() != "read").map(|(k, v)| (k.clone(), v.clone())).collect(),
            _ => vec![],
        };
        pairs.push(("read".into(), LoroValue::Bool(read)));
        d.insert(&key, LoroValue::Map(pairs.into())).unwrap();
        self.commit();
        true
    }
}
