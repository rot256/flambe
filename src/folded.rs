use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldedStack {
    pub frames: Vec<String>,
    pub samples: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldedStacks {
    pub stacks: Vec<FoldedStack>,
}

impl FoldedStacks {
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = fs::read_to_string(path)
            .with_context(|| format!("unable to read {}", path.display()))?;
        Ok(Self::from_folded_text(&text))
    }

    pub fn write_to_path(&self, path: impl Into<PathBuf>) -> Result<()> {
        let path = path.into();
        fs::write(&path, self.to_folded_text())
            .with_context(|| format!("unable to write {}", path.display()))
    }

    #[must_use]
    pub fn from_folded_text(text: &str) -> Self {
        let stacks = text
            .lines()
            .filter_map(|line| parse_folded_line(line).ok())
            .collect();
        Self { stacks }
    }

    #[must_use]
    pub fn to_folded_text(&self) -> String {
        self.stacks
            .iter()
            .map(|stack| format!("{} {}", stack.frames.join(";"), stack.samples))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn parse_folded_line(line: &str) -> Result<FoldedStack, FoldedParseError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err(FoldedParseError::Empty);
    }

    let Some((frames, samples)) = trimmed.rsplit_once(' ') else {
        return Err(FoldedParseError::MissingSamples);
    };

    let samples = samples
        .parse()
        .map_err(|_| FoldedParseError::InvalidSamples(samples.to_string()))?;
    let frames = frames
        .split(';')
        .filter(|frame| !frame.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    if frames.is_empty() {
        return Err(FoldedParseError::MissingFrames);
    }

    Ok(FoldedStack { frames, samples })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldedParseError {
    Empty,
    MissingFrames,
    MissingSamples,
    InvalidSamples(String),
}

#[cfg(test)]
mod tests {
    use super::{FoldedParseError, FoldedStacks, parse_folded_line};

    #[test]
    fn parses_folded_line() {
        let stack = parse_folded_line("main;work;leaf 42").expect("valid stack");
        assert_eq!(stack.frames, ["main", "work", "leaf"]);
        assert_eq!(stack.samples, 42);
    }

    #[test]
    fn rejects_malformed_folded_lines() {
        assert_eq!(parse_folded_line(""), Err(FoldedParseError::Empty));
        assert_eq!(
            parse_folded_line("main;leaf"),
            Err(FoldedParseError::MissingSamples)
        );
        assert_eq!(
            parse_folded_line("main;leaf nope"),
            Err(FoldedParseError::InvalidSamples("nope".to_string()))
        );
    }

    #[test]
    fn round_trips_folded_text() {
        let stacks = FoldedStacks::from_folded_text("main;hot 5\nmain;cold 1\n");
        assert_eq!(stacks.to_folded_text(), "main;hot 5\nmain;cold 1");
    }
}
