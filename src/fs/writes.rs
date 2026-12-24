//! Which changes of the kept files the browser has not taken yet, and what
//! waits for them. It answers for each change later and on its own.
//! `crate::web` sends the changes and passes the answers on; this keeps the
//! books. Tests build this module on every platform.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::clock::Instant;
use crate::state::recovery::replaces;

/// How long after a refusal the refused files are tried again.
const RETRY: Duration = Duration::from_secs(30);

/// A change of a file that the browser has not taken.
struct Change {
    /// Its answer names it.
    number: u32,
    path: PathBuf,
    /// The file is written; false deletes it.
    there: bool,
    refused: bool,
    /// The browser had refused it before.
    again: bool,
}

/// A recovery copy that is deleted here and still in the browser.
struct Gone {
    path: PathBuf,
    /// The browser has a later copy of the same document.
    replaced: bool,
}

/// What an answer says about a file as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// The browser has it, `again` when it had refused it before.
    Taken { again: bool },
    /// It is only in memory, `again` when that is no news.
    Refused { again: bool },
    /// The file has changed again since.
    Past,
}

pub(crate) struct Writes {
    last: u32,
    changes: Vec<Change>,
    /// The last refusal, until the refused files are sent again.
    at: Option<Instant>,
    /// Of the last one that was news.
    error: String,
    gone: Vec<Gone>,
}

impl Writes {
    pub(crate) const fn new() -> Self {
        Self {
            last: 0,
            changes: Vec::new(),
            at: None,
            error: String::new(),
            gone: Vec::new(),
        }
    }

    /// The file at `path` is on its way: written, or deleted when it is not
    /// `there`. `again` when [`Writes::retry`] has named it. Returns the
    /// number for [`Writes::answered`].
    pub(crate) fn send(&mut self, path: PathBuf, there: bool, again: bool) -> u32 {
        self.overtaken(&path);
        self.last = self.last.wrapping_add(1);
        self.changes.push(Change {
            number: self.last,
            path,
            there,
            refused: false,
            again,
        });
        self.last
    }

    /// The browser has answered for change `number`, with an error if it
    /// refused it.
    pub(crate) fn answered(&mut self, number: u32, error: Option<&str>, now: Instant) -> Answer {
        let Some(at) = self.changes.iter().position(|c| c.number == number) else {
            return Answer::Past;
        };
        let change = &mut self.changes[at];
        let again = change.again;
        if let Some(error) = error {
            change.refused = true;
            self.at = Some(now);
            if !again {
                self.error = error.to_owned();
            }
        } else if change.there {
            for copy in &mut self.gone {
                copy.replaced |= replaces(&change.path, &copy.path);
            }
        }
        let change = &self.changes[at];
        let past = self.changes[at + 1..].iter().any(|c| c.path == change.path)
            || change.there && self.gone.iter().any(|copy| copy.path == change.path);
        let answer = match error {
            _ if past => Answer::Past,
            Some(_) => return Answer::Refused { again },
            None => Answer::Taken { again },
        };
        self.changes.remove(at);
        answer
    }

    /// The file has changed, here or in another tab: it is not to be tried
    /// again as it was.
    pub(crate) fn overtaken(&mut self, path: &Path) {
        self.changes.retain(|c| !c.refused || c.path != path);
    }

    /// The refused files, once it is time to send them again.
    pub(crate) fn retry(&mut self, now: Instant) -> Vec<PathBuf> {
        if self.at.is_none_or(|at| now.duration_since(at) < RETRY) {
            return Vec::new();
        }
        self.at = None;
        let refused = self.changes.extract_if(.., |c| c.refused);
        refused.map(|c| c.path).collect()
    }

    /// The recovery copy at `path` is deleted. The browser keeps it until it
    /// has what replaces it ([`Writes::settled`]).
    pub(crate) fn delete_copy(&mut self, path: PathBuf) {
        self.overtaken(&path);
        let replaced = false;
        self.gone.push(Gone { path, replaced });
    }

    /// The deleted copies that nothing waits for any more, to delete them in
    /// the browser too. One waits for the next copy of its document. Without
    /// a next one the document was saved or given up, and the copy waits for
    /// the files below `documents`.
    pub(crate) fn settled(&mut self, documents: &Path) -> Vec<PathBuf> {
        let saved = !self.wait_for(|path| path.starts_with(documents));
        let changes = &self.changes;
        let free = |copy: &mut Gone| {
            let next = |c: &Change| c.there && replaces(&c.path, &copy.path);
            copy.replaced || saved && !changes.iter().any(next)
        };
        let settled = self.gone.extract_if(.., free);
        settled.map(|copy| copy.path).collect()
    }

    /// Whether a file that `which` names is only in memory as it is here.
    pub(crate) fn wait_for(&self, which: impl Fn(&Path) -> bool) -> bool {
        self.changes.iter().any(|c| c.there && which(&c.path))
    }

    /// Why the browser has refused a file, until it has taken all of them.
    pub(crate) fn refusal(&self) -> Option<&str> {
        let refused = self.changes.iter().any(|c| c.refused || c.again);
        refused.then_some(self.error.as_str())
    }
}

#[cfg(test)]
#[path = "../../tests/web_writes.rs"]
mod tests;
