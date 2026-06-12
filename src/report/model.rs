use std::collections::{BTreeMap, BTreeSet};

use crate::folded::{FoldedStack, FoldedStacks};

#[derive(Debug)]
pub(crate) struct ProfileModel {
    pub(crate) total_samples: u64,
    pub(crate) unique_stacks: usize,
    pub(crate) max_depth: usize,
    pub(crate) unknown_frames: usize,
    pub(crate) root: CallTreeNode,
    /// Per-leaf self-sample totals; the count is stored in
    /// [`FrameTotal::inclusive_samples`] (the sort key).
    pub(crate) self_frames: Vec<FrameTotal>,
    pub(crate) inclusive_frames: Vec<FrameTotal>,
    pub(crate) sorted_stacks: Vec<FoldedStack>,
}

impl ProfileModel {
    pub(crate) fn from_stacks(stacks: &FoldedStacks) -> Self {
        let total_samples = stacks.stacks.iter().map(|stack| stack.samples).sum();
        let unique_stacks = stacks.stacks.len();
        let max_depth = stacks
            .stacks
            .iter()
            .map(|stack| stack.frames.len())
            .max()
            .unwrap_or_default();
        let unknown_frames = stacks
            .stacks
            .iter()
            .flat_map(|stack| stack.frames.iter())
            .filter(|frame| is_unknown_frame(frame))
            .count();

        let mut root = CallTreeNode::root();
        let mut self_frames = BTreeMap::<String, u64>::new();
        let mut inclusive_frames = BTreeMap::<String, u64>::new();

        for stack in &stacks.stacks {
            root.add_stack(stack);

            if let Some(leaf) = stack.frames.last() {
                *self_frames.entry(leaf.clone()).or_default() += stack.samples;
            }

            let unique_frames = stack.frames.iter().collect::<BTreeSet<_>>();
            for frame in unique_frames {
                *inclusive_frames.entry(frame.clone()).or_default() += stack.samples;
            }
        }

        let mut sorted_stacks = stacks.stacks.clone();
        sorted_stacks.sort_by(|left, right| {
            right
                .samples
                .cmp(&left.samples)
                .then_with(|| left.frames.cmp(&right.frames))
        });

        Self {
            total_samples,
            unique_stacks,
            max_depth,
            unknown_frames,
            root,
            self_frames: sorted_frame_totals(self_frames),
            inclusive_frames: sorted_frame_totals(inclusive_frames),
            sorted_stacks,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CallTreeNode {
    pub(crate) frame: Option<String>,
    pub(crate) samples: u64,
    pub(crate) self_samples: u64,
    pub(crate) children: BTreeMap<String, CallTreeNode>,
}

impl CallTreeNode {
    pub(crate) fn root() -> Self {
        Self {
            frame: None,
            samples: 0,
            self_samples: 0,
            children: BTreeMap::new(),
        }
    }

    fn child(frame: String) -> Self {
        Self {
            frame: Some(frame),
            samples: 0,
            self_samples: 0,
            children: BTreeMap::new(),
        }
    }

    pub(crate) fn add_stack(&mut self, stack: &FoldedStack) {
        self.samples += stack.samples;
        let mut node = self;
        for frame in &stack.frames {
            node = node
                .children
                .entry(frame.clone())
                .or_insert_with(|| Self::child(frame.clone()));
            node.samples += stack.samples;
        }
        node.self_samples += stack.samples;
    }

    pub(crate) fn sorted_children(&self) -> Vec<&CallTreeNode> {
        let mut children = self.children.values().collect::<Vec<_>>();
        children.sort_by(|left, right| {
            right
                .samples
                .cmp(&left.samples)
                .then_with(|| left.frame.cmp(&right.frame))
        });
        children
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrameTotal {
    pub(crate) name: String,
    pub(crate) inclusive_samples: u64,
    pub(crate) self_samples: u64,
    pub(crate) path_count: usize,
}

pub(crate) fn sorted_frame_totals(frames: BTreeMap<String, u64>) -> Vec<FrameTotal> {
    let mut totals = frames
        .into_iter()
        .map(|(name, inclusive_samples)| FrameTotal {
            name,
            inclusive_samples,
            self_samples: 0,
            path_count: 0,
        })
        .collect::<Vec<_>>();
    sort_frame_totals(&mut totals);
    totals
}

pub(crate) fn sort_frame_totals(totals: &mut [FrameTotal]) {
    totals.sort_by(|left, right| {
        right
            .inclusive_samples
            .cmp(&left.inclusive_samples)
            .then_with(|| right.self_samples.cmp(&left.self_samples))
            .then_with(|| left.name.cmp(&right.name))
    });
}

pub(crate) fn matching_function_totals(
    stacks: &FoldedStacks,
    pattern: &str,
    exact: bool,
) -> Vec<FrameTotal> {
    let mut inclusive = BTreeMap::<String, u64>::new();
    let mut self_samples = BTreeMap::<String, u64>::new();
    let mut path_counts = BTreeMap::<String, usize>::new();

    for stack in &stacks.stacks {
        let matching_frames = stack
            .frames
            .iter()
            .filter(|frame| matches_text(frame, pattern, exact))
            .collect::<BTreeSet<_>>();
        for frame in matching_frames {
            *inclusive.entry(frame.clone()).or_default() += stack.samples;
            *path_counts.entry(frame.clone()).or_default() += 1;
        }

        if let Some(leaf) = stack.frames.last()
            && matches_text(leaf, pattern, exact)
        {
            *self_samples.entry(leaf.clone()).or_default() += stack.samples;
        }
    }

    inclusive
        .into_iter()
        .map(|(name, inclusive_samples)| FrameTotal {
            self_samples: self_samples.get(&name).copied().unwrap_or_default(),
            path_count: path_counts.get(&name).copied().unwrap_or_default(),
            name,
            inclusive_samples,
        })
        .collect()
}

pub(crate) fn self_by_name(model: &ProfileModel) -> BTreeMap<String, u64> {
    model
        .self_frames
        .iter()
        .map(|frame| (frame.name.clone(), frame.inclusive_samples))
        .collect()
}

pub(crate) fn matches_text(value: &str, pattern: &str, exact: bool) -> bool {
    if exact {
        value == pattern
    } else {
        value.contains(pattern)
    }
}

pub(crate) fn percent(samples: u64, total_samples: u64) -> f64 {
    if total_samples == 0 {
        return 0.0;
    }
    samples as f64 * 100.0 / total_samples as f64
}

pub(crate) fn is_unknown_frame(frame: &str) -> bool {
    let lower = frame.to_ascii_lowercase();
    frame == "??" || lower.contains("unknown")
}
