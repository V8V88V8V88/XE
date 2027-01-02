use std::fs;
use std::path::{Path, PathBuf};

use crate::libraries::Libraries;

const FILE_NAME: &str = "xe.toml";
const SECTIONS: [&str; 3] = ["project", "rust", "c"];
const KEYS: [&str; 4] = ["name", "version", "main", "xe"];

#[derive(Debug)]
pub struct Project {
    pub name: String,
    pub main: PathBuf,
}

fn valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_version(text: &str) -> bool {
    text.split('.').count() == 3 && crate::parse_version(text).is_some()
}

pub fn root(start: &Path) -> Option<PathBuf> {
    let from = fs::canonicalize(start).ok()?;
    from.ancestors().find(|folder| folder.join(FILE_NAME).is_file()).map(Path::to_path_buf)
}

pub fn test_folder() -> PathBuf {
    let here = PathBuf::from(".");
    match root(&here) {
        Some(root) if !here.join(FILE_NAME).is_file() => root,
        _ => here,
    }
}

pub fn find(start: &Path) -> Result<Project, String> {
    fs::metadata(start).map_err(|e| format!("cannot open '{}': {e}", start.display()))?;
    let Some(root) = root(start) else {
        return Err(format!(
            "no {FILE_NAME} found in '{}' or the folders above it; name a file to use, or start a project with 'xe new <name>'",
            start.display()
        ));
    };
    let file = root.join(FILE_NAME);
    let text = fs::read_to_string(&file).map_err(|e| format!("cannot read '{}': {e}", file.display()))?;
    read(&text, &root).map_err(|problem| format!("{}: {problem}", file.display()))
}

pub fn libraries(entry: &Path) -> Result<Libraries, String> {
    let Some(root) = root(entry) else {
        return Ok(Libraries::default());
    };
    let file = root.join(FILE_NAME);
    fs::read_to_string(&file)
        .map_err(|e| format!("cannot read it: {e}"))
        .and_then(|text| Libraries::read(&parse(&text)?, &root))
        .map_err(|problem| format!("Error: {}: {problem}", file.display()))
}

fn parse(text: &str) -> Result<toml::Table, String> {
    text.parse().map_err(|e: toml::de::Error| {
        let line = e.span().map_or(1, |span| text[..span.start.min(text.len())].matches('\n').count() + 1);
        format!("line {line}: {}", e.message())
    })
}

fn read(text: &str, root: &Path) -> Result<Project, String> {
    let table = parse(text)?;
    if let Some(unknown) = table.keys().find(|key| !SECTIONS.contains(&key.as_str())) {
        return Err(format!("unknown section '{unknown}'; the sections are [project], [rust] and [c]"));
    }
    Libraries::read(&table, root)?;
    let Some(project) = table.get("project").and_then(toml::Value::as_table) else {
        return Err("a [project] section is missing".to_string());
    };
    if let Some(unknown) = project.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!("unknown setting '{unknown}' in [project]; the settings are {}", KEYS.join(", ")));
    }
    let setting = |key: &str| match project.get(key) {
        None => Ok(None),
        Some(toml::Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(format!("'{key}' must be text in quotes")),
    };
    let name = setting("name")?.ok_or("'name' is missing in [project]")?;
    if !valid_name(name) {
        return Err(format!("'{name}' is not a valid name; {NAME_RULE}"));
    }
    for key in ["version", "xe"] {
        if let Some(version) = setting(key)?.filter(|version| !is_version(version)) {
            return Err(format!("'{key}' must be a version like \"0.1.0\", got \"{version}\""));
        }
    }
    if let Some(wanted) = setting("xe")?
        && crate::parse_version(wanted) > crate::parse_version(env!("CARGO_PKG_VERSION"))
    {
        return Err(format!(
            "this project needs XE {wanted} or newer, and this is {}; run 'xe update'",
            env!("CARGO_PKG_VERSION")
        ));
    }
    let main = setting("main")?.unwrap_or("main.xe");
    let path = root.join(main);
    if !path.is_file() {
        return Err(format!("the main file '{main}' does not exist"));
    }
    Ok(Project { name: name.to_string(), main: path })
}

const NAME_RULE: &str = "use letters, digits, '-' and '_', starting with a letter";

pub fn create(args: &[String]) -> i32 {
    let [target] = args else {
        eprintln!("Usage: xe new <name>");
        return 1;
    };
    let folder = Path::new(target);
    let name = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    if !valid_name(name) {
        eprintln!("Error: '{target}' is not a valid project name; {NAME_RULE}");
        return 1;
    }
    if folder.exists() {
        eprintln!("Error: '{}' already exists", folder.display());
        return 1;
    }
    let settings = format!("[project]\nname = \"{name}\"\nversion = \"0.1.0\"\nxe = \"{}\"\n", env!("CARGO_PKG_VERSION"));
    let main = "fun greeting(name: text) -> text:\n    return \"Hello, \" + name + \"!\"\n\nfun main():\n    print(greeting(\"world\"))\n\ntest \"greeting\":\n    assert_equal(greeting(\"Ada\"), \"Hello, Ada!\")\n";
    let written = fs::create_dir_all(folder)
        .and_then(|()| fs::write(folder.join(FILE_NAME), settings))
        .and_then(|()| fs::write(folder.join("main.xe"), main));
    if let Err(problem) = written {
        eprintln!("Error: cannot create '{}': {problem}", folder.display());
        return 1;
    }
    println!("Created {}", folder.display());
    println!();
    println!("  cd {}", folder.display());
    println!("  xe run");
    println!("  xe test");
    0
}
