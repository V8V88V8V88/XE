mod ast;
mod builtins;
mod codegen;
mod compiler;
mod debug;
mod error;
mod foreign;
mod formatter;
mod lexer;
mod libraries;
mod lsp;
mod nesting;
mod optional;
mod parser;
mod project;
mod pruning;
mod semantic;

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use foreign::Generated;
use libraries::Libraries;
use compiler::{
    compile_path, CompilationFailure, CompileMode, CompiledProgram, TEST_BLOCK_VARIABLE, TEST_DONE_EXIT_CODE,
    TEST_DONE_VARIABLE,
};

fn print_usage() {
    eprintln!("XE Programming Language Compiler");
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  xe new <name>                  Start a project in a new folder");
    eprintln!("  xe compile <file.xe>           Compile and print generated Rust code");
    eprintln!("  xe compile <file.xe> -o <out>  Compile and build a native executable");
    eprintln!(
        "  xe install [-y] [--to <dir>]   Install the current XE binary into a local bin directory"
    );
    eprintln!("  xe run <file.xe> [args...]     Compile and run the program (builds are cached)");
    eprintln!("  xe run                         Run the project in this folder (the one with xe.toml)");
    eprintln!("  xe debug <file.xe> [args...]   Run the program step by step and look at its variables");
    eprintln!("  xe test [path]                 Run the test blocks and *_test.xe files under path (default: the project or .)");
    eprintln!("  xe fmt [--check] [paths...]    Format .xe files in place (default: .); --check only lists them");
    eprintln!("  xe fmt -                       Format standard input and print the result");
    eprintln!("  xe setup [-y]                  Check the Rust toolchain, installing or updating it if needed");
    eprintln!("  xe lsp                         Start the language server for editors (talks over standard input and output)");
    eprintln!("  xe debug-adapter               Start the debugger for editors (talks over standard input and output)");
    eprintln!("  xe update                      Check for updates and install the latest version");
    eprintln!("  xe help                        Show this help message");
    eprintln!("  xe --version, -v               Show the version of the compiler");
}

const MAX_SHOWN_ERRORS: usize = 10;
const MAX_REPEATED_LINES: usize = 5;

fn print_compile_error(failure: &CompilationFailure) {
    eprintln!("{}", compile_error_text(failure));
}

fn compile_error_text(failure: &CompilationFailure) -> String {
    let total = failure.errors.len();
    let mut lines = Vec::new();
    for (index, reported) in failure.errors.iter().take(MAX_SHOWN_ERRORS).enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.push(match failure.source_of(&reported.error) {
            Some(source) if !source.is_empty() => reported.error.render_with_source(source),
            _ => reported.error.to_string(),
        });
        if !reported.also_on.is_empty() {
            lines.push(repeated_lines(&reported.also_on));
        }
    }
    if total > MAX_SHOWN_ERRORS {
        lines.push(format!("\n{total} errors found, showing the first {MAX_SHOWN_ERRORS}"));
    } else if total > 1 {
        lines.push(format!("\n{total} errors found"));
    }
    lines.join("\n")
}

fn repeated_lines(lines: &[usize]) -> String {
    if let [line] = lines {
        return format!("Also on line {line}");
    }
    let shown = lines.iter().take(MAX_REPEATED_LINES).map(usize::to_string).collect::<Vec<_>>();
    match lines.len() - shown.len() {
        0 => format!("Also on lines {} and {}", shown[..shown.len() - 1].join(", "), shown[shown.len() - 1]),
        more => format!("Also on lines {} and {more} more", shown.join(", ")),
    }
}

fn clean_temp_dir(path: &std::path::Path) {
    let _ = fs::remove_dir_all(path);
}

fn private_dir_builder(recursive: bool) -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

fn create_private_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let base = env::temp_dir();
    let mut last = None;
    for attempt in 0..100u32 {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = base.join(format!("{prefix}_{}_{}_{}", std::process::id(), stamp, attempt));
        match private_dir_builder(false).create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let reason = last.map_or(String::new(), |e| e.to_string());
    Err(format!("Error creating temporary directory: {reason}"))
}

#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn cargo_bin_dir() -> Option<PathBuf> {
    if let Ok(cargo_home) = env::var("CARGO_HOME") {
        return Some(PathBuf::from(cargo_home).join("bin"));
    }

    if let Ok(home) = env::var("HOME") {
        return Some(PathBuf::from(home).join(".cargo").join("bin"));
    }

    #[cfg(windows)]
    if let Ok(profile) = env::var("USERPROFILE") {
        return Some(PathBuf::from(profile).join(".cargo").join("bin"));
    }

    None
}

fn command_available(program: &Path) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

const RELEASE_PUBLIC_KEY: &str = "RWScf3TYmTGsFhvLm1c1xxovD8Hr3AU7cv1D9wFMxoKWk/Yo1LQvr6Vv";
const RELEASE_SUMS: &str = "sha256sums.txt";
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

fn update_client(current_version: &str) -> Result<self_update::reqwest::blocking::Client, String> {
    self_update::reqwest::blocking::Client::builder()
        .user_agent(format!("xe/{current_version}"))
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| format!("cannot set up the HTTP client: {e}"))
}

fn is_connection_problem(error: &(dyn std::error::Error + 'static)) -> bool {
    let transport = |error: &(dyn std::error::Error + 'static)| {
        error
            .downcast_ref::<self_update::reqwest::Error>()
            .is_some_and(|error| !error.is_status())
    };
    let mut current = Some(error);
    while let Some(error) = current {
        if transport(error) {
            return true;
        }
        if let Some(inner) = error.downcast_ref::<io::Error>().and_then(|error| error.get_ref())
            && transport(inner)
        {
            return true;
        }
        current = error.source();
    }
    false
}

fn update_error(action: &str, error: &(dyn std::error::Error + 'static)) -> String {
    if is_connection_problem(error) {
        format!("{action}: {error}. Check your internet connection and run 'xe update' again.")
    } else {
        format!("{action}: {error}")
    }
}

fn update_xe() {
    let current_version = env!("CARGO_PKG_VERSION");
    println!("Checking for updates...");
    if let Err(e) = run_update(current_version) {
        eprintln!("Failed to update XE: {e}");
        std::process::exit(1);
    }
}

fn run_update(current_version: &str) -> Result<(), String> {
    let client = update_client(current_version)?;
    let mut builder = self_update::backends::github::Update::configure();
    builder
        .reqwest_client(client.clone())
        .repo_owner("V8V88V8V88")
        .repo_name("XE")
        .bin_name("xe")
        .show_output(false)
        .no_confirm(true)
        .show_download_progress(true)
        .current_version(current_version);

    let releases = builder
        .build()
        .and_then(|update| update.get_latest_release())
        .map_err(|e| update_error("cannot read the latest release from GitHub", &e))?;
    let release = releases.latest().ok_or("no XE release was found")?;
    println!("Current version: {current_version}");
    println!("Latest version:  {}", release.version());
    if !self_update::version::bump_is_greater(current_version, release.version())
        .map_err(|e| e.to_string())?
    {
        println!("XE is already up to date.");
        return Ok(());
    }

    let tag = format!("v{}", release.version());
    let target = self_update::get_target();
    let asset = release
        .asset_for(target, None)
        .ok_or_else(|| format!("release {tag} has no download for {target}"))?;
    println!("Downloading the release signature...");
    let sums = download_release_file(&client, &tag, RELEASE_SUMS)?;
    let signature = download_release_file(&client, &tag, &format!("{RELEASE_SUMS}.minisig"))?;
    verify_release_signature(RELEASE_PUBLIC_KEY, &sums, &signature, &tag)?;
    let sums = std::str::from_utf8(&sums).map_err(|_| format!("{RELEASE_SUMS} for {tag} is not text"))?;
    let checksum =
        self_update::Checksum::from_sums_file(sums, asset.name()).map_err(|e| e.to_string())?;
    println!("Release signature verified.");

    let install_path = env::current_exe().map_err(|e| format!("cannot find the running xe binary: {e}"))?;
    print!("Install {} to {}? [Y/n] ", release.version(), install_path.display());
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
    if !is_yes(&answer) {
        println!("Update cancelled.");
        return Ok(());
    }

    println!("Downloading {}...", asset.name());
    let status = builder
        .release_tag(&tag)
        .verify_checksum(checksum)
        .build()
        .and_then(|update| update.update())
        .map_err(|e| update_error(&format!("cannot install {}", asset.name()), &e))?;
    println!("Checksum verified.");
    println!("Updated XE from {current_version} to {}.", status.version());
    Ok(())
}

fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "" | "y" | "yes")
}

fn download_release_file(
    client: &self_update::reqwest::blocking::Client,
    tag: &str,
    name: &str,
) -> Result<Vec<u8>, String> {
    const MAX_SIZE: u64 = 1024 * 1024;
    let url = format!("https://github.com/V8V88V8V88/XE/releases/download/{tag}/{name}");
    let failed = |e: &(dyn std::error::Error + 'static)| update_error(&format!("cannot download {name} for {tag}"), e);
    let response = client
        .get(&url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|e| failed(&e))?;
    if response.content_length().is_some_and(|length| length > MAX_SIZE) {
        return Err(format!("{name} for {tag} is larger than expected"));
    }
    let mut body = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(response, MAX_SIZE + 1), &mut body).map_err(|e| failed(&e))?;
    if body.len() as u64 > MAX_SIZE {
        return Err(format!("{name} for {tag} is larger than expected"));
    }
    Ok(body)
}

fn verify_release_signature(
    public_key: &str,
    sums: &[u8],
    signature: &[u8],
    tag: &str,
) -> Result<(), String> {
    let key = minisign_verify::PublicKey::from_base64(public_key)
        .map_err(|e| format!("the release key built into XE is invalid: {e}"))?;
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| minisign_verify::Signature::decode(text).ok())
        .ok_or_else(|| format!("the signature for {tag} cannot be read"))?;
    key.verify(sums, &signature, false)
        .map_err(|_| format!("{RELEASE_SUMS} for {tag} is not signed with XE's release key"))?;
    let expected = format!("xe {tag}");
    if signature.trusted_comment() != expected {
        return Err(format!(
            "the signature is for {:?}, not {:?}",
            signature.trusted_comment(),
            expected
        ));
    }
    Ok(())
}

fn rustc_executable_name() -> &'static str {
    if cfg!(windows) {
        "rustc.exe"
    } else {
        "rustc"
    }
}

fn resolve_rustc() -> Option<PathBuf> {
    let path_lookup = PathBuf::from(rustc_executable_name());
    if command_available(&path_lookup) {
        return Some(path_lookup);
    }

    let cargo_rustc = cargo_bin_dir()?.join(rustc_executable_name());
    if command_available(&cargo_rustc) {
        return Some(cargo_rustc);
    }

    None
}

fn refresh_path_with_cargo_bin() {
    let Some(cargo_bin) = cargo_bin_dir() else {
        return;
    };

    let mut paths: Vec<PathBuf> = env::var_os("PATH")
        .map(|value| env::split_paths(&value).collect())
        .unwrap_or_default();

    if !paths.iter().any(|existing| existing == &cargo_bin) {
        paths.insert(0, cargo_bin);
        if let Ok(joined) = env::join_paths(paths) {
            // SAFETY: no other threads are running when PATH is updated.
            unsafe { env::set_var("PATH", joined) };
        }
    }
}

#[cfg(unix)]
fn install_rust_toolchain() -> Result<(), String> {
    let shell_script =
        "if command -v curl >/dev/null 2>&1; then curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y; \
         elif command -v wget >/dev/null 2>&1; then wget -qO- https://sh.rustup.rs | sh -s -- -y; \
         else exit 127; fi";

    let status = Command::new("sh")
        .arg("-c")
        .arg(shell_script)
        .status()
        .map_err(|e| format!("failed to start rustup installer: {e}"))?;

    if status.success() {
        Ok(())
    } else if status.code() == Some(127) {
        Err("could not find curl or wget to download Rust".to_string())
    } else {
        Err(format!("rustup installer exited with status {status}"))
    }
}

#[cfg(windows)]
fn install_rust_toolchain() -> Result<(), String> {
    let temp_installer = env::temp_dir().join(format!("rustup-init-{}.exe", std::process::id()));
    let installer_str = temp_installer.to_string_lossy().replace('\'', "''");
    let command = format!(
        "$ProgressPreference='SilentlyContinue'; \
         Invoke-WebRequest https://win.rustup.rs/x86_64 -OutFile '{}'; \
         Start-Process -Wait -FilePath '{}' -ArgumentList '-y', '--default-host', 'x86_64-pc-windows-gnu', '--profile', 'minimal';",
        installer_str, installer_str
    );

    let status = Command::new("powershell")
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-Command")
        .arg(command)
        .status()
        .map_err(|e| format!("failed to start PowerShell Rust installer: {}", e))?;

    let _ = fs::remove_file(&temp_installer);

    if status.success() {
        Ok(())
    } else {
        Err(format!("rustup installer exited with status {}", status))
    }
}

fn install_rust_and_find() -> Result<PathBuf, String> {
    install_rust_toolchain()?;
    refresh_path_with_cargo_bin();
    resolve_rustc().ok_or_else(|| {
        "Rust was installed, but rustc is still not available. Open a new shell or add Cargo's bin directory to PATH, then try again.".to_string()
    })
}

fn ensure_rustc_available() -> PathBuf {
    if let Some(rustc) = resolve_rustc() {
        return rustc;
    }

    eprintln!("XE needs the Rust compiler (rustc) to build programs, but it was not found.");
    let preapproved = env::var("XE_INSTALL_RUST").is_ok_and(|value| value == "1");
    if !preapproved && !prompt_yes_no("Install the Rust toolchain now using rustup (https://rustup.rs)?") {
        eprintln!("Install Rust from https://rustup.rs/ or run `xe setup`, then run the command again.");
        eprintln!("(Set XE_INSTALL_RUST=1 to let XE install it without asking.)");
        std::process::exit(1);
    }

    eprintln!("Installing the Rust toolchain with rustup...");
    match install_rust_and_find() {
        Ok(rustc) => {
            eprintln!("Rust toolchain installed successfully.");
            rustc
        }
        Err(message) => {
            eprintln!("Error: {message}");
            eprintln!("Install Rust manually from https://rustup.rs/ and run the command again.");
            std::process::exit(1);
        }
    }
}

const MIN_RUST_VERSION: &str = env!("CARGO_PKG_RUST_VERSION");

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = match parts.next() {
        Some(part) => part.parse().ok()?,
        None => 0,
    };
    Some((major, minor, patch))
}

fn parse_rustc_version(output: &str) -> Option<(u64, u64, u64)> {
    let mut words = output.split_whitespace();
    if words.next()? != "rustc" {
        return None;
    }
    parse_version(words.next()?)
}

fn rustc_version_line(rustc: &Path) -> Option<String> {
    let output = Command::new(rustc).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn rustc_sysroot(rustc: &Path) -> Option<PathBuf> {
    let output = Command::new(rustc).args(["--print", "sysroot"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    fs::canonicalize(text).ok()
}

fn rustup_sysroot(rustup: &Path) -> Option<PathBuf> {
    let output = Command::new(rustup).args(["which", "rustc"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    fs::canonicalize(Path::new(&text).parent()?.parent()?).ok()
}

fn resolve_rustup() -> Option<PathBuf> {
    let name = if cfg!(windows) { "rustup.exe" } else { "rustup" };
    let path_lookup = PathBuf::from(name);
    if command_available(&path_lookup) {
        return Some(path_lookup);
    }
    let cargo_rustup = cargo_bin_dir()?.join(name);
    command_available(&cargo_rustup).then_some(cargo_rustup)
}

fn linker_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Install the Xcode Command Line Tools with `xcode-select --install`, then run `xe setup` again."
    } else if cfg!(windows) {
        "Switch Rust to its GNU toolchain, which comes with a linker, with `rustup default stable-x86_64-pc-windows-gnu`, then run `xe setup` again. The Visual Studio Build Tools work too, but they are a much larger download."
    } else {
        "Install a C compiler and linker, for example with `sudo apt install build-essential` or `sudo dnf install gcc`, then run `xe setup` again."
    }
}

fn check_test_build(rustc: &Path) -> Result<(), String> {
    let temp_dir = create_private_temp_dir("xe_setup")?;
    let result = (|| {
        let source = temp_dir.join("hello.xe");
        let program = temp_dir.join(if cfg!(windows) { "hello.exe" } else { "hello" });
        fs::write(&source, "fun main():\n    print(\"ok\")\n\nmain()\n")
            .map_err(|e| format!("cannot write the test program: {e}"))?;
        let compiled = compile_in_thread(&source, CompileMode::Program)
            .map_err(|_| "the test program did not compile".to_string())?;
        build_binary(rustc, &compiled.code, &program, "3")?;
        let output = Command::new(&program)
            .output()
            .map_err(|e| format!("cannot run the test program: {e}"))?;
        if output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "ok" {
            Ok(())
        } else {
            Err("the test program built, but did not print the expected output".to_string())
        }
    })();
    clean_temp_dir(&temp_dir);
    result
}

fn run_setup(args: &[String]) -> i32 {
    let assume_yes = args.iter().any(|arg| arg == "-y" || arg == "--yes")
        || env::var("XE_INSTALL_RUST").is_ok_and(|value| value == "1");
    let ask = |message: &str| assume_yes || prompt_yes_no(message);
    let minimum = parse_version(MIN_RUST_VERSION).expect("the minimum Rust version is valid");

    println!("Checking for the Rust compiler...");
    let rustc = match resolve_rustc() {
        Some(rustc) => rustc,
        None => {
            println!("The Rust compiler (rustc) was not found. XE uses it to build programs.");
            if !ask("Install Rust now with rustup (https://rustup.rs)?") {
                println!("Install Rust from https://rustup.rs/, then run `xe setup` again.");
                return 1;
            }
            println!("Installing Rust with rustup...");
            match install_rust_and_find() {
                Ok(rustc) => rustc,
                Err(message) => {
                    eprintln!("Error: {message}");
                    return 1;
                }
            }
        }
    };

    let Some(mut line) = rustc_version_line(&rustc) else {
        eprintln!("Error: cannot read the version of {}", rustc.display());
        return 1;
    };
    println!("Found {line}");

    if parse_rustc_version(&line).is_none_or(|found| found < minimum) {
        println!("XE needs Rust {MIN_RUST_VERSION} or newer.");
        let Some(rustup) = resolve_rustup() else {
            println!("Update Rust from https://rustup.rs/, then run `xe setup` again.");
            return 1;
        };
        if let (Some(selected), Some(managed)) = (rustc_sysroot(&rustc), rustup_sysroot(&rustup))
            && selected != managed
        {
            println!(
                "The Rust compiler that runs first comes from {}, not from rustup, so `rustup update` cannot update it.",
                selected.display()
            );
            match cargo_bin_dir() {
                Some(dir) => println!(
                    "Update it with your package manager, or put {} before it on PATH, then run `xe setup` again.",
                    dir.display()
                ),
                None => println!("Update it with your package manager, then run `xe setup` again."),
            }
            return 1;
        }
        if !ask("Update Rust now with `rustup update stable`?") {
            println!("Run `rustup update stable`, then run `xe setup` again.");
            return 1;
        }
        let updated = Command::new(&rustup).args(["update", "stable"]).status();
        if !updated.is_ok_and(|status| status.success()) {
            eprintln!("Error: `rustup update stable` did not finish.");
            return 1;
        }
        match rustc_version_line(&rustc) {
            Some(new_line) if parse_rustc_version(&new_line).is_some_and(|found| found >= minimum) => {
                println!("Updated to {new_line}");
                line = new_line;
            }
            _ => {
                eprintln!("Error: Rust is still older than {MIN_RUST_VERSION}. Check that `rustup default stable` is set.");
                return 1;
            }
        }
    }

    println!("Building a test program...");
    if let Err(message) = check_test_build(&rustc) {
        eprintln!("Error: {message}");
        if message.contains("linker") || message.contains("link.exe") {
            eprintln!("{}", linker_hint());
        }
        return 1;
    }
    println!("XE is ready to build programs with {line}.");
    0
}

#[cfg(unix)]
fn default_install_dir() -> Result<PathBuf, String> {
    let home = env::var("HOME")
        .map_err(|_| "could not determine the home directory for installation".to_string())?;
    Ok(PathBuf::from(home).join(".local").join("bin"))
}

#[cfg(windows)]
fn default_install_dir() -> Result<PathBuf, String> {
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        return Ok(PathBuf::from(local_app_data)
            .join("Programs")
            .join("XE")
            .join("bin"));
    }

    if let Ok(profile) = env::var("USERPROFILE") {
        return Ok(PathBuf::from(profile)
            .join("AppData")
            .join("Local")
            .join("Programs")
            .join("XE")
            .join("bin"));
    }

    Err("could not determine the local application data directory for installation".to_string())
}

fn resolve_install_source() -> Result<PathBuf, String> {
    let current_exe = env::current_exe()
        .map_err(|e| format!("failed to determine current executable path: {e}"))?;

    let executable_name = if cfg!(windows) { "xe.exe" } else { "xe" };

    if current_exe
        .components()
        .any(|component| component.as_os_str() == "debug")
        && let Some(debug_dir) = current_exe.parent()
            && let Some(target_dir) = debug_dir.parent() {
                let release_candidate = target_dir.join("release").join(executable_name);
                if release_candidate.exists() {
                    return Ok(release_candidate);
                }
            }

    Ok(current_exe)
}

fn current_path_contains(dir: &Path) -> bool {
    env::var_os("PATH")
        .map(|value| env::split_paths(&value).any(|entry| entry == dir))
        .unwrap_or(false)
}

fn prepend_to_current_path(dir: &Path) {
    if current_path_contains(dir) {
        return;
    }

    let mut paths: Vec<PathBuf> = env::var_os("PATH")
        .map(|value| env::split_paths(&value).collect())
        .unwrap_or_default();
    paths.insert(0, dir.to_path_buf());

    if let Ok(joined) = env::join_paths(paths) {
        // SAFETY: no other threads are running when PATH is updated.
        unsafe { env::set_var("PATH", joined) };
    }
}

#[cfg(unix)]
fn shell_profile_path() -> Option<PathBuf> {
    let home = PathBuf::from(env::var("HOME").ok()?);
    let shell = env::var("SHELL").unwrap_or_default();

    if shell.ends_with("zsh") {
        return Some(home.join(".zprofile"));
    }

    if shell.ends_with("bash") {
        let bash_profile = home.join(".bash_profile");
        if bash_profile.exists() {
            return Some(bash_profile);
        }
    }

    Some(home.join(".profile"))
}

#[cfg(unix)]
fn path_export_line(dir: &Path) -> String {
    if let Ok(home) = env::var("HOME") {
        let home_path = PathBuf::from(&home);
        if let Ok(relative) = dir.strip_prefix(&home_path)
            && !relative.as_os_str().is_empty() {
                let relative = relative.to_string_lossy().replace('\\', "/");
                return format!("export PATH=\"$HOME/{relative}:$PATH\"");
            }
    }

    format!("export PATH={}:$PATH", shell_quote(&dir.to_string_lossy()))
}

#[cfg(unix)]
fn persist_path_entry(dir: &Path) -> Result<bool, String> {
    let profile = shell_profile_path()
        .ok_or_else(|| "could not determine which shell profile to update".to_string())?;
    let export_line = path_export_line(dir);
    let existing = fs::read_to_string(&profile).unwrap_or_default();

    if existing.contains(&export_line) {
        return Ok(false);
    }

    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str("# Added by XE installer\n");
    updated.push_str(&export_line);
    updated.push('\n');

    fs::write(&profile, updated)
        .map_err(|e| format!("failed to update '{}': {}", profile.display(), e))?;
    Ok(true)
}

#[cfg(windows)]
fn persist_path_entry(dir: &Path) -> Result<bool, String> {
    let dir_str = dir.to_string_lossy().replace('\'', "''");
    let command = format!(
        "$dir = '{}'; \
         $current = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         $entries = @(); \
         if ($current) {{ $entries = $current.Split(';') | Where-Object {{ $_ }} }}; \
         if ($entries -contains $dir) {{ exit 0 }}; \
         $newPath = if ([string]::IsNullOrEmpty($current)) {{ $dir }} else {{ \"$dir;$current\" }}; \
         [Environment]::SetEnvironmentVariable('Path', $newPath, 'User'); \
         exit 10;",
        dir_str
    );

    let status = Command::new("powershell")
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-Command")
        .arg(command)
        .status()
        .map_err(|e| format!("failed to update the user PATH: {}", e))?;

    match status.code() {
        Some(0) => Ok(false),
        Some(10) => Ok(true),
        _ => Err(format!(
            "failed to update the user PATH (status {})",
            status
        )),
    }
}

fn prompt_yes_no(message: &str) -> bool {
    if !io::stdin().is_terminal() {
        return false;
    }

    eprint!("{message} [y/N]: ");
    let _ = io::stderr().flush();

    let mut response = String::new();
    if io::stdin().read_line(&mut response).is_err() {
        return false;
    }

    matches!(response.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

#[cfg(unix)]
fn relaunch_install_with_elevation(args: &[String]) -> Result<i32, String> {
    let current_exe = env::current_exe()
        .map_err(|e| format!("failed to determine current executable path: {e}"))?;
    let status = Command::new("sudo")
        .arg(current_exe)
        .arg("install")
        .args(args)
        .status()
        .map_err(|e| format!("failed to start elevated installer with sudo: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(windows)]
fn relaunch_install_with_elevation(args: &[String]) -> Result<i32, String> {
    let current_exe = env::current_exe()
        .map_err(|e| format!("failed to determine current executable path: {}", e))?;
    let exe = current_exe.to_string_lossy().replace('\'', "''");
    let argument_items = std::iter::once("install".to_string())
        .chain(args.iter().cloned())
        .map(|arg| format!("'{}'", arg.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    let command = format!(
        "$proc = Start-Process -Verb RunAs -Wait -PassThru -FilePath '{}' -ArgumentList @({}); exit $proc.ExitCode",
        exe, argument_items
    );

    let status = Command::new("powershell")
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-Command")
        .arg(command)
        .status()
        .map_err(|e| format!("failed to start elevated installer with UAC: {}", e))?;
    Ok(status.code().unwrap_or(1))
}

fn exit_with_permission_guidance(args: &[String], install_dir: &Path, operation: &str) -> ! {
    let target = install_dir.display();
    let guidance = if cfg!(windows) {
        format!(
            "Permission denied while trying to {operation} '{target}'. Relaunch with administrator access?"
        )
    } else {
        format!(
            "Permission denied while trying to {operation} '{target}'. Retry with sudo?"
        )
    };

    if prompt_yes_no(&guidance) {
        match relaunch_install_with_elevation(args) {
            Ok(code) => std::process::exit(code),
            Err(message) => {
                eprintln!("Error: {message}");
                std::process::exit(1);
            }
        }
    }

    if cfg!(windows) {
        eprintln!(
            "Error: permission denied while trying to {operation} '{target}'. Run the command again from an Administrator shell or choose a user-writable directory."
        );
    } else {
        eprintln!(
            "Error: permission denied while trying to {operation} '{target}'. Run the command again with sudo or choose a user-writable directory."
        );
    }
    std::process::exit(1);
}

fn copy_binary(source: &Path, target: &Path) -> io::Result<()> {
    if let (Ok(from), Ok(to)) = (fs::canonicalize(source), fs::canonicalize(target))
        && from == to
    {
        return Ok(());
    }
    if !cfg!(windows) || !target.exists() {
        return fs::copy(source, target).map(|_| ());
    }

    let old = target.with_extension("old");
    let _ = fs::remove_file(&old);
    fs::rename(target, &old)?;
    if let Err(error) = fs::copy(source, target) {
        let _ = fs::remove_file(target);
        let _ = fs::rename(&old, target);
        return Err(error);
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

#[cfg(windows)]
fn opened_by_double_click() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleProcessList(processes: *mut u32, count: u32) -> u32;
    }
    let mut processes = [0u32; 2];
    unsafe { GetConsoleProcessList(processes.as_mut_ptr(), 2) == 1 }
}

#[cfg(windows)]
fn install_from_double_click() -> i32 {
    println!("XE {}\n", env!("CARGO_PKG_VERSION"));
    let step = |args: &[&str]| {
        env::current_exe()
            .and_then(|exe| Command::new(exe).args(args).status())
            .is_ok_and(|status| status.success())
    };
    let installed = step(&["install", "-y"]);
    let ready = installed && {
        println!();
        step(&["setup"])
    };
    if ready {
        println!("\nXE is installed. Open a new terminal and try `xe run hello.xe`.");
    } else if installed {
        println!("\nXE is installed, but it still needs Rust. Open a new terminal and run `xe setup`.");
    } else {
        println!("\nXE was not installed.");
    }
    print!("Press Enter to close this window.");
    let _ = io::stdout().flush();
    let _ = io::stdin().read_line(&mut String::new());
    i32::from(!ready)
}

fn install_binary(args: &[String]) {
    let assume_yes = args.iter().any(|arg| arg == "-y" || arg == "--yes");
    let rest: Vec<String> = args.iter().filter(|arg| *arg != "-y" && *arg != "--yes").cloned().collect();
    let install_dir = match rest.as_slice() {
        [] => match default_install_dir() {
            Ok(dir) => dir,
            Err(message) => {
                eprintln!("Error: {message}");
                std::process::exit(1);
            }
        },
        [flag, dir] if flag == "--to" => PathBuf::from(dir),
        _ => {
            eprintln!("Error: Invalid install arguments");
            eprintln!("Usage: xe install [-y] [--to <directory>]");
            std::process::exit(1);
        }
    };

    let source = match resolve_install_source() {
        Ok(path) => path,
        Err(message) => {
            eprintln!("Error: {message}");
            std::process::exit(1);
        }
    };

    if let Err(e) = fs::create_dir_all(&install_dir) {
        if e.kind() == io::ErrorKind::PermissionDenied {
            exit_with_permission_guidance(args, &install_dir, "create");
        }
        eprintln!(
            "Error: Failed to create install directory '{}': {}",
            install_dir.display(),
            e
        );
        std::process::exit(1);
    }

    let target_name = if cfg!(windows) { "xe.exe" } else { "xe" };
    let target = install_dir.join(target_name);

    if let Err(e) = copy_binary(&source, &target) {
        if e.kind() == io::ErrorKind::PermissionDenied {
            exit_with_permission_guidance(args, &target, "write");
        }
        eprintln!(
            "Error: Failed to install '{}' to '{}': {}",
            source.display(),
            target.display(),
            e
        );
        std::process::exit(1);
    }

    #[cfg(windows)]
    let _ = fs::remove_file(format!("{}:Zone.Identifier", target.display()));

    #[cfg(unix)]
    if let Err(e) = fs::set_permissions(&target, fs::Permissions::from_mode(0o755)) {
        if e.kind() == io::ErrorKind::PermissionDenied {
            exit_with_permission_guidance(args, &target, "set permissions on");
        }
        eprintln!(
            "Error: Installed binary at '{}' but could not update permissions: {}",
            target.display(),
            e
        );
        std::process::exit(1);
    }

    let already_on_path = current_path_contains(&install_dir);
    prepend_to_current_path(&install_dir);

    eprintln!("Installed XE to {}", target.display());
    if already_on_path {
        eprintln!("'{}' is already available in PATH.", install_dir.display());
        return;
    }

    let question = if cfg!(windows) {
        format!("Add '{}' to your user PATH?", install_dir.display())
    } else {
        format!("Add '{}' to PATH in your shell profile?", install_dir.display())
    };
    if !assume_yes && !prompt_yes_no(&question) {
        eprintln!(
            "Add '{}' to your PATH yourself to run 'xe' directly in new shells.",
            install_dir.display()
        );
        return;
    }

    match persist_path_entry(&install_dir) {
        Ok(true) => eprintln!(
            "Added '{}' to your PATH. Open a new shell to use 'xe' directly.",
            install_dir.display()
        ),
        Ok(false) => eprintln!(
            "'{}' is already configured for future shells. Open a new shell to use 'xe' directly.",
            install_dir.display()
        ),
        Err(message) => {
            eprintln!("Warning: {message}");
            eprintln!(
                "Add '{}' to your PATH manually if you want to run 'xe' directly in new shells.",
                install_dir.display()
            );
        }
    }
}

fn compile_in_thread(input_file: &Path, mode: CompileMode) -> Result<CompiledProgram, Box<CompilationFailure>> {
    let path = input_file.to_path_buf();
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || compile_path(&path, mode))
        .expect("failed to start the compiler thread")
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
}

fn program_or_exit(given: Option<&String>) -> (PathBuf, PathBuf) {
    let given = given.map(Path::new);
    if let Some(file) = given.filter(|path| !path.is_dir()) {
        return (file.to_path_buf(), file.to_path_buf());
    }
    match project::find(given.unwrap_or(Path::new("."))) {
        Ok(project) => (project.main, PathBuf::from(format!("{}.xe", project.name))),
        Err(message) => {
            eprintln!("Error: {message}");
            std::process::exit(1);
        }
    }
}

fn compile_or_exit(input_file: &Path) -> Generated {
    match compile_in_thread(input_file, CompileMode::Program) {
        Ok(program) => program.code,
        Err(e) => {
            print_compile_error(&e);
            std::process::exit(1);
        }
    }
}

/// Compiles generated Rust code into a native executable at `output`.
/// rustc runs in a private directory because it writes intermediate files next to its
/// output, which would collide between concurrent builds.
fn build_binary(rustc: &Path, program: &Generated, output: &Path, level: &str) -> Result<(), String> {
    let libraries = Libraries::of(program)?;
    build_with(rustc, program, &libraries, output, level)
}

fn build_with(rustc: &Path, program: &Generated, libraries: &Libraries, output: &Path, level: &str) -> Result<(), String> {
    if !libraries.crates.is_empty() {
        return build_with_crates(rustc, program, libraries, output, level);
    }
    let temp_dir = create_private_temp_dir("xe_build")?;
    let source = temp_dir.join("main.rs");
    let executable = temp_dir.join(if cfg!(windows) { "main.exe" } else { "main" });

    let result = (|| {
        fs::write(&source, &program.code).map_err(|e| format!("Error writing intermediate file: {e}"))?;
        for file in &program.files {
            fs::write(temp_dir.join(file.file_name()), file.code())
                .map_err(|e| format!("Error writing intermediate file: {e}"))?;
        }
        let output_result = Command::new(rustc)
            .env("RUST_MIN_STACK", "1073741824")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .arg("-C")
            .arg(format!("opt-level={level}"))
            .arg("--edition")
            .arg("2024")
            .args(libraries.link_arguments())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Error: Failed to run rustc: {e}"))?;
        if !output_result.status.success() {
            return Err(foreign::explain_build_error(
                program,
                &temp_dir.display().to_string(),
                &String::from_utf8_lossy(&output_result.stderr),
            ));
        }
        move_file(&executable, output)
            .map_err(|e| format!("Error writing '{}': {}", output.display(), e))
    })();

    clean_temp_dir(&temp_dir);
    result
}

fn build_with_crates(
    rustc: &Path,
    program: &Generated,
    libraries: &Libraries,
    output: &Path,
    level: &str,
) -> Result<(), String> {
    let build = |folder: &Path| libraries::cargo_build(rustc, program, libraries, folder, output, level);
    let builds = cache_dir().map(|dir| dir.join("libraries"));
    if let Some(builds) = builds.filter(|dir| private_dir_builder(true).create(dir).is_ok()) {
        let root = libraries.root.display().to_string();
        let folder = builds.join(cache_key(rustc, &format!("{root}{level}")));
        let result = build(&folder);
        libraries::prune(&builds, &folder);
        return result;
    }
    let outer = create_private_temp_dir("xe_build")?;
    let result = build(&outer.join("program"));
    clean_temp_dir(&outer);
    result
}

/// Renames a file, copying it when the destination is on another filesystem.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    fs::remove_file(from)
}

/// An executable to run: either a cached build, or a temporary one deleted on drop.
enum ProgramBinary {
    Cached(PathBuf),
    Temporary { dir: PathBuf, path: PathBuf },
}

impl ProgramBinary {
    fn path(&self) -> &Path {
        match self {
            ProgramBinary::Cached(path) => path,
            ProgramBinary::Temporary { path, .. } => path,
        }
    }
}

impl Drop for ProgramBinary {
    fn drop(&mut self) {
        if let ProgramBinary::Temporary { dir, .. } = self {
            clean_temp_dir(dir);
        }
    }
}

const MAX_CACHED_BINARIES: usize = 50;

fn cache_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("XE_CACHE_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(local).join("xe").join("cache"));
    }
    if let Some(xdg) = env::var_os("XDG_CACHE_HOME") {
        return Some(PathBuf::from(xdg).join("xe"));
    }
    env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache").join("xe"))
}

/// A key for the build cache: the generated code, the XE version and the rustc version.
fn cache_key(rustc: &Path, rust_code: &str) -> String {
    use std::hash::{Hash, Hasher};

    let rustc_version = Command::new(rustc)
        .arg("--version")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
        .unwrap_or_default();
    // Two differently-salted 64-bit hashes make an accidental collision negligible.
    [0u8, 1u8]
        .iter()
        .map(|salt| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            salt.hash(&mut hasher);
            env!("CARGO_PKG_VERSION").hash(&mut hasher);
            rustc_version.hash(&mut hasher);
            rust_code.hash(&mut hasher);
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

/// Builds the program, reusing a cached executable when the same code was built before.
fn cached_binary(rustc: &Path, generated: &Generated, level: &str) -> Result<ProgramBinary, String> {
    let libraries = Libraries::of(generated)?;
    let program_key = || match generated.files.is_empty() {
        true => cache_key(rustc, &generated.code),
        false => cache_key(rustc, &format!("{}{}", generated.in_one_file(), libraries.identity())),
    };
    let executable_name = |stem: &str| {
        if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        }
    };

    if let Some(dir) = cache_dir().filter(|dir| private_dir_builder(true).create(dir).is_ok()) {
        let key = program_key();
        let cached = dir.join(executable_name(&key));
        if cached.is_file() {
            return Ok(ProgramBinary::Cached(cached));
        }
        let staging = dir.join(executable_name(&format!("{}.tmp{}", key, std::process::id())));
        build_with(rustc, generated, &libraries, &staging, level)?;
        let cached = match libraries.crates.is_empty() {
            true => cached,
            false => dir.join(executable_name(&program_key())),
        };
        if fs::rename(&staging, &cached).is_ok() {
            prune_cache(&dir);
            return Ok(ProgramBinary::Cached(cached));
        }
        let _ = fs::remove_file(&staging);
    }

    // No usable cache directory: build into a temporary directory.
    let dir = create_private_temp_dir("xe_run")?;
    let path = dir.join(executable_name("main"));
    let program = ProgramBinary::Temporary { dir, path };
    build_with(rustc, generated, &libraries, program.path(), level)?;
    Ok(program)
}

fn name_program(command: &mut Command, binary: &Path, file: &Path) {
    let Some(name) = file.file_stem() else {
        return;
    };
    let exe = fs::canonicalize(binary).unwrap_or_else(|_| binary.to_path_buf());
    command.env("XE_PROGRAM_NAME", name).env("XE_PROGRAM_EXE", exe);
    #[cfg(unix)]
    if let Some(file) = file.file_name() {
        std::os::unix::process::CommandExt::arg0(command, file);
    }
}

/// Keeps only the most recently built executables in the cache.
fn prune_cache(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(std::result::Result::ok)
        .filter(|entry| is_cached_binary_name(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    if files.len() <= MAX_CACHED_BINARIES {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - MAX_CACHED_BINARIES] {
        let _ = fs::remove_file(path);
    }
}

fn is_cached_binary_name(name: &str) -> bool {
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    stem.len() == 32 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_test_file(path: &Path, name: &str) -> bool {
    if name.ends_with("_test.xe") {
        return true;
    }
    name.ends_with(".xe")
        && fs::read_to_string(path).map_or(true, |source| source.lines().any(starts_test_block))
}

fn starts_test_block(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("test") else {
        return false;
    };
    let after = rest.trim_start_matches([' ', '\t']);
    after.len() < rest.len() && after.starts_with(['"', '\''])
}

fn collect_xe_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let unreadable = |e: io::Error| format!("cannot read '{}': {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_type = entry.file_type().map_err(unreadable)?;
        if file_type.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                collect_xe_files(&path, files)?;
            }
        } else if file_type.is_file() && name.ends_with(".xe") {
            files.push(path);
        }
    }
    Ok(())
}

fn run_fmt(args: &[String]) -> i32 {
    let check = args.iter().any(|arg| arg == "--check");
    let paths: Vec<&String> = args.iter().filter(|arg| *arg != "--check").collect();
    if let Some(unknown) = paths.iter().find(|arg| arg.starts_with("--")) {
        eprintln!("Error: unknown option '{unknown}'");
        eprintln!("Usage: xe fmt [--check] [paths...]");
        return 1;
    }
    if paths.len() == 1 && paths[0] == "-" {
        let mut source = String::new();
        if let Err(e) = io::Read::read_to_string(&mut io::stdin(), &mut source) {
            eprintln!("Error: cannot read standard input: {e}");
            return 1;
        }
        return match formatter::format_source(&source) {
            Ok(formatted) if check => {
                if formatted == source {
                    0
                } else {
                    eprintln!("Standard input needs formatting.");
                    1
                }
            }
            Ok(formatted) => {
                print!("{formatted}");
                0
            }
            Err(error) => {
                eprintln!("{}", error.render_with_source(&source));
                1
            }
        };
    }

    let roots: Vec<PathBuf> = if paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        paths.iter().map(PathBuf::from).collect()
    };
    let mut files = Vec::new();
    for root in &roots {
        if root.is_file() {
            files.push(root.clone());
        } else if root.is_dir() {
            if let Err(message) = collect_xe_files(root, &mut files) {
                eprintln!("Error: {message}");
                return 1;
            }
        } else {
            eprintln!("Error: '{}' does not exist", root.display());
            return 1;
        }
    }
    files.sort();
    files.dedup();

    let mut changed = 0;
    let mut failed = 0;
    for file in &files {
        let source = match fs::read_to_string(file) {
            Ok(source) => source,
            Err(e) => {
                eprintln!("Error: cannot read '{}': {e}", file.display());
                failed += 1;
                continue;
            }
        };
        let formatted = match formatter::format_source(&source) {
            Ok(formatted) => formatted,
            Err(error) => {
                eprintln!("{}: {}", file.display(), error.render_with_source(&source));
                failed += 1;
                continue;
            }
        };
        if formatted == source {
            continue;
        }
        changed += 1;
        if check {
            println!("{}", file.display());
        } else if let Err(e) = fs::write(file, &formatted) {
            eprintln!("Error: cannot write '{}': {e}", file.display());
            failed += 1;
        } else {
            println!("Formatted {}", file.display());
        }
    }

    let total = files.len();
    if check && changed > 0 {
        let files = if total == 1 { "file" } else { "files" };
        eprintln!("{changed} of {total} {files} need formatting. Run 'xe fmt' to fix them.");
    } else if changed == 0 && failed == 0 {
        match total {
            0 => println!("No .xe files found."),
            1 => println!("The file is already formatted."),
            _ => println!("All {total} files are already formatted."),
        }
    }
    if failed > 0 || (check && changed > 0) { 1 } else { 0 }
}

fn collect_test_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let unreadable = |e: io::Error| format!("cannot read '{}': {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_type = entry.file_type().map_err(unreadable)?;
        if file_type.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                collect_test_files(&path, files)?;
            }
        } else if path.is_file() && is_test_file(&path, &name) {
            files.push(path);
        }
    }
    Ok(())
}

fn test_done_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("xe-test-done-{:016x}", hasher.finish())
}

fn run_test_binary(
    program: &Path,
    file: &Path,
    block: Option<usize>,
    token: &str,
) -> Result<std::process::Output, String> {
    let absolute = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let dir = absolute.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let executable = std::path::absolute(program).unwrap_or_else(|_| program.to_path_buf());
    let mut command = Command::new(executable);
    command.current_dir(dir).stdin(Stdio::null()).env(TEST_DONE_VARIABLE, token);
    match block {
        Some(index) => command.env(TEST_BLOCK_VARIABLE, index.to_string()),
        None => command.env_remove(TEST_BLOCK_VARIABLE),
    };
    command.output().map_err(|e| format!("Failed to run test: {e}"))
}

fn report_test(
    label: &str,
    started: std::time::Instant,
    outcome: Result<std::process::Output, String>,
    block: Option<&str>,
) -> bool {
    let outcome = outcome.map(|mut output| {
        let marker = block.map(|token| format!("{token}\n"));
        let reached = marker.as_ref().is_some_and(|marker| output.stderr.ends_with(marker.as_bytes()));
        if let (true, Some(marker)) = (reached, &marker) {
            output.stderr.truncate(output.stderr.len() - marker.len());
        }
        (output, reached)
    });
    let finished = |(output, reached): &(std::process::Output, bool)| {
        if block.is_some() {
            *reached && output.status.code() == Some(TEST_DONE_EXIT_CODE)
        } else {
            output.status.success()
        }
    };
    match outcome {
        Ok(output) if finished(&output) => {
            println!("test {label} ... ok ({:.2}s)", started.elapsed().as_secs_f64());
            true
        }
        Ok((output, reached)) => {
            println!("test {label} ... FAILED");
            io::stdout().write_all(&output.stdout).ok();
            io::stderr().write_all(&output.stderr).ok();
            if block.is_some() && !reached && matches!(output.status.code(), Some(0) | Some(TEST_DONE_EXIT_CODE)) {
                eprintln!("The program exited before the test finished. Does it call exit() before the end of the test?");
            }
            false
        }
        Err(message) => {
            println!("test {label} ... FAILED");
            eprintln!("{message}");
            false
        }
    }
}

fn run_tests(root: PathBuf) -> i32 {
    let mut files = Vec::new();
    if root.is_file() {
        files.push(root.clone());
    } else if root.is_dir() {
        if let Err(message) = collect_test_files(&root, &mut files) {
            eprintln!("Error: {message}");
            return 1;
        }
    } else {
        eprintln!("Error: '{}' does not exist", root.display());
        return 1;
    }
    files.sort();
    if files.is_empty() {
        println!(
            "No tests found under '{}'. Write test \"name\": blocks, or put tests in files ending in _test.xe.",
            root.display()
        );
        return 0;
    }

    let token = test_done_token();
    let rustc = ensure_rustc_available();
    let mut passed = 0;
    let mut failed = Vec::new();
    for file in &files {
        let started = std::time::Instant::now();
        let file_label = file.display().to_string();
        let compiled = match compile_in_thread(file, CompileMode::Tests) {
            Ok(compiled) => compiled,
            Err(e) => {
                println!("test {file_label} ... FAILED");
                print_compile_error(&e);
                failed.push(file_label);
                continue;
            }
        };
        let whole_file = compiled.tests.is_empty();
        if whole_file && !file.to_string_lossy().ends_with("_test.xe") {
            continue;
        }
        let program = match cached_binary(&rustc, &compiled.code, "3") {
            Ok(program) => program,
            Err(message) => {
                println!("test {file_label} ... FAILED");
                eprintln!("{message}");
                failed.push(file_label);
                continue;
            }
        };
        if whole_file {
            if report_test(&file_label, started, run_test_binary(program.path(), file, None, &token), None) {
                passed += 1;
            } else {
                failed.push(file_label);
            }
            continue;
        }
        for (index, name) in compiled.tests.iter().enumerate() {
            let label = format!("{file_label}: {name}");
            let started = std::time::Instant::now();
            if report_test(&label, started, run_test_binary(program.path(), file, Some(index), &token), Some(&token)) {
                passed += 1;
            } else {
                failed.push(label);
            }
        }
    }

    println!();
    if failed.is_empty() {
        println!("test result: ok. {passed} passed; 0 failed");
        0
    } else {
        println!("failures:");
        for label in &failed {
            println!("    {label}");
        }
        println!("test result: FAILED. {passed} passed; {} failed", failed.len());
        1
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        #[cfg(windows)]
        if opened_by_double_click() {
            std::process::exit(install_from_double_click());
        }
        print_usage();
        std::process::exit(1);
    }

    match args[1].as_str() {
        "help" | "--help" | "-h" => {
            print_usage();
        }
        "version" | "--version" | "-v" => {
            println!("xe version {}", env!("CARGO_PKG_VERSION"));
        }
        "update" => {
            update_xe();
        }
        "install" => {
            install_binary(&args[2..]);
        }
        "setup" => {
            std::process::exit(run_setup(&args[2..]));
        }
        "debug" => std::process::exit(debug::run_terminal(&args[2..])),
        "debug-adapter" => std::process::exit(debug::run_adapter()),
        "lsp" => {
            if let Err(error) = lsp::run() {
                eprintln!("xe lsp: {error}");
                std::process::exit(1);
            }
        }
        "compile" => {
            let named = args.get(2).is_some_and(|arg| arg != "-o");
            let options = &args[if named { 3 } else { 2 }..];
            let (input, _) = program_or_exit(args.get(2).filter(|_| named));
            if options.is_empty() {
                print!("{}", compile_or_exit(&input).in_one_file());
            } else if options.len() == 2 && options[0] == "-o" {
                let rust_code = compile_or_exit(&input);
                let rustc = ensure_rustc_available();
                match build_binary(&rustc, &rust_code, Path::new(&options[1]), "3") {
                    Ok(()) => eprintln!("Successfully compiled to binary: {}", options[1]),
                    Err(message) => {
                        eprintln!("{message}");
                        std::process::exit(1);
                    }
                }
            } else {
                eprintln!("Error: Invalid compile arguments");
                eprintln!("Usage: xe compile <file.xe> [-o <output>]");
                std::process::exit(1);
            }
        }
        "new" => std::process::exit(project::create(&args[2..])),
        "fmt" => {
            std::process::exit(run_fmt(&args[2..]));
        }
        "test" => {
            std::process::exit(run_tests(args.get(2).map(PathBuf::from).unwrap_or_else(project::test_folder)));
        }
        "run" => {
            let (input, name) = program_or_exit(args.get(2));
            let rust_code = compile_or_exit(&input);
            let rustc = ensure_rustc_available();
            let program = match cached_binary(&rustc, &rust_code, "3") {
                Ok(program) => program,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            };

            let mut command = Command::new(program.path());
            name_program(&mut command, program.path(), &name);
            command.args(args.iter().skip(3));
            #[cfg(unix)]
            if matches!(program, ProgramBinary::Cached(_)) {
                let problem = std::os::unix::process::CommandExt::exec(&mut command);
                eprintln!("Failed to run program: {problem}");
                std::process::exit(1);
            }
            let run_result = command
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status();

            let exit_code = match run_result {
                Ok(status) => status.code().unwrap_or(1),
                Err(e) => {
                    eprintln!("Failed to run program: {e}");
                    1
                }
            };
            drop(program);
            std::process::exit(exit_code);
        }
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            print_usage();
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_yes, parse_rustc_version, parse_version, verify_release_signature, MIN_RUST_VERSION};

    const KEY: &str = "RWRvzb3yqc419eDcThP7ciYXXyJWgiZZr3/Btfs4UcKLcm3ksi0vR6oX";
    const SUMS: &str = "aaaa  xe-x86_64-unknown-linux-gnu.tar.gz\n";
    const SIGNATURE: &str = "untrusted comment: signature from rsign secret key
RURvzb3yqc419XiPYzUn7dYGou5+9V9O8MEcPw1vln0vbxYAbbY1VWckuX3PWf0JGSL85GBN+dAyu/RLbSR5Fi1cogLW/rewqwE=
trusted comment: xe v9.9.9
o6XE4M0t4xKQXfFLHNwqJOkr7r4Q3PsxYY6SChl7S65cAAjIgDaSDf14p7NauadCkOlmw5da3uIBAaAnWXBaCQ==
";

    #[test]
    fn xe_update_finds_the_file_for_every_platform() {
        let workflow = include_str!("../.github/workflows/release.yml");
        let values = |key: &str| -> Vec<&str> {
            workflow.lines().filter_map(|line| line.trim().strip_prefix(key)).map(str::trim).collect()
        };
        let (targets, names) = (values("target: "), values("asset_name: "));
        assert_eq!((targets.len(), names.len()), (7, 7));
        let assets = names.iter().chain(&["xe.exe", "sha256sums.txt", "sha256sums.txt.minisig"]);
        let release = self_update::update::Release::builder()
            .version("1.0.0")
            .assets(assets.map(|name| self_update::update::ReleaseAsset::new(*name, "https://host/file")))
            .build()
            .unwrap();
        for (target, name) in targets.iter().zip(&names) {
            assert_eq!(release.asset_for(target, None).unwrap().name(), *name);
        }
        let msvc = release.asset_for("x86_64-pc-windows-msvc", None).unwrap();
        assert_eq!(msvc.name(), "xe-x86_64-windows.zip");
    }

    #[test]
    fn reads_rustc_versions() {
        assert_eq!(parse_rustc_version("rustc 1.100.0 (abc 2026-11-01)"), Some((1, 100, 0)));
        assert_eq!(parse_rustc_version("rustc 1.102.0-nightly (def 2026-12-10)"), Some((1, 102, 0)));
        assert_eq!(parse_rustc_version("rustc 1.99.1"), Some((1, 99, 1)));
        assert_eq!(parse_rustc_version("cargo 1.100.0"), None);
        assert_eq!(parse_rustc_version("rustc"), None);
        assert_eq!(parse_version(MIN_RUST_VERSION), Some((1, 100, 0)));
        assert!(parse_version("1.99.9").unwrap() < parse_version(MIN_RUST_VERSION).unwrap());
        assert!(parse_version("1.100.1").unwrap() > parse_version(MIN_RUST_VERSION).unwrap());
    }

    #[test]
    fn update_prompt_answers() {
        for answer in ["\n", "y\n", "Y\n", "yes\n", " YES \n"] {
            assert!(is_yes(answer), "{answer:?}");
        }
        for answer in ["n\n", "no\n", "q\n", "yep\n"] {
            assert!(!is_yes(answer), "{answer:?}");
        }
    }

    #[test]
    fn accepts_a_signed_sums_file() {
        assert!(verify_release_signature(KEY, SUMS.as_bytes(), SIGNATURE.as_bytes(), "v9.9.9").is_ok());
    }

    #[test]
    fn rejects_changed_sums() {
        let changed = SUMS.replace("aaaa", "bbbb");
        assert!(verify_release_signature(KEY, changed.as_bytes(), SIGNATURE.as_bytes(), "v9.9.9").is_err());
    }

    #[test]
    fn rejects_a_signature_for_another_release() {
        assert!(verify_release_signature(KEY, SUMS.as_bytes(), SIGNATURE.as_bytes(), "v9.9.8").is_err());
    }

    #[test]
    fn rejects_another_key() {
        let other = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        assert!(verify_release_signature(other, SUMS.as_bytes(), SIGNATURE.as_bytes(), "v9.9.9").is_err());
    }

    #[test]
    fn rejects_a_missing_or_broken_signature() {
        assert!(verify_release_signature(KEY, SUMS.as_bytes(), b"", "v9.9.9").is_err());
        assert!(verify_release_signature(KEY, SUMS.as_bytes(), b"Not Found", "v9.9.9").is_err());
    }

    #[test]
    fn the_built_in_key_rejects_test_signatures() {
        assert!(verify_release_signature(super::RELEASE_PUBLIC_KEY, SUMS.as_bytes(), SIGNATURE.as_bytes(), "v9.9.9").is_err());
    }
}
