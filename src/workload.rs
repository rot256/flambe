#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workload {
    pub command: Vec<String>,
    pub metadata: WorkloadMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkloadMetadata {
    pub source: WorkloadSource,
    pub command_display: String,
    pub cargo: Option<CargoWorkloadMetadata>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkloadSource {
    Cargo,
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CargoWorkloadMetadata {
    pub package: String,
    pub target: String,
    pub kind: Vec<String>,
    pub profile: String,
    pub features: Option<String>,
    pub no_default_features: bool,
    pub manifest_path: Option<String>,
    pub target_triple: Option<String>,
}

impl Workload {
    #[must_use]
    pub fn command_for_display(command: &[String]) -> String {
        command.join(" ")
    }
}
