// XE runtime module: sys. Added to a program only when it uses one of these builtins.

static XE_SYS_CLOCK_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

const XE_SYS_MAX_TIMESTAMP: f64 = 1e14;
const XE_SYS_MAX_YEAR: f64 = 999_999.0;

const XE_SYS_WEEKDAYS: [&str; 7] =
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

const XE_SYS_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

struct XeSysDate {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    weekday: i64,
    yearday: i64,
    epoch: i64,
    offset: i64,
}

fn xe_builtin_env(name: Option<&str>, default: Option<&XeValue>) -> XeValue {
    match name {
        None => {
            let mut map = XeMap::default();
            for (key, value) in std::env::vars_os() {
                map.insert(
                    XeKey::Text(XeStr::from(key.to_string_lossy().into_owned())),
                    XeValue::from(value.to_string_lossy().into_owned()),
                );
            }
            XeValue::Map(Rc::new(RefCell::new(map)))
        }
        Some(name) => match std::env::var_os(name) {
            Some(value) => XeValue::from(value.to_string_lossy().into_owned()),
            None => default.cloned().unwrap_or(XeValue::None),
        },
    }
}

fn xe_sys_execute(mut command: std::process::Command, label: &str, input: Option<&str>) -> XeValue {
    use std::process::Stdio;
    let _ = io::stdout().flush();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::inherit() });
    let mut child = command
        .spawn()
        .unwrap_or_else(|e| xe_raise("IOError", &format!("cannot run '{}': {}", label, e)));
    let writer = match (child.stdin.take(), input) {
        (Some(mut stdin), Some(text)) => {
            let text = text.to_string();
            std::thread::Builder::new()
                .spawn(move || {
                    let _ = stdin.write_all(text.as_bytes());
                })
                .ok()
        }
        _ => None,
    };
    let output = child.wait_with_output();
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let output =
        output.unwrap_or_else(|e| xe_raise("IOError", &format!("cannot run '{}': {}", label, e)));
    xe_make_map(vec![
        (XeValue::from("code"), XeValue::from(output.status.code().unwrap_or(-1) as i64)),
        (XeValue::from("output"), XeValue::from(String::from_utf8_lossy(&output.stdout).into_owned())),
        (XeValue::from("error"), XeValue::from(String::from_utf8_lossy(&output.stderr).into_owned())),
    ])
}

fn xe_builtin_run(program: &str, args: Option<&XeValue>, input: Option<&str>) -> XeValue {
    let mut command = std::process::Command::new(program);
    if let Some(args) = args {
        for item in args.list("run").borrow().iter() {
            match &*item {
                XeValue::Text(text) => command.arg(text),
                other => command.arg(other.to_string()),
            };
        }
    }
    xe_sys_execute(command, program, input)
}

#[cfg(windows)]
fn xe_sys_shell_command(line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new("cmd");
    command.arg("/C").raw_arg(line);
    command
}

#[cfg(not(windows))]
fn xe_sys_shell_command(line: &str) -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg(line);
    command
}

fn xe_builtin_shell(command: &str, input: Option<&str>) -> XeValue {
    xe_sys_execute(xe_sys_shell_command(command), command, input)
}

fn xe_builtin_cwd() -> String {
    match std::env::current_dir() {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(e) => xe_raise("IOError", &format!("cannot get the current directory: {}", e)),
    }
}

fn xe_builtin_platform() -> String {
    std::env::consts::OS.to_string()
}

fn xe_sys_now() -> f64 {
    let now = std::time::SystemTime::now();
    match now.duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}

fn xe_builtin_time() -> XeNum {
    XeNum::Float(xe_sys_now())
}

fn xe_builtin_clock() -> XeNum {
    XeNum::Float(XE_SYS_CLOCK_START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64())
}

fn xe_builtin_sleep(seconds: XeNum) {
    let seconds = seconds.f();
    if seconds.is_nan() || seconds < 0.0 {
        xe_raise("ValueError", &format!(
            "sleep time must not be negative, got {}",
            xe_format_number(seconds)
        ));
    }
    let duration = std::time::Duration::try_from_secs_f64(seconds).unwrap_or_else(|_| {
        xe_raise("ValueError", &format!("sleep time is too long, got {}", xe_format_number(seconds)))
    });
    let _ = io::stdout().flush();
    std::thread::sleep(duration);
}

fn xe_sys_days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn xe_sys_civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn xe_sys_is_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

fn xe_sys_days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if xe_sys_is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(unix)]
fn xe_sys_local_offset(epoch: i64) -> i64 {
    #[repr(C)]
    struct Parts {
        numbers: [std::ffi::c_int; 9],
        rest: [usize; 8],
    }
    unsafe extern "C" {
        fn tzset();
        fn localtime_r(time: *const i64, parts: *mut Parts) -> *mut Parts;
    }
    let mut parts = Parts {
        numbers: [0; 9],
        rest: [0; 8],
    };
    let known = unsafe {
        tzset();
        !localtime_r(&epoch, &mut parts).is_null()
    };
    if !known {
        return 0;
    }
    let [second, minute, hour, day, month, year, ..] = parts.numbers.map(i64::from);
    let local = xe_sys_days_from_civil(year + 1900, month + 1, day) * 86400 + hour * 3600 + minute * 60 + second;
    local - epoch
}

#[cfg(windows)]
fn xe_sys_local_offset(epoch: i64) -> i64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(zone: *const u8, time: *const [u16; 8], local: *mut [u16; 8]) -> i32;
    }
    let (year, month, day) = xe_sys_civil_from_days(epoch.div_euclid(86400));
    let near = if (1602..9999).contains(&year) { year } else { 2000 + year.rem_euclid(400) };
    let rest = epoch.rem_euclid(86400);
    let day_number = xe_sys_days_from_civil(near, month, day);
    let weekday = (day_number + 4).rem_euclid(7);
    let time = [near, month, weekday, day, rest / 3600, rest % 3600 / 60, rest % 60, 0].map(|part| part as u16);
    let mut local = [0u16; 8];
    if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &time, &mut local) } == 0 {
        return 0;
    }
    let [year, month, _, day, hour, minute, second, _] = local.map(i64::from);
    let local = xe_sys_days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second;
    local - (day_number * 86400 + rest)
}

enum XeSysZone {
    Fixed(i64),
    Local,
}

impl XeSysZone {
    fn new(name: Option<&str>) -> XeSysZone {
        let name = name.unwrap_or("UTC");
        if name == "UTC" {
            return XeSysZone::Fixed(0);
        }
        if name == "local" {
            return XeSysZone::Local;
        }
        let sign = match name.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            _ => 0,
        };
        if sign != 0
            && let Some((hours, minutes)) = name[1..].split_once(':')
            && [hours, minutes].iter().all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit()))
            && let (Ok(hours), Ok(minutes)) = (hours.parse::<i64>(), minutes.parse::<i64>())
            && hours < 24
            && minutes < 60
        {
            return XeSysZone::Fixed(sign * (hours * 3600 + minutes * 60));
        }
        xe_raise("ValueError", &format!(
            "unknown time zone {name:?}; use \"UTC\", \"local\" or an offset like \"+05:30\""
        ))
    }

    fn offset(&self, epoch: i64) -> i64 {
        match self {
            XeSysZone::Fixed(offset) => *offset,
            XeSysZone::Local => xe_sys_local_offset(epoch),
        }
    }

    fn offset_of_clock(&self, clock: i64) -> i64 {
        let before = self.offset(clock - 86400);
        let after = self.offset(clock + 86400);
        [before, after].into_iter().find(|offset| self.offset(clock - offset) == *offset).unwrap_or(before)
    }
}

fn xe_sys_date(timestamp: f64, zone: Option<&str>) -> XeSysDate {
    let zone = XeSysZone::new(zone);
    if !timestamp.is_finite() || timestamp.abs() > XE_SYS_MAX_TIMESTAMP {
        xe_raise("ValueError", &format!(
            "timestamp is out of range, got {}",
            xe_format_number(timestamp)
        ));
    }
    let epoch = timestamp.floor() as i64;
    let offset = zone.offset(epoch);
    let days = (epoch + offset).div_euclid(86400);
    let rest = (epoch + offset).rem_euclid(86400);
    let (year, month, day) = xe_sys_civil_from_days(days);
    XeSysDate {
        year,
        month,
        day,
        hour: rest / 3600,
        minute: rest % 3600 / 60,
        second: rest % 60,
        weekday: (days + 3).rem_euclid(7),
        yearday: days - xe_sys_days_from_civil(year, 1, 1) + 1,
        epoch,
        offset,
    }
}

fn xe_builtin_date(timestamp: Option<XeNum>, zone: Option<&str>) -> XeValue {
    let date = xe_sys_date(timestamp.map_or_else(xe_sys_now, XeNum::f), zone);
    let field = |name: &str, value: i64| (XeValue::from(name), XeValue::from(value));
    xe_make_map(vec![
        field("year", date.year),
        field("month", date.month),
        field("day", date.day),
        field("hour", date.hour),
        field("minute", date.minute),
        field("second", date.second),
        field("weekday", date.weekday),
        field("yearday", date.yearday),
    ])
}

fn xe_sys_year_text(year: i64) -> String {
    if year < 0 { format!("-{:04}", -year) } else { format!("{:04}", year) }
}

fn xe_builtin_format_date(timestamp: XeNum, format: &str, zone: Option<&str>) -> String {
    let date = xe_sys_date(timestamp.f(), zone);
    let weekday = XE_SYS_WEEKDAYS[date.weekday as usize];
    let month = XE_SYS_MONTHS[(date.month - 1) as usize];
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&xe_sys_year_text(date.year)),
            Some('y') => out.push_str(&format!("{:02}", date.year.rem_euclid(100))),
            Some('m') => out.push_str(&format!("{:02}", date.month)),
            Some('d') => out.push_str(&format!("{:02}", date.day)),
            Some('e') => out.push_str(&format!("{:2}", date.day)),
            Some('H') => out.push_str(&format!("{:02}", date.hour)),
            Some('M') => out.push_str(&format!("{:02}", date.minute)),
            Some('S') => out.push_str(&format!("{:02}", date.second)),
            Some('j') => out.push_str(&format!("{:03}", date.yearday)),
            Some('a') => out.push_str(&weekday[..3]),
            Some('A') => out.push_str(weekday),
            Some('b') => out.push_str(&month[..3]),
            Some('B') => out.push_str(month),
            Some('F') => out.push_str(&format!(
                "{}-{:02}-{:02}",
                xe_sys_year_text(date.year),
                date.month,
                date.day
            )),
            Some('T') => {
                out.push_str(&format!("{:02}:{:02}:{:02}", date.hour, date.minute, date.second))
            }
            Some('s') => out.push_str(&date.epoch.to_string()),
            Some('z') => {
                let minutes = date.offset.abs() / 60;
                let sign = if date.offset < 0 { '-' } else { '+' };
                out.push_str(&format!("{sign}{:02}{:02}", minutes / 60, minutes % 60));
            }
            Some('%') => out.push('%'),
            Some(other) => {
                xe_raise("ValueError", &format!("unknown date format directive '%{}'", other))
            }
            None => xe_raise("ValueError", "date format ends with an unfinished '%' directive"),
        }
    }
    out
}

fn xe_sys_date_part(value: XeNum, what: &str, low: i64, high: i64, context: &str) -> i64 {
    let whole = value.whole(what);
    if whole < low || whole > high {
        xe_raise("ValueError", &format!(
            "{} must be between {} and {}{}, got {}",
            what, low, high, context, value
        ));
    }
    whole
}

fn xe_builtin_timestamp(
    year: XeNum,
    month: XeNum,
    day: XeNum,
    hour: Option<XeNum>,
    minute: Option<XeNum>,
    second: Option<XeNum>,
    zone: Option<&str>,
) -> XeNum {
    let zone = XeSysZone::new(zone);
    let max_year = XE_SYS_MAX_YEAR as i64;
    let year = xe_sys_date_part(year, "year", -max_year, max_year, "");
    let month = xe_sys_date_part(month, "month", 1, 12, "");
    let context = format!(" in month {} of {}", month, year);
    let day = xe_sys_date_part(day, "day", 1, xe_sys_days_in_month(year, month), &context);
    let hour = xe_sys_date_part(hour.unwrap_or(XeNum::Int(0)), "hour", 0, 23, "");
    let minute = xe_sys_date_part(minute.unwrap_or(XeNum::Int(0)), "minute", 0, 59, "");
    let second = second.unwrap_or(XeNum::Int(0));
    if !(0.0..60.0).contains(&second.f()) {
        xe_raise("ValueError", &format!(
            "second must be at least 0 and less than 60, got {}",
            second
        ));
    }
    let whole = xe_sys_days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60;
    let offset = zone.offset_of_clock(whole + second.f() as i64);
    XeNum::Int(whole - offset) + second
}

fn xe_builtin_flags(spec: &XeValue, given: Option<&XeValue>) -> XeValue {
    let spec: Vec<(XeKey, XeValue)> = match spec {
        XeValue::Map(map) => map.borrow().iter().cloned().collect(),
        other => xe_raise(
            "TypeError",
            &format!("flags() needs a map of flag names to default values, not {}", other.type_name()),
        ),
    };
    let mut flags: Vec<(String, XeValue)> = Vec::new();
    let mut values = XeMap::default();
    for (key, default) in spec {
        let XeKey::Text(name) = &key else {
            xe_raise("TypeError", "flags() needs text flag names");
        };
        let value = match &default {
            XeValue::List(items) => xe_list_of(items.borrow().clone()),
            XeValue::None | XeValue::Boolean(_) | XeValue::Number(_) | XeValue::Text(_) => default.clone(),
            other => xe_raise(
                "TypeError",
                &format!(
                    "the default for flag '{}' must be a boolean, number, text, list or none, not {}",
                    name,
                    other.type_name()
                ),
            ),
        };
        values.insert(key.clone(), value);
        flags.push((name.to_string(), default));
    }

    let words: Vec<String> = match given {
        None => std::env::args().skip(1).collect(),
        Some(XeValue::List(items)) => items
            .borrow()
            .iter()
            .map(|word| match &*word {
                XeValue::Text(text) => text.to_string(),
                other => xe_raise(
                    "TypeError",
                    &format!("flags() needs a list of text arguments, but one is {}", other.type_name()),
                ),
            })
            .collect(),
        Some(other) => xe_raise(
            "TypeError",
            &format!("flags() needs a list of text arguments, not {}", other.type_name()),
        ),
    };

    let command_line = given.is_none();
    let mut rest = Vec::new();
    let mut replaced: Vec<String> = Vec::new();
    let mut position = 0;
    while position < words.len() {
        let word = &words[position];
        position += 1;
        if word == "--" {
            rest.extend(words[position..].iter().map(|word| XeValue::from(word.clone())));
            break;
        }
        let body = match word.strip_prefix("--").or_else(|| word.strip_prefix('-')) {
            Some(body) if !body.is_empty() && word.parse::<f64>().is_err() => body,
            _ => {
                rest.push(XeValue::from(word.clone()));
                continue;
            }
        };
        let typed = word.split_once('=').map_or(word.as_str(), |(typed, _)| typed);
        let (written, inline) = match body.split_once('=') {
            Some((written, value)) => (written, Some(value.to_string())),
            None => (body, None),
        };
        let wanted = written.replace('_', "-");
        let Some((name, default)) = flags.iter().find(|(name, _)| name.replace('_', "-") == wanted) else {
            if wanted == "help" || wanted == "h" {
                xe_sys_print_flag_help(&flags);
            }
            let known: Vec<String> = flags.iter().map(|(name, _)| format!("--{}", name.replace('_', "-"))).collect();
            let hint = if known.is_empty() {
                "this program takes no flags".to_string()
            } else {
                format!("the flags are {}", known.join(", "))
            };
            xe_sys_flag_error(command_line, &format!("unknown flag '{}'; {}", typed, hint));
        };
        let shown = format!("--{}", name.replace('_', "-"));
        let key = XeKey::Text(XeStr::from(name));
        if let XeValue::Boolean(_) = default {
            let value = match inline.as_deref() {
                None | Some("true") => true,
                Some("false") => false,
                Some(other) => xe_sys_flag_error(
                    command_line,
                    &format!("flag {} is true or false, not '{}'", shown, other),
                ),
            };
            values.insert(key, XeValue::Boolean(value));
            continue;
        }
        let text = match inline {
            Some(text) => text,
            None if position < words.len() => {
                position += 1;
                words[position - 1].clone()
            }
            None => xe_sys_flag_error(command_line, &format!("flag {} needs a value", shown)),
        };
        let value = match default {
            XeValue::Number(_) => match (text.trim().parse::<i64>(), text.trim().parse::<f64>()) {
                (Ok(whole), _) => XeValue::from(whole),
                (_, Ok(number)) if number.is_finite() => XeValue::from(number),
                _ => xe_sys_flag_error(
                    command_line,
                    &format!("flag {} needs a number, not '{}'", shown, text),
                ),
            },
            XeValue::List(_) => {
                if !replaced.contains(name) {
                    replaced.push(name.clone());
                    values.insert(key.clone(), xe_list(Vec::new()));
                }
                if let Some(list) = values.get(&key) {
                    list.list("flags()").borrow_mut().push_back(XeValue::from(text));
                }
                continue;
            }
            _ => XeValue::from(text),
        };
        values.insert(key, value);
    }
    xe_list(vec![XeValue::Map(Rc::new(RefCell::new(values))), xe_list(rest)])
}

fn xe_sys_program_name() -> String {
    let stem = std::env::args().next().and_then(|path| {
        std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
    });
    let launched_by_xe = match (std::env::var_os("XE_PROGRAM_EXE"), std::env::current_exe()) {
        (Some(expected), Ok(actual)) => {
            let actual = std::fs::canonicalize(&actual).unwrap_or(actual);
            std::path::Path::new(&expected) == actual
        }
        _ => false,
    };
    if launched_by_xe {
        if let Some(name) = std::env::var("XE_PROGRAM_NAME").ok().filter(|name| !name.is_empty()) {
            return name;
        }
    }
    stem.unwrap_or_else(|| "program".to_string())
}

fn xe_sys_flag_error(command_line: bool, message: &str) -> ! {
    if !command_line {
        xe_raise("ValueError", message);
    }
    let program = xe_sys_program_name();
    let _ = io::stdout().flush();
    let _ = writeln!(
        io::stderr().lock(),
        "{}: {}\nRun '{} --help' to see the flags.",
        program, message, program
    );
    std::process::exit(2);
}

fn xe_sys_print_flag_help(flags: &[(String, XeValue)]) -> ! {
    let program = xe_sys_program_name();
    let mut lines = Vec::new();
    for (name, default) in flags {
        let flag = format!("--{}", name.replace('_', "-"));
        let (usage, note) = match default {
            XeValue::Boolean(true) => (format!("{}=false", flag), "default: true".to_string()),
            XeValue::Boolean(_) => (flag, String::new()),
            XeValue::Number(n) => (format!("{} <number>", flag), format!("default: {}", n)),
            XeValue::Text(text) if text.is_empty() => (format!("{} <text>", flag), String::new()),
            XeValue::Text(text) => (format!("{} <text>", flag), format!("default: {}", text)),
            XeValue::List(items) if items.borrow().is_empty() => {
                (format!("{} <text>", flag), "can be given more than once".to_string())
            }
            XeValue::List(_) => (format!("{} <text>", flag), format!("can be given more than once, default: {}", default)),
            _ => (format!("{} <text>", flag), String::new()),
        };
        lines.push((usage, note));
    }
    let width = lines.iter().map(|(usage, _)| usage.len()).max().unwrap_or(0);
    let mut out = format!("Usage: {} [flags] [arguments]\n", program);
    if !lines.is_empty() {
        out.push_str("\nFlags:\n");
        for (usage, note) in lines {
            if note.is_empty() {
                out.push_str(&format!("  {}\n", usage));
            } else {
                out.push_str(&format!("  {:<width$}  {}\n", usage, note, width = width));
            }
        }
    }
    print!("{}", out);
    let _ = io::stdout().flush();
    std::process::exit(0);
}

const XE_SYS_LOG_LEVELS: [&str; 4] = ["debug", "info", "warn", "error"];

static XE_SYS_LOG_LEVEL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
static XE_SYS_LOG_FILE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

fn xe_sys_log_file() -> std::sync::MutexGuard<'static, Option<std::fs::File>> {
    XE_SYS_LOG_FILE.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn xe_sys_log(level: usize, args: Vec<XeValue>) {
    if level < XE_SYS_LOG_LEVEL.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let message = args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
    let date = xe_sys_date(xe_sys_now(), None);
    let line = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z {:<5} {}\n",
        date.year,
        date.month,
        date.day,
        date.hour,
        date.minute,
        date.second,
        XE_SYS_LOG_LEVELS[level].to_uppercase(),
        message
    );
    let written = xe_sys_log_file().as_mut().map(|file| file.write_all(line.as_bytes()));
    match written {
        Some(Ok(())) => {}
        Some(Err(e)) => xe_raise("IOError", &format!("cannot write to the log file: {}", e)),
        None => {
            let _ = io::stdout().flush();
            let _ = io::stderr().lock().write_all(line.as_bytes());
        }
    }
}

fn xe_builtin_log_debug(args: Vec<XeValue>) {
    xe_sys_log(0, args);
}

fn xe_builtin_log_info(args: Vec<XeValue>) {
    xe_sys_log(1, args);
}

fn xe_builtin_log_warn(args: Vec<XeValue>) {
    xe_sys_log(2, args);
}

fn xe_builtin_log_error(args: Vec<XeValue>) {
    xe_sys_log(3, args);
}

fn xe_builtin_log_level(name: &str) {
    let lowered = name.trim().to_lowercase();
    let Some(level) = XE_SYS_LOG_LEVELS.iter().position(|known| *known == lowered) else {
        xe_raise(
            "ValueError",
            &format!("unknown log level '{}'; use \"debug\", \"info\", \"warn\" or \"error\"", name),
        );
    };
    XE_SYS_LOG_LEVEL.store(level, std::sync::atomic::Ordering::Relaxed);
}

fn xe_builtin_log_to(path: &XeValue) {
    let file = match path {
        XeValue::None => None,
        XeValue::Text(path) => Some(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path.as_str())
                .unwrap_or_else(|e| xe_raise("IOError", &format!("cannot open log file '{}': {}", path, e))),
        ),
        other => xe_raise(
            "TypeError",
            &format!("log_to() needs a file path or none, not {}", other.type_name()),
        ),
    };
    *xe_sys_log_file() = file;
}
