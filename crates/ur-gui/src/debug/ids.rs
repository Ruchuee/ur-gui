//! Finds out what an ID was made of.
//!
//! Takes the place of `DebugHookIdInfo` and the queries around it in `imgui.cpp`. An ID is a hash, so
//! it does not tell where it comes from. While somebody wants to know, all that are made in a frame
//! are written down, along with the scope that they were made in and what was added to that.

use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use crate::Ui;
use crate::id::Id;
use crate::text::FastMap;

/// How an ID was made.
#[derive(Clone, Debug)]
struct Origin {
    /// The scope. `None` if the application has given the ID itself.
    scope: Option<Id>,
    /// As it should be shown.
    name: String,
}

#[derive(Debug, Default)]
pub(crate) struct IdRecorder {
    pub is_on: bool,
    /// Someone was interested in this frame.
    wanted: bool,
    /// [`Ui::id`] does not need to change anything, and should not have to say so just because of
    /// this.
    current: Mutex<FastMap<Id, Origin>>,
    previous: FastMap<Id, Origin>,
}

/// One step on the way to an ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IdStep {
    pub id: Id,
    /// What was added to the ID before. `None` if that is not known.
    pub name: Option<String>,
}

impl IdRecorder {
    pub fn begin_frame(&mut self) {
        self.is_on = std::mem::take(&mut self.wanted);
        if let Ok(current) = self.current.get_mut() {
            std::mem::swap(current, &mut self.previous);
            current.clear();
        }
    }

    /// Asks for everything to be written down in the next frame.
    pub fn want(&mut self) {
        self.wanted = true;
    }

    fn note(&self, id: Id, scope: Option<Id>, name: impl FnOnce() -> String) {
        if let Ok(mut current) = self.current.lock() {
            current.entry(id).or_insert_with(|| Origin {
                scope,
                name: name(),
            });
        }
    }

    #[cold]
    pub fn note_label(&self, id: Id, scope: Id, label: &str) {
        self.note(id, Some(scope), || {
            let label = label.rfind("###").map_or(label, |at| &label[at..]);
            format!("{label:?}")
        });
    }

    #[cold]
    pub fn note_key(&self, id: Id, scope: Id, key: impl Hash) {
        self.note(id, Some(scope), || {
            let mut described = DescribingHasher(String::new());
            key.hash(&mut described);
            described.0
        });
    }

    #[cold]
    pub fn note_raw(&self, id: Id) {
        self.note(id, None, || "given by the application".into());
    }
}

impl Ui {
    /// How an ID was made in the last frame, from the window to the item itself.
    pub(crate) fn id_path(&self, id: Id) -> Vec<IdStep> {
        let mut path = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            // An ID that was given could be used inside of itself.
            if path.iter().any(|step: &IdStep| step.id == id) {
                break;
            }
            let origin = self.debug.ids.previous.get(&id);
            let name = origin.map(|origin| origin.name.clone()).or_else(|| {
                let window = self.windows.find(id)?;
                Some(format!("window {:?}", self.windows[window].name))
            });
            path.push(IdStep { id, name });
            next = origin.and_then(|origin| origin.scope);
        }
        path.reverse();
        path
    }
}

/// Writes down what is hashed instead of hashing it, which tells about any key.
struct DescribingHasher(String);

impl DescribingHasher {
    fn add(&mut self, value: impl std::fmt::Display) {
        let separator = if self.0.is_empty() { "" } else { ", " };
        // Writing to a string does not fail.
        let _ = write!(self.0, "{separator}{value}");
    }
}

macro_rules! numbers {
    ($($name:ident: $type:ty),*) => {
        $(fn $name(&mut self, value: $type) {
            self.add(value);
        })*
    };
}

impl Hasher for DescribingHasher {
    fn write(&mut self, bytes: &[u8]) {
        match std::str::from_utf8(bytes) {
            Ok(text) => self.add(format_args!("{text:?}")),
            Err(_) => self.add(format_args!("{bytes:02x?}")),
        }
    }

    fn write_u8(&mut self, value: u8) {
        // The end of a string.
        if value != 0xff {
            self.add(value);
        }
    }

    numbers!(
        write_u16: u16, write_u32: u32, write_u64: u64, write_u128: u128, write_usize: usize,
        write_i8: i8, write_i16: i16, write_i32: i32, write_i64: i64, write_i128: i128,
        write_isize: isize
    );

    fn finish(&self) -> u64 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_described() {
        let describe = |key: &dyn Fn(&mut DescribingHasher)| {
            let mut hasher = DescribingHasher(String::new());
            key(&mut hasher);
            hasher.0
        };
        assert_eq!(describe(&|h| 17_usize.hash(h)), "17");
        assert_eq!(describe(&|h| "row".hash(h)), "\"row\"");
        assert_eq!(describe(&|h| (-3, "a").hash(h)), "-3, \"a\"");
    }
}
