#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workload {
    pub command: Vec<String>,
    pub metadata: WorkloadMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkloadMetadata {
    pub source: WorkloadSource,
    pub command_display: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkloadSource {
    Cargo,
    Command,
}
