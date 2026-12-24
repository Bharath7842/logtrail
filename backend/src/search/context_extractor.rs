//! Streaming "N lines before and after", with overlapping windows merged.
use std::collections::VecDeque;

pub struct ContextExtractor<T> {
    before: usize,
    after: usize,
    ring: VecDeque<(u64, T)>,
    after_left: usize,
    last_emitted: Option<u64>,
    kept: usize,
    max_kept: usize,
    pub truncated: bool,
    blocks: Vec<Vec<(u64, bool, T)>>,
}

impl<T> ContextExtractor<T> {
    pub fn new(before: usize, after: usize, max_kept: usize) -> Self {
        Self {
            before,
            after,
            ring: VecDeque::new(),
            after_left: 0,
            last_emitted: None,
            kept: 0,
            max_kept,
            truncated: false,
            blocks: Vec::new(),
        }
    }

    fn emit(&mut self, no: u64, is_match: bool, item: T) {
        if self.kept >= self.max_kept {
            self.truncated = true;
            return;
        }
        let adjacent = self.last_emitted.is_some_and(|l| l + 1 == no);
        if !adjacent || self.blocks.is_empty() {
            self.blocks.push(Vec::new());
        }
        if let Some(block) = self.blocks.last_mut() {
            block.push((no, is_match, item));
        }
        self.last_emitted = Some(no);
        self.kept += 1;
    }

    /// Lines must arrive in order with increasing `no`.
    pub fn push(&mut self, no: u64, is_match: bool, item: T) {
        if is_match {
            while let Some((n, i)) = self.ring.pop_front() {
                self.emit(n, false, i);
            }
            self.emit(no, true, item);
            self.after_left = self.after;
        } else if self.after_left > 0 {
            self.after_left -= 1;
            self.emit(no, false, item);
        } else if self.before > 0 {
            if self.ring.len() == self.before {
                self.ring.pop_front();
            }
            self.ring.push_back((no, item));
        }
    }

    pub fn finish(self) -> Vec<Vec<(u64, bool, T)>> {
        self.blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(matches: &[u64], before: usize, after: usize) -> Vec<Vec<u64>> {
        let mut x = ContextExtractor::new(before, after, 1000);
        for n in 1..=20 {
            x.push(n, matches.contains(&n), ());
        }
        x.finish().iter().map(|b| b.iter().map(|l| l.0).collect()).collect()
    }

    #[test]
    fn windows_merge_without_repeating_lines() {
        assert_eq!(run(&[5, 7], 2, 2), vec![(3..=9).collect::<Vec<_>>()]);
        assert_eq!(run(&[3, 15], 2, 2), vec![(1..=5).collect::<Vec<_>>(), (13..=17).collect()]);
        assert_eq!(run(&[1, 20], 3, 0), vec![vec![1], (17..=20).collect()]);
        assert_eq!(run(&[5, 10], 2, 2), vec![(3..=12).collect::<Vec<_>>()]);
    }
}
