//! History, Undo/Redo and Snapshots (BUILD_PLAN §8.3).
//!
//! Every committed change is a step `(label, settings)`, oldest first. `pos` is the step being shown.
//! Clicking a step or Undo/Redo moves `pos`; a new edit after an earlier step discards the later
//! ("grey") steps. Snapshots are named copies of the settings that live until the image is closed;
//! applying one adds a step in the "Snapshot" group.

use silverazo_core::settings::Settings;

/// Most steps kept; the oldest edits (not the "Open" step) are dropped beyond this.
pub const MAX_STEPS: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub label: String,
    /// Group shown above the step ("Snapshot" for applied snapshots).
    pub group: Option<String>,
    pub settings: Settings,
}

#[derive(Clone, Debug)]
pub struct History {
    steps: Vec<Step>,
    pos: usize,
}

impl History {
    /// A new history whose first step is the opened state.
    pub fn new(label: &str, s: Settings) -> Self {
        Self {
            steps: vec![Step {
                label: label.to_string(),
                group: None,
                settings: s,
            }],
            pos: 0,
        }
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn current(&self) -> &Settings {
        &self.steps[self.pos].settings
    }

    /// Adds a step for a finished change. Nothing happens if the settings equal the current step.
    pub fn commit(&mut self, label: &str, s: &Settings) -> bool {
        self.commit_in(label, None, s)
    }

    /// Adds a step in a group (e.g. "Snapshot").
    pub fn commit_in(&mut self, label: &str, group: Option<&str>, s: &Settings) -> bool {
        if self.steps[self.pos].settings == *s {
            return false;
        }
        self.steps.truncate(self.pos + 1);
        self.steps.push(Step {
            label: label.to_string(),
            group: group.map(str::to_string),
            settings: s.clone(),
        });
        if self.steps.len() > MAX_STEPS {
            self.steps.remove(1);
        }
        self.pos = self.steps.len() - 1;
        true
    }

    pub fn can_undo(&self) -> bool {
        self.pos > 0
    }

    pub fn can_redo(&self) -> bool {
        self.pos + 1 < self.steps.len()
    }

    pub fn undo(&mut self) -> Option<Settings> {
        self.can_undo().then(|| {
            self.pos -= 1;
            self.current().clone()
        })
    }

    pub fn redo(&mut self) -> Option<Settings> {
        self.can_redo().then(|| {
            self.pos += 1;
            self.current().clone()
        })
    }

    /// Shows step `i` (clicking it in the History list).
    /// Changes every step in place with `f` (which returns whether it changed anything). Used when a
    /// result computed in the background (an AI mask) belongs to the steps that asked for it.
    pub fn patch(&mut self, mut f: impl FnMut(&mut Settings) -> bool) -> bool {
        let mut any = false;
        for st in &mut self.steps {
            any |= f(&mut st.settings);
        }
        any
    }

    pub fn select(&mut self, i: usize) -> Option<Settings> {
        (i < self.steps.len()).then(|| {
            self.pos = i;
            self.current().clone()
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub settings: Settings,
}

/// Snapshots of the open image, newest first.
#[derive(Clone, Debug, Default)]
pub struct Snapshots {
    pub list: Vec<Snapshot>,
    counter: u32,
}

impl Snapshots {
    /// Takes a snapshot named "Snapshot 01", "Snapshot 02", … (newest on top).
    pub fn take(&mut self, prefix: &str, s: &Settings) -> String {
        self.counter += 1;
        let name = format!("{prefix} {:02}", self.counter);
        self.list.insert(
            0,
            Snapshot {
                name: name.clone(),
                settings: s.clone(),
            },
        );
        name
    }

    pub fn rename(&mut self, i: usize, name: &str) {
        if let Some(s) = self.list.get_mut(i) {
            let n = name.trim();
            if !n.is_empty() {
                s.name = n.to_string();
            }
        }
    }

    pub fn update(&mut self, i: usize, s: &Settings) {
        if let Some(snap) = self.list.get_mut(i) {
            snap.settings = s.clone();
        }
    }

    pub fn delete(&mut self, i: usize) {
        if i < self.list.len() {
            self.list.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited(i: usize) -> Settings {
        let mut s = Settings::default();
        s.basic.present = true;
        s.basic.contrast = (i as f32 * 7.0) % 100.0 - 50.0;
        s.basic.structure = i as f32;
        s.film.sensitivity.red = (i % 11) as f32 * 5.0;
        s
    }

    #[test]
    fn undo_after_twenty_edits_restores_the_original_exactly() {
        let original = silverazo_core::presets::builtin::find("021")
            .unwrap()
            .settings();
        let mut h = History::new("Open", original.clone());
        for i in 1..=20 {
            assert!(h.commit("Edit", &edited(i)));
        }
        let mut last = None;
        for _ in 0..20 {
            last = h.undo();
        }
        assert_eq!(last.as_ref(), Some(&original));
        assert_eq!(h.current(), &original);
        assert!(h.undo().is_none());
        // Redo walks forward again to the last edit.
        for _ in 0..20 {
            h.redo();
        }
        assert_eq!(h.current(), &edited(20));
        assert!(!h.can_redo());
    }

    #[test]
    fn new_edit_discards_later_steps() {
        let mut h = History::new("Open", Settings::default());
        for i in 1..=5 {
            h.commit("Edit", &edited(i));
        }
        h.select(2);
        assert_eq!(h.current(), &edited(2));
        h.commit("Other", &edited(99));
        assert_eq!(h.steps().len(), 4);
        assert_eq!(h.pos(), 3);
        assert!(!h.can_redo());
        // Committing identical settings adds nothing.
        assert!(!h.commit("Same", &edited(99)));
        assert_eq!(h.steps().len(), 4);
    }

    #[test]
    fn snapshots_are_numbered_newest_first() {
        let mut s = Snapshots::default();
        assert_eq!(s.take("Snapshot", &edited(1)), "Snapshot 01");
        assert_eq!(s.take("Snapshot", &edited(2)), "Snapshot 02");
        assert_eq!(s.list[0].name, "Snapshot 02");
        s.rename(0, "Best");
        s.update(1, &edited(7));
        assert_eq!(s.list[1].settings, edited(7));
        s.delete(0);
        assert_eq!(s.list.len(), 1);
        assert_eq!(s.list[0].name, "Snapshot 01");
        let mut h = History::new("Open", Settings::default());
        h.commit_in("Snapshot 01", Some("Snapshot"), &s.list[0].settings);
        assert_eq!(h.steps()[1].group.as_deref(), Some("Snapshot"));
    }
}
