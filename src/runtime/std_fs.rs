// XE runtime module: fs. Added to a program only when it uses one of these builtins.

fn xe_fs_fail(action: &str, path: &str, error: std::io::Error) -> ! {
    xe_raise("IOError", &format!("cannot {} '{}': {}", action, path, error))
}

fn xe_fs_fail_pair(action: &str, from: &str, to: &str, error: std::io::Error) -> ! {
    xe_raise("IOError", &format!("cannot {} '{}' to '{}': {}", action, from, to, error))
}

fn xe_fs_text(text: &std::ffi::OsStr) -> String {
    text.to_string_lossy().into_owned()
}

fn xe_fs_bytes(name: &str, value: &XeValue) -> Vec<u8> {
    let XeValue::List(items) = value else {
        xe_raise("TypeError", &format!("{}() needs a list of bytes, got {}", name, value.type_name()));
    };
    let items = items.borrow();
    let mut bytes = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match &*item {
            XeValue::Number(n) if n.as_whole().is_some_and(|b| (0..=255).contains(&b)) => {
                bytes.push(n.as_whole().unwrap() as u8)
            }
            XeValue::Number(n) => xe_raise("ValueError", &format!(
                "{}() needs whole numbers from 0 to 255, but item {} is {}",
                name,
                index,
                n
            )),
            other => xe_raise("TypeError", &format!(
                "{}() needs whole numbers from 0 to 255, but item {} is {} ({})",
                name,
                index,
                other.type_name(),
                other
            )),
        }
    }
    bytes
}

fn xe_fs_metadata(action: &str, path: &str) -> std::fs::Metadata {
    std::fs::metadata(path).unwrap_or_else(|e| xe_fs_fail(action, path, e))
}

fn xe_builtin_read_lines(path: &str) -> XeValue {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| xe_fs_fail("read file", path, e));
    xe_list(text.lines().map(|line| XeValue::from(line.to_string())).collect())
}

fn xe_builtin_read_bytes(path: &str) -> XeValue {
    let bytes = std::fs::read(path).unwrap_or_else(|e| xe_fs_fail("read file", path, e));
    xe_list(bytes.into_iter().map(|b| XeValue::Number(XeNum::from(b))).collect())
}

fn xe_builtin_write_bytes(path: &str, bytes: &XeValue) {
    let bytes = xe_fs_bytes("write_bytes", bytes);
    if let Err(e) = std::fs::write(path, bytes) {
        xe_fs_fail("write file", path, e);
    }
}

fn xe_builtin_append_bytes(path: &str, bytes: &XeValue) {
    let bytes = xe_fs_bytes("append_bytes", bytes);
    let result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(&bytes));
    if let Err(e) = result {
        xe_fs_fail("append to file", path, e);
    }
}

fn xe_builtin_list_dir(path: &str) -> XeValue {
    let entries = std::fs::read_dir(path).unwrap_or_else(|e| xe_fs_fail("list directory", path, e));
    let mut names = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => names.push(xe_fs_text(&entry.file_name())),
            Err(e) => xe_fs_fail("list directory", path, e),
        }
    }
    names.sort();
    xe_list(names.into_iter().map(XeValue::from).collect())
}

fn xe_builtin_make_dir(path: &str) {
    if let Err(e) = std::fs::create_dir_all(path) {
        xe_fs_fail("create directory", path, e);
    }
}

fn xe_builtin_remove_file(path: &str) {
    if let Err(e) = std::fs::remove_file(path) {
        xe_fs_fail("remove file", path, e);
    }
}

fn xe_builtin_remove_dir(path: &str, recursive: Option<bool>) {
    let result = if recursive.unwrap_or(false) {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_dir(path)
    };
    if let Err(e) = result {
        xe_fs_fail("remove directory", path, e);
    }
}

fn xe_builtin_rename(from: &str, to: &str) {
    if let Err(e) = std::fs::rename(from, to) {
        xe_fs_fail_pair("rename", from, to, e);
    }
}

fn xe_builtin_copy_file(from: &str, to: &str) {
    if let Err(e) = std::fs::copy(from, to) {
        xe_fs_fail_pair("copy file", from, to, e);
    }
}

fn xe_builtin_is_file(path: &str) -> bool {
    std::path::Path::new(path).is_file()
}

fn xe_builtin_is_dir(path: &str) -> bool {
    std::path::Path::new(path).is_dir()
}

fn xe_builtin_file_size(path: &str) -> XeNum {
    XeNum::Int(i64::try_from(xe_fs_metadata("get the size of", path).len()).unwrap_or(i64::MAX))
}

fn xe_builtin_file_modified(path: &str) -> XeNum {
    let action = "get the modification time of";
    let time = xe_fs_metadata(action, path).modified().unwrap_or_else(|e| xe_fs_fail(action, path, e));
    XeNum::Float(match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    })
}

fn xe_builtin_path_join(parts: Vec<XeValue>) -> String {
    let mut joined = std::path::PathBuf::new();
    for (index, part) in parts.iter().enumerate() {
        match part {
            XeValue::Text(text) => joined.push(text),
            other => xe_raise("TypeError", &format!(
                "path_join() needs text parts, but part {} is {} ({})",
                index,
                other.type_name(),
                other
            )),
        }
    }
    xe_fs_text(joined.as_os_str())
}

fn xe_builtin_path_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(xe_fs_text).unwrap_or_default()
}

fn xe_builtin_path_parent(path: &str) -> String {
    std::path::Path::new(path).parent().map(|p| xe_fs_text(p.as_os_str())).unwrap_or_default()
}

fn xe_builtin_path_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(xe_fs_text).unwrap_or_default()
}

fn xe_builtin_path_extension(path: &str) -> String {
    std::path::Path::new(path).extension().map(xe_fs_text).unwrap_or_default()
}

fn xe_builtin_absolute_path(path: &str) -> String {
    match std::path::absolute(path) {
        Ok(absolute) => xe_fs_text(absolute.as_os_str()),
        Err(e) => xe_fs_fail("make an absolute path from", path, e),
    }
}

fn xe_builtin_temp_dir() -> String {
    xe_fs_text(std::env::temp_dir().as_os_str())
}
