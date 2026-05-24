use anyhow::Result;

use crate::{cli::ProfileOptions, folded::FoldedStacks, workload::Workload};

pub trait ProfilerBackend {
    fn profile(&self, workload: Workload, options: &ProfileOptions) -> Result<FoldedStacks>;
}
