use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::foreign::{Generated, explain_build_error};

const LOCK_NAME: &str = "xe.lock";
const MAX_BUILD_FOLDERS: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Libraries {
    pub root: PathBuf,
    pub crates: Vec<(String, String)>,
    pub c_names: Vec<String>,
    pub c_folders: Vec<PathBuf>,
}

fn valid_crate_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn valid_c_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
}

fn crate_setting(name: &str, value: &toml::Value) -> Result<String, String> {
    match value {
        toml::Value::String(version) => Ok(format!("{version:?}")),
        toml::Value::Table(table) => {
            let known = ["version", "features", "default-features"];
            if let Some(unknown) = table.keys().find(|key| !known.contains(&key.as_str())) {
                return Err(format!("unknown setting '{unknown}' for '{name}' in [rust]; the settings are {}", known.join(", ")));
            }
            if !table.get("version").is_some_and(toml::Value::is_str) {
                return Err(format!("'{name}' in [rust] needs a version, like {{ version = \"1\" }}"));
            }
            let mut parts = Vec::new();
            for (key, value) in table {
                let text = match value {
                    toml::Value::String(text) if key == "version" => format!("{text:?}"),
                    toml::Value::Boolean(flag) if key == "default-features" => flag.to_string(),
                    toml::Value::Array(items) if key == "features" && items.iter().all(toml::Value::is_str) => {
                        let items: Vec<String> = items.iter().filter_map(toml::Value::as_str).map(|item| format!("{item:?}")).collect();
                        format!("[{}]", items.join(", "))
                    }
                    _ => return Err(format!("'{key}' of '{name}' in [rust] has the wrong kind of value")),
                };
                parts.push(format!("{key} = {text}"));
            }
            Ok(format!("{{ {} }}", parts.join(", ")))
        }
        _ => Err(format!("'{name}' in [rust] needs a version in quotes, like \"1\"")),
    }
}

fn texts(table: &toml::Table, key: &str) -> Result<Vec<String>, String> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(items)) if items.iter().all(toml::Value::is_str) => {
            Ok(items.iter().filter_map(toml::Value::as_str).map(str::to_string).collect())
        }
        Some(_) => Err(format!("'{key}' in [c] must be a list of texts, like [\"m\"]")),
    }
}

impl Libraries {
    pub fn read(table: &toml::Table, root: &Path) -> Result<Libraries, String> {
        let section = |name: &str| match table.get(name) {
            None => Ok(toml::Table::new()),
            Some(toml::Value::Table(section)) => Ok(section.clone()),
            Some(_) => Err(format!("[{name}] must be a section")),
        };
        let mut crates = Vec::new();
        for (name, value) in &section("rust")? {
            if !valid_crate_name(name) {
                return Err(format!("'{name}' in [rust] is not a valid library name"));
            }
            crates.push((name.clone(), crate_setting(name, value)?));
        }
        let c = section("c")?;
        if let Some(unknown) = c.keys().find(|key| !["libraries", "folders"].contains(&key.as_str())) {
            return Err(format!("unknown setting '{unknown}' in [c]; the settings are libraries, folders"));
        }
        let c_names = texts(&c, "libraries")?;
        if let Some(wrong) = c_names.iter().find(|name| !valid_c_name(name)) {
            return Err(format!("'{wrong}' in [c] is not a valid library name"));
        }
        let c_folders = texts(&c, "folders")?.iter().map(|folder| root.join(folder)).collect();
        Ok(Libraries { root: root.to_path_buf(), crates, c_names, c_folders })
    }

    pub fn of(program: &Generated) -> Result<Libraries, String> {
        if program.files.is_empty() {
            return Ok(Libraries::default());
        }
        crate::project::libraries(&program.entry)
    }

    pub fn identity(&self) -> String {
        let lock = match self.crates.is_empty() {
            true => String::new(),
            false => fs::read_to_string(self.root.join(LOCK_NAME)).unwrap_or_default(),
        };
        format!("{:?}{:?}{:?}{:?}{lock}", self.crates, self.c_names, self.c_folders, self.c_files())
    }

    fn c_files(&self) -> Vec<(PathBuf, u64, Option<std::time::SystemTime>)> {
        let mut files: Vec<_> = self
            .c_folders
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten())
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let stem = name.split('.').next().unwrap_or_default();
                self.c_names.iter().any(|known| stem == known || stem.strip_prefix("lib") == Some(known))
            })
            .filter_map(|entry| {
                let about = fs::metadata(entry.path()).ok()?;
                Some((entry.path(), about.len(), about.modified().ok()))
            })
            .collect();
        files.sort();
        files
    }

    pub fn link_arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        for folder in &self.c_folders {
            arguments.extend(["-L".to_string(), folder.display().to_string()]);
            if cfg!(unix) {
                arguments.extend(["-C".to_string(), format!("link-arg=-Wl,-rpath,{}", folder.display())]);
            }
        }
        for name in &self.c_names {
            arguments.extend(["-l".to_string(), name.clone()]);
        }
        arguments
    }

    fn manifest(&self, level: &str) -> String {
        let crates: String = self.crates.iter().map(|(name, value)| format!("{name} = {value}\n")).collect();
        format!(
            "[package]\nname = \"xe-program\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n\n[profile.release]\nopt-level = {level}\n\n[dependencies]\n{crates}"
        )
    }
}

fn cargo_beside(rustc: &Path) -> PathBuf {
    let beside = rustc.with_file_name(if cfg!(windows) { "cargo.exe" } else { "cargo" });
    if rustc.components().count() > 1 && beside.is_file() { beside } else { PathBuf::from("cargo") }
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if fs::read_to_string(path).is_ok_and(|known| known == text) {
        return Ok(());
    }
    fs::write(path, text).map_err(|e| format!("cannot write '{}': {e}", path.display()))
}

fn busy_file(folder: &Path) -> PathBuf {
    folder.with_extension("lock")
}

pub fn cargo_build(
    rustc: &Path,
    program: &Generated,
    libraries: &Libraries,
    folder: &Path,
    output: &Path,
    level: &str,
) -> Result<(), String> {
    let guard = fs::File::create(busy_file(folder)).map_err(|e| format!("cannot use '{}': {e}", folder.display()))?;
    guard.lock().map_err(|e| format!("cannot use '{}': {e}", folder.display()))?;
    let _ = guard.set_modified(std::time::SystemTime::now());
    let sources = folder.join("src");
    fs::create_dir_all(&sources).map_err(|e| format!("cannot create '{}': {e}", sources.display()))?;

    write_if_changed(&folder.join("Cargo.toml"), &libraries.manifest(level))?;
    write_if_changed(&sources.join("main.rs"), &program.code)?;
    for file in &program.files {
        write_if_changed(&sources.join(file.file_name()), &file.code())?;
    }
    let pinned = libraries.root.join(LOCK_NAME);
    let lock = folder.join("Cargo.lock");
    match fs::read_to_string(&pinned) {
        Ok(text) => write_if_changed(&lock, &text)?,
        Err(_) => drop(fs::remove_file(&lock)),
    }

    let target = folder.join("target");
    if !target.exists() && std::io::stderr().is_terminal() {
        eprintln!("Building the libraries of this project (only the first build takes this long)...");
    }
    let mut command = Command::new(cargo_beside(rustc));
    command
        .current_dir(folder)
        .args(["rustc", "--release", "--quiet", "--color", "never", "--message-format", "json-render-diagnostics", "--target-dir"])
        .arg(&target)
        .arg("--")
        .args(libraries.link_arguments())
        .args(["--cfg".to_string(), format!("xe_c_files={:?}", format!("{:?}", libraries.c_files()))])
        .env("RUSTC", rustc)
        .env("RUST_MIN_STACK", "1073741824");
    for name in ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_TARGET", "CARGO_TARGET_DIR"] {
        command.env_remove(name);
    }
    let built = command.output().map_err(|e| {
        format!("Error: cannot start cargo, which comes with Rust and fetches the libraries in xe.toml: {e}\nInstall Rust from https://rustup.rs and try again.")
    })?;
    let messages = String::from_utf8_lossy(&built.stderr);
    if !built.status.success() {
        let from_code = program.files.iter().any(|file| messages.contains(&file.module)) || messages.contains("could not compile `xe-program`");
        return Err(match from_code {
            true => explain_build_error(program, &folder.display().to_string(), &messages),
            false => {
                let kept: Vec<&str> = messages.lines().filter(|line| !line.contains("`xe-program v0.0.0")).collect();
                format!("Error: the libraries in xe.toml could not be built\n{}", kept.join("\n").trim_end())
            }
        });
    }
    if let Ok(text) = fs::read_to_string(&lock)
        && let Err(problem) = write_if_changed(&pinned, &text)
    {
        eprintln!("Warning: {problem}; the library versions are not pinned");
    }
    let executable = String::from_utf8_lossy(&built.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|message| message.get("executable")?.as_str().map(PathBuf::from))
        .next_back()
        .ok_or_else(|| "Error: cargo did not say where it put the program".to_string())?;
    fs::copy(&executable, output).map(|_| ()).map_err(|e| format!("Error writing '{}': {e}", output.display()))
}

pub fn prune(builds: &Path, used: &Path) {
    let Ok(entries) = fs::read_dir(builds) else {
        return;
    };
    let mut folders: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|folder| folder != used && folder.is_dir())
        .filter_map(|folder| Some((busy_file(&folder).metadata().ok()?.modified().ok()?, folder)))
        .collect();
    folders.sort();
    for (_, folder) in folders.iter().rev().skip(MAX_BUILD_FOLDERS - 1) {
        if let Ok(guard) = fs::File::options().write(true).open(busy_file(folder))
            && guard.try_lock().is_ok()
        {
            let _ = fs::remove_dir_all(folder);
        }
    }
}
