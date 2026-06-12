use anyhow::{Context, Result, bail};

use crate::{cli::CaptureOptions, folded::FoldedStacks, workload::Workload};

pub trait ProfilerBackend {
    fn profile(&self, workload: Workload, options: &CaptureOptions) -> Result<FoldedStacks>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultBackend;

#[must_use]
pub fn default_backend() -> DefaultBackend {
    DefaultBackend
}

impl ProfilerBackend for DefaultBackend {
    fn profile(&self, workload: Workload, options: &CaptureOptions) -> Result<FoldedStacks> {
        profile_with_default_backend(workload, options)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct XctraceBackend;

impl ProfilerBackend for XctraceBackend {
    fn profile(&self, workload: Workload, options: &CaptureOptions) -> Result<FoldedStacks> {
        profile_with_xctrace(workload, options)
    }
}

#[cfg(target_os = "macos")]
fn profile_with_default_backend(
    workload: Workload,
    options: &CaptureOptions,
) -> Result<FoldedStacks> {
    profile_with_xctrace(workload, options)
}

#[cfg(target_os = "linux")]
fn profile_with_default_backend(
    workload: Workload,
    options: &CaptureOptions,
) -> Result<FoldedStacks> {
    linux::profile_with_perf(workload, options)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn profile_with_default_backend(
    _workload: Workload,
    _options: &CaptureOptions,
) -> Result<FoldedStacks> {
    bail!("flambe only supports macOS xctrace and Linux perf backends")
}

#[cfg(target_os = "macos")]
fn profile_with_xctrace(workload: Workload, options: &CaptureOptions) -> Result<FoldedStacks> {
    macos::profile_with_xctrace(workload, options)
}

#[cfg(not(target_os = "macos"))]
fn profile_with_xctrace(_workload: Workload, _options: &CaptureOptions) -> Result<FoldedStacks> {
    bail!("flambe v1 only supports the xctrace backend on macOS")
}

pub fn apply_post_process(stacks: &str, command: Option<&str>) -> Result<String> {
    let Some(command) = command else {
        return Ok(stacks.to_string());
    };

    let command_vec = shlex::split(command)
        .ok_or_else(|| anyhow::anyhow!("unable to parse post-process command"))?;
    let Some(program) = command_vec.first() else {
        bail!("empty post-process command");
    };

    let mut child = std::process::Command::new(program)
        .args(command_vec.get(1..).unwrap_or(&[]))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("unable to execute post-process command {command_vec:?}"))?;

    let mut stdin = child
        .stdin
        .take()
        .context("unable to capture post-process stdin")?;
    let mut stdout = child
        .stdout
        .take()
        .context("unable to capture post-process stdout")?;

    let reader = std::thread::spawn(move || -> Result<Vec<u8>> {
        let mut output = Vec::new();
        use std::io::Read as _;
        stdout
            .read_to_end(&mut output)
            .context("unable to read post-process stdout")?;
        Ok(output)
    });

    use std::io::Write as _;
    stdin
        .write_all(stacks.as_bytes())
        .context("unable to write folded stacks to post-process stdin")?;
    drop(stdin);

    anyhow::ensure!(
        child.wait()?.success(),
        "post-process exited with a non-zero status"
    );

    let output = reader
        .join()
        .map_err(|_| anyhow::anyhow!("post-process stdout reader panicked"))??;
    String::from_utf8(output).context("post-process output was not UTF-8")
}

/// Directory where raw profiler artifacts are kept with --keep-raw.
pub const RAW_ARTIFACT_DIR: &str = ".flambe";

/// Holds backend artifacts either in a temporary directory (removed on drop)
/// or in the persistent [`RAW_ARTIFACT_DIR`] when --keep-raw is set.
#[cfg(any(target_os = "macos", target_os = "linux"))]
struct ArtifactDir {
    _tempdir: Option<tempfile::TempDir>,
    dir: std::path::PathBuf,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl ArtifactDir {
    fn new(keep_raw: bool) -> Result<Self> {
        if keep_raw {
            let dir = std::path::PathBuf::from(RAW_ARTIFACT_DIR);
            std::fs::create_dir_all(&dir).with_context(|| {
                format!("unable to create {RAW_ARTIFACT_DIR} artifact directory")
            })?;
            return Ok(Self {
                _tempdir: None,
                dir,
            });
        }

        let tempdir =
            tempfile::tempdir().context("unable to create temporary profile directory")?;
        let dir = tempdir.path().to_path_buf();
        Ok(Self {
            _tempdir: Some(tempdir),
            dir,
        })
    }

    fn join(&self, file_name: &str) -> std::path::PathBuf {
        self.dir.join(file_name)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        borrow::Cow,
        env, fs,
        io::{BufRead, BufReader, BufWriter, Cursor, Error, ErrorKind, Write},
        path::Path,
        process::{Command, ExitStatus},
    };

    use anyhow::{Context, Result, bail};
    use inferno::{collapse::Collapse, collapse::xctrace::Folder};
    use quick_xml::events::Event;
    use rustc_demangle::try_demangle;

    use crate::{
        backend::{ArtifactDir, apply_post_process},
        cli::CaptureOptions,
        folded::FoldedStacks,
        workload::Workload,
    };

    pub fn profile_with_xctrace(
        workload: Workload,
        options: &CaptureOptions,
    ) -> Result<FoldedStacks> {
        if options.frequency.is_some() && options.frequency() != 997 {
            bail!("xctrace does not support custom sampling frequency");
        }
        if options.event.is_some() {
            bail!("--event is only supported by the Linux perf backend");
        }
        if options.no_inline {
            bail!("--no-inline is only supported by the Linux perf backend");
        }

        let artifacts = ArtifactDir::new(options.keep_raw)?;
        let trace_file = artifacts.join("profile.trace");
        let xml_file = artifacts.join("time-profile.xml");
        let folded_file = artifacts.join("stacks.folded");

        record(&workload.command, options, &trace_file)?;
        let exported = export(&trace_file)?;

        if options.keep_raw {
            fs::write(&xml_file, &exported)
                .with_context(|| format!("unable to write {}", xml_file.display()))?;
        }

        let demangled =
            demangle_xctrace_xml(&exported).context("unable to demangle xctrace XML")?;
        let folded = collapse_xctrace_xml(&demangled)?;
        let folded = apply_post_process(&folded, options.post_process.as_deref())?;

        if options.keep_raw {
            fs::write(&folded_file, folded.as_bytes())
                .with_context(|| format!("unable to write {}", folded_file.display()))?;
        }

        Ok(FoldedStacks::from_folded_text(&folded))
    }

    fn record(command: &[String], options: &CaptureOptions, trace_file: &Path) -> Result<()> {
        let mut cmd = xctrace_command();
        cmd.arg("record")
            .arg("--template")
            .arg("Time Profiler")
            .arg("--output")
            .arg(trace_file)
            .arg("--target-stdout")
            .arg("-")
            .arg("--launch");

        if let Some(time_limit) = &options.time_limit {
            cmd.arg("--time-limit").arg(time_limit);
        }

        cmd.arg("--").args(command);
        run_xctrace(cmd, options.verbose, "xctrace record")
    }

    fn export(trace_file: &Path) -> Result<Vec<u8>> {
        let output = xctrace_command()
            .arg("export")
            .arg("--input")
            .arg(trace_file)
            .arg("--xpath")
            .arg(r#"/trace-toc/*/data/table[@schema="time-profile"]"#)
            .output()
            .context("failed to run xctrace export")?;

        if !output.status.success() {
            bail!(
                "xctrace export failed with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }

        Ok(output.stdout)
    }

    fn run_xctrace(mut cmd: Command, verbose: bool, name: &str) -> Result<()> {
        if verbose {
            eprintln!("backend command: {cmd:?}");
        }

        let status = cmd
            .status()
            .with_context(|| format!("failed to run {name}"))?;
        if status.success() || interrupted_xctrace(status) {
            return Ok(());
        }

        bail!("{name} failed with status {status}")
    }

    /// Exit code xctrace returns when recording stops early (Ctrl-C or
    /// --time-limit expiry); the recorded trace is still valid.
    const XCTRACE_INTERRUPTED_EXIT_CODE: i32 = 54;

    fn interrupted_xctrace(status: ExitStatus) -> bool {
        status.code() == Some(XCTRACE_INTERRUPTED_EXIT_CODE)
    }

    fn xctrace_command() -> Command {
        if let Ok(path) = env::var("XCTRACE") {
            return Command::new(path);
        }

        let mut command = Command::new("xcrun");
        command.arg("xctrace");
        command
    }

    fn collapse_xctrace_xml(xml: &[u8]) -> Result<String> {
        let reader = BufReader::new(xml);
        let mut collapsed = Vec::new();
        let writer = BufWriter::new(&mut collapsed);
        let mut folder = Folder::default();
        folder
            .collapse(reader, writer)
            .context("unable to collapse xctrace XML")?;
        String::from_utf8(collapsed).context("collapsed stacks were not UTF-8")
    }

    fn demangle_xctrace_xml(input: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut output = Vec::new();
        demangle_stream(&mut Cursor::new(input), &mut output)?;
        Ok(output)
    }

    fn demangle_stream<R: BufRead, W: Write>(input: &mut R, output: &mut W) -> std::io::Result<()> {
        let mut reader = quick_xml::Reader::from_reader(input);
        let mut writer = quick_xml::Writer::new(output);
        let mut buf = Vec::new();

        loop {
            buf.clear();
            let start = match reader.read_event_into(&mut buf) {
                Ok(Event::Eof) => break,
                Ok(Event::Start(start)) => start,
                Ok(event) => {
                    writer.write_event(event)?;
                    continue;
                }
                Err(err) => return Err(Error::new(ErrorKind::InvalidData, err)),
            };

            let mut new = start.clone();
            new.clear_attributes();

            for attr in start.attributes() {
                let mut attr = attr.map_err(|err| Error::new(ErrorKind::InvalidData, err))?;
                let mangled = String::from_utf8_lossy(attr.value.as_ref());

                if let Ok(demangled) = try_demangle(&mangled) {
                    let demangled = format!("{demangled:#}");
                    attr.value = match quick_xml::escape::escape(demangled) {
                        Cow::Borrowed(value) => Cow::Borrowed(value.as_bytes()),
                        Cow::Owned(value) => Cow::Owned(value.into_bytes()),
                    };
                }

                new.push_attribute(attr);
            }

            writer.write_event(Event::Start(new))?;
        }

        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub mod linux {
    use std::{
        env, fs,
        io::{BufReader, BufWriter, Cursor},
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };

    use anyhow::{Context, Result, bail};
    use inferno::{
        collapse::Collapse,
        collapse::perf::{Folder, Options as CollapseOptions},
    };
    use rustc_demangle::demangle_stream;

    use crate::{
        backend::{ArtifactDir, apply_post_process},
        cli::CaptureOptions,
        folded::FoldedStacks,
        workload::Workload,
    };

    pub fn profile_with_perf(workload: Workload, options: &CaptureOptions) -> Result<FoldedStacks> {
        if options.time_limit.is_some() {
            bail!("--time-limit is only supported by the macOS xctrace backend");
        }

        let perf = perf_command()?;
        let artifacts = ArtifactDir::new(options.keep_raw)?;
        let perf_data = artifacts.join("perf.data");
        let script_file = artifacts.join("perf-script.txt");
        let folded_file = artifacts.join("stacks.folded");

        record(&perf, &workload.command, options, &perf_data)?;
        let script = script(&perf, options, &perf_data)?;

        if options.keep_raw {
            fs::write(&script_file, &script)
                .with_context(|| format!("unable to write {}", script_file.display()))?;
        }

        let folded = collapse_perf_script(&script)?;
        let folded = apply_post_process(&folded, options.post_process.as_deref())?;

        if options.keep_raw {
            fs::write(&folded_file, folded.as_bytes())
                .with_context(|| format!("unable to write {}", folded_file.display()))?;
        }

        Ok(FoldedStacks::from_folded_text(&folded))
    }

    fn record(
        perf: &Path,
        command: &[String],
        options: &CaptureOptions,
        perf_data: &Path,
    ) -> Result<()> {
        let mut cmd = Command::new(perf);
        cmd.args(perf_record_args(options, perf_data))
            .arg("--")
            .args(command);
        if options.verbose {
            eprintln!("backend command: {cmd:?}");
        }

        let status = cmd.status().context("failed to run perf record")?;
        if !status.success() {
            bail!("perf record failed with status {status}");
        }
        Ok(())
    }

    fn script(perf: &Path, options: &CaptureOptions, perf_data: &Path) -> Result<Vec<u8>> {
        let mut cmd = Command::new(perf);
        cmd.arg("script").arg("--force");
        if options.no_inline {
            cmd.arg("--no-inline");
        }
        cmd.arg("-i").arg(perf_data);

        if options.verbose {
            eprintln!("backend command: {cmd:?}");
        }

        let output = cmd.output().context("failed to run perf script")?;
        if !output.status.success() {
            bail!(
                "perf script failed with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(output.stdout)
    }

    #[must_use]
    pub fn perf_record_args(options: &CaptureOptions, perf_data: &Path) -> Vec<String> {
        let mut args = vec![
            "record".to_string(),
            "-F".to_string(),
            options.frequency().to_string(),
            "--call-graph".to_string(),
            "dwarf,64000".to_string(),
            "-g".to_string(),
        ];
        if let Some(event) = &options.event {
            args.push("-e".to_string());
            args.push(event.clone());
        }
        args.push("-o".to_string());
        args.push(perf_data.display().to_string());
        args
    }

    fn collapse_perf_script(script: &[u8]) -> Result<String> {
        let mut demangled = Vec::new();
        demangle_stream(
            &mut BufReader::new(Cursor::new(script)),
            &mut demangled,
            false,
        )
        .context("unable to demangle perf script output")?;

        let reader = BufReader::new(&*demangled);
        let mut collapsed = Vec::new();
        let writer = BufWriter::new(&mut collapsed);
        let collapse_options = CollapseOptions::default();
        let mut folder = Folder::from(collapse_options);
        folder
            .collapse(reader, writer)
            .context("unable to collapse perf script output")?;
        String::from_utf8(collapsed).context("collapsed stacks were not UTF-8")
    }

    fn perf_command() -> Result<PathBuf> {
        if let Ok(path) = env::var("PERF") {
            return Ok(PathBuf::from(path));
        }

        let available = Command::new("perf")
            .arg("--version")
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);

        if !available {
            bail!("perf is not installed or not present in PATH");
        }

        Ok(PathBuf::from("perf"))
    }

    #[cfg(test)]
    mod tests {
        use std::path::Path;

        use crate::cli::CaptureOptions;

        use super::perf_record_args;

        fn options() -> CaptureOptions {
            CaptureOptions {
                output: "flambe.folded".into(),
                time_limit: None,
                frequency: Some(123),
                event: Some("cpu-clock".to_string()),
                no_inline: true,
                keep_raw: false,
                verbose: false,
                post_process: None,
            }
        }

        #[test]
        fn builds_perf_record_args() {
            let args = perf_record_args(&options(), Path::new("/tmp/perf.data"));
            assert_eq!(
                args,
                [
                    "record",
                    "-F",
                    "123",
                    "--call-graph",
                    "dwarf,64000",
                    "-g",
                    "-e",
                    "cpu-clock",
                    "-o",
                    "/tmp/perf.data"
                ]
            );
        }
    }
}
