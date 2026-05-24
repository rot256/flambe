use anyhow::Result;

use crate::{cli::ProfileOptions, folded::FoldedStacks, workload::WorkloadMetadata};

pub fn write_report(
    _stacks: &FoldedStacks,
    _metadata: &WorkloadMetadata,
    _options: &ProfileOptions,
) -> Result<()> {
    todo!("text report rendering is implemented in a later commit")
}
