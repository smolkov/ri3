//! Where a startup program's first window opens, and whether it floats.
//!
//! When ri3 starts a `[[startup]]` program with a `workspace` or
//! `floating`, it records the process id here. A new window's client process, or one of its
//! ancestors, is matched against these records; the first match places
//! that window and is then forgotten, so later windows open as usual.

/// Startup programs still waiting for their first window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placements {
    pending: Vec<(u32, Launch)>,
}

pub use crate::rules::Launch;

/// Processes deeper than this are not followed up to their ancestors.
pub const MAX_DEPTH: usize = 64;

impl Placements {
    /// Program `pid` was started with `launch`.
    pub fn add(&mut self, pid: u32, launch: Launch) {
        self.pending.push((pid, launch));
    }

    /// The launch settings for a window from a process whose `lineage` is given
    /// (the process first, then its parent, and so on). A match is used up.
    pub fn take(&mut self, lineage: impl IntoIterator<Item = u32>) -> Option<Launch> {
        for pid in lineage.into_iter().take(MAX_DEPTH) {
            if let Some(i) = self.pending.iter().position(|&(p, _)| p == pid) {
                return Some(self.pending.remove(i).1);
            }
        }
        None
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// The parent process id from the text of `/proc/<pid>/stat`. The process
/// name may hold spaces and brackets, so fields are read after the last `)`.
pub fn parent_from_stat(stat: &str) -> Option<u32> {
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_window_of_a_program_or_its_children_is_placed() {
        let on = |n| Launch {
            workspace: Some(n),
            floating: false,
        };
        let mut p = Placements::default();
        p.add(100, on(2));
        p.add(200, on(9));
        // A window from 300, a child of the shell 200.
        assert_eq!(p.take([300, 200, 1]), Some(on(9)));
        // Used up: its second window opens as usual.
        assert_eq!(p.take([300, 200, 1]), None);
        assert_eq!(p.take([555, 1]), None);
        assert_eq!(p.take([100]), Some(on(2)));
        assert!(p.is_empty());
    }

    #[test]
    fn parent_from_proc_stat() {
        assert_eq!(
            parent_from_stat("1234 (foot) S 1200 1234 1234 0"),
            Some(1200)
        );
        assert_eq!(parent_from_stat("77 (a) b (c) S 5 77 77"), Some(5));
        assert_eq!(parent_from_stat("garbage"), None);
    }
}
