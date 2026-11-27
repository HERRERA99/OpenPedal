//! Bounded undo/redo history.

use std::collections::VecDeque;

/// Undo/redo stack of snapshots.
#[derive(Debug, Clone)]
pub struct UndoStack<T> {
    past: VecDeque<T>,
    future: Vec<T>,
    capacity: usize,
}

impl<T: Clone + PartialEq> UndoStack<T> {
    /// A stack keeping at most `capacity` undo steps (minimum 1).
    pub fn new(capacity: usize) -> Self {
        Self {
            past: VecDeque::new(),
            future: Vec::new(),
            capacity: capacity.max(1),
        }
    }

    /// Records `previous` before a change. Clears redo history. Consecutive
    /// identical snapshots are stored once.
    pub fn record(&mut self, previous: T) {
        if self.past.back() == Some(&previous) {
            return;
        }
        if self.past.len() == self.capacity {
            self.past.pop_front();
        }
        self.past.push_back(previous);
        self.future.clear();
    }

    /// Undoes: returns the state to restore, given the `current` one.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let prev = self.past.pop_back()?;
        self.future.push(current);
        Some(prev)
    }

    /// Redoes: returns the state to restore, given the `current` one.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.future.pop()?;
        self.past.push_back(current);
        Some(next)
    }

    /// Whether undo is possible.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether redo is possible.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_cycle() {
        let mut u = UndoStack::new(10);
        assert!(!u.can_undo() && !u.can_redo());
        u.record(1);
        u.record(2);
        assert_eq!(u.undo(3), Some(2));
        assert_eq!(u.undo(2), Some(1));
        assert_eq!(u.undo(1), None);
        assert_eq!(u.redo(1), Some(2));
        assert_eq!(u.redo(2), Some(3));
        assert_eq!(u.redo(3), None);
    }

    #[test]
    fn record_clears_redo_and_dedups() {
        let mut u = UndoStack::new(10);
        u.record(1);
        assert_eq!(u.undo(2), Some(1));
        assert!(u.can_redo());
        u.record(1);
        assert!(!u.can_redo());
        u.record(1);
        assert_eq!(u.undo(5), Some(1));
        assert!(!u.can_undo(), "duplicate snapshot stored once");
    }

    #[test]
    fn capacity_is_bounded() {
        let mut u = UndoStack::new(2);
        for i in 0..5 {
            u.record(i);
        }
        assert_eq!(u.undo(9), Some(4));
        assert_eq!(u.undo(4), Some(3));
        assert_eq!(u.undo(3), None);
        let mut z = UndoStack::new(0);
        z.record(1);
        assert!(z.can_undo(), "capacity is at least 1");
    }
}
