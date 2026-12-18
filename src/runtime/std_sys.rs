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
}

fn xe_builtin_env(name: Option<&str>, default: Option<&XeValue>) -> XeValue {
    match name {
        None => {
            let mut map = XeMap::default();
            for (key, value) in std::env::vars_os() {
                map.insert(
                    XeKey::Text(key.to_string_lossy().into_owned()),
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
            match item {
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

fn xe_sys_date(timestamp: f64) -> XeSysDate {
    if !timestamp.is_finite() || timestamp.abs() > XE_SYS_MAX_TIMESTAMP {
        xe_raise("ValueError", &format!(
            "timestamp is out of range, got {}",
            xe_format_number(timestamp)
        ));
    }
    let epoch = timestamp.floor() as i64;
    let days = epoch.div_euclid(86400);
    let rest = epoch.rem_euclid(86400);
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
    }
}

fn xe_builtin_date(timestamp: Option<XeNum>) -> XeValue {
    let date = xe_sys_date(timestamp.map_or_else(xe_sys_now, XeNum::f));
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

fn xe_builtin_format_date(timestamp: XeNum, format: &str) -> String {
    let date = xe_sys_date(timestamp.f());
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
) -> XeNum {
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
    XeNum::Int(whole) + second
}
