mod support;
use support::{error_of, output_of, run_full, scratch_dir};
use std::process::{Command, Stdio};

fn run_with_env(source: &str, vars: &[(&str, &str)]) -> String {
    let dir = scratch_dir();
    let file = dir.join("input.xe");
    std::fs::write(&file, source).expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .envs(vars.iter().copied())
        .env_remove("XE_SYS_TEST_UNSET")
        .current_dir(&dir)
        .arg("run")
        .arg(&file)
        .stdin(Stdio::null())
        .output()
        .expect("run xe");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn env_reads_one_variable() {
    let source = "print(env(\"XE_SYS_TEST_A\"))\nprint(\"XE_SYS_TEST_B\".env())\n";
    let vars = [("XE_SYS_TEST_A", "hello world"), ("XE_SYS_TEST_B", "")];
    assert_eq!(run_with_env(source, &vars), "hello world\n\n");
}

#[test]
fn env_returns_none_or_the_default_when_unset() {
    let source = "print(env(\"XE_SYS_TEST_UNSET\"))\nprint(env(\"XE_SYS_TEST_UNSET\", \"fallback\"))\nprint(env(\"XE_SYS_TEST_UNSET\", 5) + 1)\nprint(env(\"XE_SYS_TEST_A\", \"fallback\"))\nprint(env(\"\"), env(\"A=B\"))\n";
    assert_eq!(
        run_with_env(source, &[("XE_SYS_TEST_A", "set")]),
        "none\nfallback\n6\nset\nnone none\n"
    );
}

#[test]
fn env_without_arguments_returns_every_variable() {
    let source = "all = env()\nprint(type(all), all[\"XE_SYS_TEST_A\"], has_key(all, \"XE_SYS_TEST_UNSET\"))\nprint(length(all) >= 1)\n";
    assert_eq!(run_with_env(source, &[("XE_SYS_TEST_A", "1=2")]), "map 1=2 false\ntrue\n");
}

#[test]
fn env_works_as_a_value() {
    let source = "f = env\nprint(f(\"XE_SYS_TEST_A\"), f(\"XE_SYS_TEST_UNSET\", \"d\"), type(f()))\n";
    assert_eq!(run_with_env(source, &[("XE_SYS_TEST_A", "v")]), "v d map\n");
}

#[cfg(unix)]
#[test]
fn env_converts_invalid_unicode_lossily() {
    use std::os::unix::ffi::OsStrExt;
    let dir = scratch_dir();
    let file = dir.join("input.xe");
    std::fs::write(&file, "print(env(\"XE_SYS_TEST_BYTES\"))\nprint(env()[\"XE_SYS_TEST_BYTES\"])\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .env("XE_SYS_TEST_BYTES", std::ffi::OsStr::from_bytes(b"a\xffb"))
        .arg("run")
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "a\u{fffd}b\na\u{fffd}b\n");
}

#[cfg(unix)]
#[test]
fn run_captures_output_error_and_exit_code() {
    let source = "r = run(\"sh\", [\"-c\", \"echo out; echo err >&2; exit 3\"])\nprint(r)\nprint(r[\"code\"] + 1)\n";
    assert_eq!(
        output_of(source),
        "{\"code\": 3, \"output\": \"out\\n\", \"error\": \"err\\n\"}\n4\n"
    );
}

#[cfg(unix)]
#[test]
fn run_passes_arguments_without_a_shell() {
    let source = "print(run(\"echo\", [\"a b\", \"$HOME\", \"*\", 1, 2.5, true, none, [1, \"x\"]])[\"output\"])\nprint(run(\"echo\")[\"output\"] == \"\\n\")\nprint(run(\"echo\", [])[\"output\"] == \"\\n\")\n";
    assert_eq!(output_of(source), "a b $HOME * 1 2.5 true none [1, \"x\"]\n\ntrue\ntrue\n");
}

#[cfg(unix)]
#[test]
fn run_sends_input_to_the_program() {
    let source = "print(run(\"cat\", [], \"line 1\\nline 2\"))\nprint(run(\"cat\", [], \"\")[\"output\"] == \"\")\n";
    assert_eq!(
        output_of(source),
        "{\"code\": 0, \"output\": \"line 1\\nline 2\", \"error\": \"\"}\ntrue\n"
    );
}

#[cfg(unix)]
#[test]
fn run_inherits_standard_input_without_input() {
    let outcome = run_full("print(run(\"cat\")[\"output\"])\n", "from parent", &[]);
    assert_eq!(outcome.stdout, "from parent\n");
}

#[cfg(unix)]
#[test]
fn run_flushes_our_output_first() {
    let source = "write(\"before \")\nr = run(\"echo\", [\"x\"])\nprint(\"after\")\n";
    assert_eq!(output_of(source), "before after\n");
}

#[cfg(unix)]
#[test]
fn run_does_not_deadlock_on_large_streams() {
    let source = "big = join([\"0123456789\" for i in range(0, 50000)], \"\")\nr = shell(\"cat; head -c 300000 /dev/zero >&2\", big)\nprint(length(r[\"output\"]), length(r[\"error\"]), r[\"code\"])\nr = shell(\"exit 0\", big)\nprint(r)\n";
    assert_eq!(
        output_of(source),
        "500000 300000 0\n{\"code\": 0, \"output\": \"\", \"error\": \"\"}\n"
    );
}

#[cfg(unix)]
#[test]
fn run_reports_a_signal_as_minus_one() {
    assert_eq!(output_of("print(shell(\"kill -9 $$\")[\"code\"])\n"), "-1\n");
}

#[cfg(unix)]
#[test]
fn run_converts_invalid_output_lossily() {
    assert_eq!(output_of("print(shell(\"printf 'a\\\\377b'\")[\"output\"])\n"), "a\u{fffd}b\n");
}

#[test]
fn run_fails_when_the_program_cannot_start() {
    let error = error_of("run(\"xe_no_such_program_xyz\", [\"a\"])\n");
    assert!(error.contains("cannot run 'xe_no_such_program_xyz': "), "{error}");
    assert!(error.contains("line 1"), "{error}");
}

#[test]
fn run_failure_can_be_caught() {
    let source = "try:\n    run(\"xe_no_such_program_xyz\")\ncatch e:\n    print(starts_with(e, \"cannot run 'xe_no_such_program_xyz': \"))\ntry:\n    run(\"\")\ncatch e:\n    print(starts_with(e, \"cannot run '': \"))\n";
    assert_eq!(output_of(source), "true\ntrue\n");
}

#[test]
fn run_requires_a_list_of_arguments() {
    let source = "f = run\ntry:\n    f(\"echo\", \"x\")\ncatch e:\n    print(e)\n";
    assert_eq!(output_of(source), "run expected a list, got text\n");
}

#[cfg(unix)]
#[test]
fn run_and_shell_work_as_methods_and_values() {
    let source = "print(\"echo\".run([\"m\"])[\"output\"].trim())\nprint(\"echo s\".shell()[\"output\"].trim())\nf = run\ng = shell\nprint(f(\"cat\", [], \"v\")[\"output\"], g(\"cat\", \"w\")[\"output\"])\n";
    assert_eq!(output_of(source), "m\ns\nv w\n");
}

#[cfg(unix)]
#[test]
fn shell_runs_a_command_line() {
    let source = "r = shell(\"echo a | tr a b; echo $((2 + 3)) >&2; exit 7\")\nprint(r)\nprint(shell(\"tr a-z A-Z\", \"hello\")[\"output\"])\n";
    assert_eq!(
        output_of(source),
        "{\"code\": 7, \"output\": \"b\\n\", \"error\": \"5\\n\"}\nHELLO\n"
    );
}

#[cfg(unix)]
#[test]
fn shell_reports_an_unknown_command_through_the_exit_code() {
    let source = "r = shell(\"xe_no_such_program_xyz\")\nprint(r[\"code\"], r[\"output\"] == \"\", r[\"error\"] != \"\")\n";
    assert_eq!(output_of(source), "127 true true\n");
}

#[test]
fn cwd_is_the_current_directory() {
    let dir = scratch_dir();
    let file = dir.join("input.xe");
    std::fs::write(&file, "f = cwd\nprint(cwd())\nprint(f() == cwd(), type(cwd()))\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .current_dir(&dir)
        .arg("run")
        .arg(&file)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let mut lines = stdout.lines();
    let reported = std::fs::canonicalize(lines.next().unwrap_or("")).ok();
    let expected = std::fs::canonicalize(&dir).ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(expected.is_some());
    assert_eq!(reported, expected);
    assert_eq!(lines.next(), Some("true text"));
}

#[test]
fn platform_names_the_operating_system() {
    let expected = std::env::consts::OS;
    assert_eq!(output_of("f = platform\nprint(platform(), f())\n"), format!("{expected} {expected}\n"));
    if cfg!(target_os = "linux") {
        assert_eq!(expected, "linux");
    }
}

#[test]
fn time_is_the_current_unix_time() {
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let source = "f = time\nt = time()\nprint(t > 1700000000, f() >= t, type(t))\nprint(t)\n";
    let output = output_of(source);
    let mut lines = output.lines();
    assert_eq!(lines.next(), Some("true true number"));
    let reported: f64 = lines.next().unwrap().parse().unwrap();
    assert!(reported >= before - 1.0 && reported < before + 600.0, "{reported} vs {before}");
}

#[test]
fn clock_never_goes_backwards() {
    let source = "a = clock()\nok = a >= 0 and a < 5\nlast = a\nrepeat 1000 times:\n    now = clock()\n    if now < last:\n        ok = false\n    last = now\nf = clock\nprint(ok, f() >= last)\n";
    assert_eq!(output_of(source), "true true\n");
}

#[test]
fn sleep_pauses_the_program() {
    let source = "write(\"a\")\nstart = clock()\nsleep(0.05)\nsleep(0)\nwaited = clock() - start\nprint(waited >= 0.05, waited < 5)\nf = sleep\nprint(f(0))\n";
    assert_eq!(output_of(source), "atrue true\nnone\n");
}

#[test]
fn sleep_rejects_negative_and_invalid_times() {
    let error = error_of("sleep(-1)\n");
    assert!(error.contains("sleep time must not be negative, got -1"), "{error}");
    let source = "try:\n    sleep(-0.5)\ncatch e:\n    print(e)\ntry:\n    sleep(convert(\"NaN\", \"number\"))\ncatch e:\n    print(starts_with(e, \"sleep time must not be negative\"))\ntry:\n    sleep(10.0 ** 300)\ncatch e:\n    print(starts_with(e, \"sleep time is too long\"))\n";
    assert_eq!(
        output_of(source),
        "sleep time must not be negative, got -0.5\ntrue\ntrue\n"
    );
}

#[test]
fn date_of_the_epoch() {
    assert_eq!(
        output_of("print(date(0))\n"),
        "{\"year\": 1970, \"month\": 1, \"day\": 1, \"hour\": 0, \"minute\": 0, \"second\": 0, \"weekday\": 3, \"yearday\": 1}\n"
    );
}

#[test]
fn date_handles_leap_years() {
    let source = "d = date(951782400)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"weekday\"], d[\"yearday\"])\nd = date(978307199)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"hour\"], d[\"minute\"], d[\"second\"], d[\"weekday\"], d[\"yearday\"])\nd = date(4107542400)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"yearday\"])\nd = date(1709164800)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"weekday\"])\n";
    assert_eq!(
        output_of(source),
        "2000 2 29 1 60\n2000 12 31 23 59 59 6 366\n2100 3 1 60\n2024 2 29 3\n"
    );
}

#[test]
fn date_handles_times_before_1970() {
    let source = "print(date(-1))\nd = date(-2208988800)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"weekday\"], d[\"yearday\"])\nd = date(-62135596800)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"weekday\"])\nd = date(-0.5)\nprint(d[\"year\"], d[\"second\"])\n";
    assert_eq!(
        output_of(source),
        "{\"year\": 1969, \"month\": 12, \"day\": 31, \"hour\": 23, \"minute\": 59, \"second\": 59, \"weekday\": 2, \"yearday\": 365}\n1900 1 1 0 1\n1 1 1 0\n1969 59\n"
    );
}

#[test]
fn date_drops_fractions_of_a_second() {
    let source = "d = date(1700000000.999)\nprint(d[\"year\"], d[\"month\"], d[\"day\"], d[\"hour\"], d[\"minute\"], d[\"second\"], d[\"weekday\"], d[\"yearday\"])\n";
    assert_eq!(output_of(source), "2023 11 14 22 13 20 1 318\n");
}

#[test]
fn date_without_arguments_is_now() {
    let source = "d = date()\nnow = time()\nback = timestamp(d[\"year\"], d[\"month\"], d[\"day\"], d[\"hour\"], d[\"minute\"], d[\"second\"])\nprint(d[\"year\"] >= 2023, now - back >= 0, now - back < 60, keys(d))\nf = date\nprint(f(0)[\"year\"], f()[\"year\"] == d[\"year\"] or f()[\"year\"] == d[\"year\"] + 1)\n";
    assert_eq!(
        output_of(source),
        "true true true [\"year\", \"month\", \"day\", \"hour\", \"minute\", \"second\", \"weekday\", \"yearday\"]\n1970 true\n"
    );
}

#[test]
fn date_rejects_timestamps_out_of_range() {
    let source = "try:\n    date(10 ** 15)\ncatch e:\n    print(e)\ntry:\n    date(convert(\"NaN\", \"number\"))\ncatch e:\n    print(starts_with(e, \"timestamp is out of range\"))\ntry:\n    format_date(0 - 10 ** 15, \"%Y\")\ncatch e:\n    print(e)\n";
    assert_eq!(
        output_of(source),
        "timestamp is out of range, got 1000000000000000\ntrue\ntimestamp is out of range, got -1000000000000000\n"
    );
}

#[test]
fn format_date_supports_every_directive() {
    let source = "t = 1709631909\nprint(format_date(t, \"%Y|%y|%m|%d|%e|%H|%M|%S|%j|%a|%A|%b|%B|%F|%T|%s|%%\"))\n";
    assert_eq!(
        output_of(source),
        "2024|24|03|05| 5|09|45|09|065|Tue|Tuesday|Mar|March|2024-03-05|09:45:09|1709631909|%\n"
    );
}

#[test]
fn format_date_keeps_other_text() {
    let source = "print(format_date(0, \"\") == \"\")\nprint(format_date(0, \"no directives: é ✓\"))\nprint(format_date(86399.9, \"at %T on %A, %e %B %Y (%s)\"))\nprint(format_date(0, \"100%%Y\"))\n";
    assert_eq!(
        output_of(source),
        "true\nno directives: é ✓\nat 23:59:59 on Thursday,  1 January 1970 (86399)\n100%Y\n"
    );
}

#[test]
fn format_date_names_every_weekday_and_month() {
    let source = "days = [format_date(i * 86400, \"%a\") for i in range(0, 7)]\nprint(join(days, \" \"))\nmonths = [format_date(timestamp(2023, m, 1), \"%b\") for m in range(1, 13)]\nprint(join(months, \" \"))\n";
    assert_eq!(
        output_of(source),
        "Thu Fri Sat Sun Mon Tue Wed\nJan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec\n"
    );
}

#[test]
fn format_date_handles_old_and_far_dates() {
    let source = "print(format_date(-1, \"%F %T %s %y %j\"))\nprint(format_date(timestamp(987, 6, 5), \"%Y %F %y\"))\nprint(format_date(timestamp(12345, 1, 2), \"%F\"))\nprint(format_date(timestamp(-44, 3, 15), \"%F %y\"))\n";
    assert_eq!(
        output_of(source),
        "1969-12-31 23:59:59 -1 69 365\n0987 0987-06-05 87\n12345-01-02\n-0044-03-15 56\n"
    );
}

#[test]
fn format_date_rejects_unknown_directives() {
    let error = error_of("print(format_date(0, \"%Y %Q\"))\n");
    assert!(error.contains("unknown date format directive '%Q'"), "{error}");
    let source = "try:\n    format_date(0, \"%é\")\ncatch e:\n    print(e)\ntry:\n    format_date(0, \"50%\")\ncatch e:\n    print(e)\n";
    assert_eq!(
        output_of(source),
        "unknown date format directive '%é'\ndate format ends with an unfinished '%' directive\n"
    );
}

#[test]
fn format_date_works_as_a_method_and_value() {
    let source = "t = 951782400\nprint(t.format_date(\"%F\"))\nf = format_date\nprint(f(t, \"%A\"))\n";
    assert_eq!(output_of(source), "2000-02-29\nTuesday\n");
}

#[test]
fn timestamp_builds_known_moments() {
    let source = "print(timestamp(1970, 1, 1))\nprint(timestamp(2000, 2, 29))\nprint(timestamp(2023, 11, 14, 22, 13, 20))\nprint(timestamp(1969, 12, 31, 23, 59, 59))\nprint(timestamp(1900, 1, 1))\nprint(timestamp(2024, 12, 31, 23))\nprint(timestamp(2024, 12, 31, 23, 59))\nprint(timestamp(1970, 1, 1, 0, 0, 1.5))\nprint(timestamp(1969, 12, 31, 23, 59, 59.5))\n";
    assert_eq!(
        output_of(source),
        "0\n951782400\n1700000000\n-1\n-2208988800\n1735686000\n1735689540\n1.5\n-0.5\n"
    );
}

#[test]
fn timestamp_and_date_round_trip() {
    let source = "ok = true\nfor t in [0, 1, -1, 59, 86399, 86400, -86400, -86401, 951782399, 951782400, 951868800, 1709251199, 4102444800, -2203891200, -11644473600, 253402300799, -62167219200, -99999999999]:\n    d = date(t)\n    back = timestamp(d[\"year\"], d[\"month\"], d[\"day\"], d[\"hour\"], d[\"minute\"], d[\"second\"])\n    if back != t:\n        ok = false\n        print(t, back)\nprint(ok)\n";
    assert_eq!(output_of(source), "true\n");
}

#[test]
fn timestamp_checks_every_day_of_a_leap_cycle() {
    let source = "ok = true\nt = timestamp(1896, 1, 1)\nlast = date(t - 86400)\nrepeat 3000 times:\n    d = date(t)\n    same_month = d[\"month\"] == last[\"month\"] and d[\"day\"] == last[\"day\"] + 1\n    new_month = d[\"day\"] == 1 and (d[\"month\"] == last[\"month\"] + 1 or (d[\"month\"] == 1 and last[\"month\"] == 12 and d[\"year\"] == last[\"year\"] + 1))\n    if not (same_month or new_month) or d[\"weekday\"] != (last[\"weekday\"] + 1) % 7 or timestamp(d[\"year\"], d[\"month\"], d[\"day\"]) != t:\n        ok = false\n    last = d\n    t = t + 86400\nprint(ok, last[\"year\"], last[\"month\"], last[\"day\"])\n";
    assert_eq!(output_of(source), "true 1904 3 19\n");
}

#[test]
fn timestamp_rejects_values_out_of_range() {
    let cases = [
        ("timestamp(2023, 0, 1)", "month must be between 1 and 12, got 0"),
        ("timestamp(2023, 13, 1)", "month must be between 1 and 12, got 13"),
        ("timestamp(2023, 2, 29)", "day must be between 1 and 28 in month 2 of 2023, got 29"),
        ("timestamp(2024, 2, 30)", "day must be between 1 and 29 in month 2 of 2024, got 30"),
        ("timestamp(1900, 2, 29)", "day must be between 1 and 28 in month 2 of 1900, got 29"),
        ("timestamp(2023, 4, 31)", "day must be between 1 and 30 in month 4 of 2023, got 31"),
        ("timestamp(2023, 1, 0)", "day must be between 1 and 31 in month 1 of 2023, got 0"),
        ("timestamp(2023, 1, 1, 24)", "hour must be between 0 and 23, got 24"),
        ("timestamp(2023, 1, 1, -1)", "hour must be between 0 and 23, got -1"),
        ("timestamp(2023, 1, 1, 0, 60)", "minute must be between 0 and 59, got 60"),
        ("timestamp(2023, 1, 1, 0, 0, 60)", "second must be at least 0 and less than 60, got 60"),
        ("timestamp(2023, 1, 1, 0, 0, -0.5)", "second must be at least 0 and less than 60, got -0.5"),
        ("timestamp(2023, 1, 1, 0, 0, convert(\"NaN\", \"number\"))", "second must be at least 0 and less than 60, got NaN"),
        ("timestamp(2023.5, 1, 1)", "year must be a whole number, got 2023.5"),
        ("timestamp(2023, 1.5, 1)", "month must be a whole number, got 1.5"),
        ("timestamp(2023, 1, 1.5)", "day must be a whole number, got 1.5"),
        ("timestamp(2023, 1, 1, 1.5)", "hour must be a whole number, got 1.5"),
        ("timestamp(2023, 1, 1, 1, 1.5)", "minute must be a whole number, got 1.5"),
        ("timestamp(1000000, 1, 1)", "year must be between -999999 and 999999, got 1000000"),
    ];
    let mut source = String::new();
    let mut expected = String::new();
    for (call, message) in cases {
        source.push_str(&format!("try:\n    {call}\ncatch e:\n    print(e)\n"));
        expected.push_str(message);
        expected.push('\n');
    }
    assert_eq!(output_of(&source), expected);
}

#[test]
fn timestamp_error_stops_the_program() {
    let error = error_of("print(timestamp(2023, 2, 30))\n");
    assert!(error.contains("day must be between 1 and 28 in month 2 of 2023, got 30"), "{error}");
}

#[test]
fn timestamp_works_as_a_method_and_value() {
    let source = "y = 2000\nprint(y.timestamp(2, 29))\nf = timestamp\nprint(f(2000, 2, 29, 1), f(1970, 1, 2, 0, 0, 0.25))\nd = date(timestamp(999999, 12, 31, 23, 59, 59))\nprint(d[\"year\"], d[\"yearday\"])\nd = date(timestamp(-999999, 1, 1))\nprint(d[\"year\"], d[\"month\"], d[\"day\"])\n";
    assert_eq!(output_of(source), "951782400\n951786000 86400.25\n999999 365\n-999999 1 1\n");
}

#[test]
fn assert_and_assert_equal() {
    assert_eq!(
        output_of("assert(1 + 1 == 2)\nassert_equal([1, \"a\"], [1, \"a\"])\ntry:\n    assert(false, \"boom\")\ncatch e:\n    print(e)\nf = assert\nf(true)\nprint(\"done\")\n"),
        "assertion failed: boom\ndone\n"
    );
    assert!(error_of("assert(0)\n").contains("at line 1: assertion failed"));
    assert!(error_of("assert(length([]) > 0, \"list is empty\")\n").contains("assertion failed: list is empty"));
    assert!(error_of("assert_equal(0.1 + 0.2, 0.3)\n").contains("assertion failed: expected 0.3, got 0.30000000000000004"));
    assert!(error_of("assert_equal(\"a\", \"b\", \"names\")\n").contains("assertion failed: names: expected \"b\", got \"a\""));
}

#[test]
fn xe_test_runs_every_test_file() {
    let dir = scratch_dir();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    std::fs::write(dir.join("math_test.xe"), "assert_equal(1 + 1, 2)\nprint(\"quiet\")\n").unwrap();
    std::fs::write(dir.join("lib/data.txt"), "hi").unwrap();
    std::fs::write(dir.join("lib/text_test.xe"), "assert(read_file(\"data.txt\") == \"hi\")\n").unwrap();
    std::fs::write(dir.join(".hidden/skip_test.xe"), "assert(false)\n").unwrap();
    std::fs::write(dir.join("helper.xe"), "assert(false)\n").unwrap();
    let run = |path: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
            .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
            .arg("test")
            .arg(path)
            .output()
            .expect("run xe test")
    };

    let passing = run(&dir);
    let stdout = String::from_utf8_lossy(&passing.stdout);
    assert!(passing.status.success(), "{stdout}");
    assert!(stdout.contains("math_test.xe ... ok"), "{stdout}");
    assert!(stdout.contains("text_test.xe ... ok"), "{stdout}");
    assert!(!stdout.contains("skip_test") && !stdout.contains("helper") && !stdout.contains("quiet"), "{stdout}");
    assert!(stdout.contains("test result: ok. 2 passed; 0 failed"), "{stdout}");

    std::fs::write(dir.join("lib/fail_test.xe"), "assert_equal(2 * 2, 5, \"math\")\n").unwrap();
    let failing = run(&dir);
    let stdout = String::from_utf8_lossy(&failing.stdout);
    let stderr = String::from_utf8_lossy(&failing.stderr);
    assert_eq!(failing.status.code(), Some(1));
    assert!(stdout.contains("fail_test.xe ... FAILED"), "{stdout}");
    assert!(stderr.contains("assertion failed: math: expected 5, got 4"), "{stderr}");
    assert!(stdout.contains("test result: FAILED. 2 passed; 1 failed"), "{stdout}");

    let single = run(&dir.join("math_test.xe"));
    assert!(single.status.success());
    assert!(String::from_utf8_lossy(&single.stdout).contains("1 passed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn xe_test_skips_symlink_loops_and_reports_unreadable_dirs() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch_dir();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/a_test.xe"), "assert(true)\n").unwrap();
    std::os::unix::fs::symlink("..", dir.join("sub/back")).unwrap();
    let run = |cwd: &std::path::Path, cache: &std::path::Path| {
        std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
            .env("XE_CACHE_DIR", cache)
            .current_dir(cwd)
            .arg("test")
            .output()
            .expect("run xe test")
    };
    let cache = std::env::temp_dir().join("xe_test_cache");

    let looped = run(&dir, &cache);
    let stdout = String::from_utf8_lossy(&looped.stdout);
    assert!(looped.status.success(), "{stdout}");
    assert_eq!(stdout.matches("a_test.xe ... ok").count(), 1, "{stdout}");

    let locked = dir.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("x_test.xe"), "assert(false)\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_err() {
        let blocked = run(&dir, &cache);
        assert_eq!(blocked.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&blocked.stderr).contains("cannot read"));
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&locked).unwrap();

    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(dir.join("tests/m_test.xe"), "assert_equal(1 + 1, 2)\n").unwrap();
    let relative = run(&dir, std::path::Path::new(".xe-cache"));
    let stdout = String::from_utf8_lossy(&relative.stdout);
    assert!(relative.status.success(), "{stdout}{}", String::from_utf8_lossy(&relative.stderr));
    assert!(stdout.contains("m_test.xe ... ok"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn main_runs_after_top_level_code_once() {
    assert_eq!(output_of("fun main():\n    print(\"main\", x)\nx = 1\nprint(\"top\")\n"), "top\nmain 1\n");
    assert_eq!(output_of("fun main():\n    print(\"once\")\nmain()\n"), "once\n");
    assert_eq!(output_of("fun main():\n    print(\"once\")\nif true:\n    result = [main()]\n"), "once\n");
    assert_eq!(output_of("fun main(n = 2):\n    print(n)\n"), "2\n");
    assert_eq!(output_of("fun helper():\n    print(\"no main\")\nhelper()\n"), "no main\n");
    assert_eq!(output_of("fun main():\n    print(\"main\")\nif false:\n    main()\n"), "main\n");
    assert_eq!(
        output_of("fun main():\n    print(\"main\")\nfor main in [lambda: print(\"other\")]:\n    main()\n"),
        "other\nmain\n"
    );
    assert_eq!(output_of("fun main():\n    xe_main_ran = false\n    print(\"once\")\nmain()\n"), "once\n");
    assert!(error_of("fun main(n):\n    print(n)\n").contains("parameters need default values"));
}

#[test]
fn imported_main_and_test_blocks_never_run() {
    let dir = scratch_dir();
    std::fs::write(dir.join("lib.xe"), "fun double(x):\n    return x * 2\nfun main():\n    print(\"lib main\")\ntest \"lib\":\n    assert(false)\n").unwrap();
    std::fs::write(dir.join("app.xe"), "import lib\nprint(lib.double(4))\ntest \"app\":\n    print(\"in test\")\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("run")
        .arg(dir.join("app.xe"))
        .output()
        .expect("run xe");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "8\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_only_globals_do_not_clash_with_imports_in_xe_run() {
    let dir = scratch_dir();
    std::fs::write(dir.join("lib.xe"), "x = 1\n").unwrap();
    std::fs::write(dir.join("main.xe"), "from lib import x\nprint(x)\ntest \"t\":\n    global x\n    x = 2\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("run")
        .arg(dir.join("main.xe"))
        .output()
        .expect("run xe");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_is_still_a_name() {
    assert_eq!(
        output_of("test = 5\nfun check(test):\n    return test + 1\nprint(test, check(test))\n"),
        "5 6\n"
    );
    assert!(error_of("if true:\n    test \"x\":\n        pass\n").contains("test blocks must be at the top level"));
}

#[test]
fn xe_test_runs_each_test_block_on_its_own() {
    let dir = scratch_dir();
    std::fs::write(dir.join("input.txt"), "4,5").unwrap();
    std::fs::write(
        dir.join("day.xe"),
        "limit = 3\nfun total(text):\n    return sum(parse_int(x) for x in split(text, \",\"))\nfun main():\n    print(\"answer\", total(read_file(\"input.txt\")))\ntest \"adds\":\n    assert_equal(total(\"1,2\"), limit)\ntest \"fails\":\n    assert_equal(total(\"1,1\"), 3, \"sum\")\ntest \"runs after a failure\":\n    count = 0\n    count += limit\n    assert_equal(count, 3)\n",
    )
    .unwrap();
    std::fs::write(dir.join("day_test.xe"), "from day import total\nassert_equal(total(\"10,20\"), 30)\n").unwrap();
    std::fs::write(dir.join("script.xe"), "print(\"not a test\")\nassert(false)\n").unwrap();
    std::fs::write(dir.join("dup.xe"), "test \"same\":\n    pass\ntest \"same\":\n    pass\n").unwrap();
    let run = |path: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_xe"))
            .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
            .arg("test")
            .arg(path)
            .output()
            .expect("run xe test")
    };

    let output = run(&dir);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("day.xe: adds ... ok"), "{stdout}");
    assert!(stdout.contains("day.xe: fails ... FAILED"), "{stdout}");
    assert!(stdout.contains("day.xe: runs after a failure ... ok"), "{stdout}");
    assert!(stdout.contains("day_test.xe ... ok"), "{stdout}");
    assert!(stdout.contains("dup.xe ... FAILED"), "{stdout}");
    assert!(stderr.contains("duplicate test name \"same\""), "{stderr}");
    assert!(stderr.contains("assertion failed: sum: expected 3, got 2"), "{stderr}");
    assert!(!stdout.contains("answer") && !stdout.contains("script") && !stdout.contains("not a test"), "{stdout}");
    assert!(stdout.contains("test result: FAILED. 3 passed; 2 failed"), "{stdout}");

    std::fs::remove_file(dir.join("dup.xe")).unwrap();
    let single = run(&dir.join("day.xe"));
    assert!(String::from_utf8_lossy(&single.stdout).contains("2 passed; 1 failed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_discovery_accepts_any_spacing_before_the_test_name() {
    let dir = scratch_dir();
    std::fs::write(dir.join("day.xe"), "test  \"spaced\":\n    assert(false)\n").unwrap();
    std::fs::write(dir.join("tabbed.xe"), "test\t\"tabbed\":\n    assert(true)\n").unwrap();
    std::fs::write(dir.join("plain.xe"), "tests = 1\ntest_value = \"x\"\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("run xe test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{stdout}");
    assert!(stdout.contains("day.xe: spaced"), "{stdout}");
    assert!(stdout.contains("1 passed; 1 failed"), "{stdout}");
}

#[test]
fn test_block_must_finish_to_pass() {
    let dir = scratch_dir();
    std::fs::write(dir.join("early.xe"), "exit(0)\ntest \"fails\":\n    assert(false)\n").unwrap();
    std::fs::write(dir.join("inside.xe"), "test \"exits\":\n    exit(0)\n").unwrap();
    std::fs::write(dir.join("fine.xe"), "print(\"top\")\ntest \"passes\":\n    assert(true)\n").unwrap();
    std::fs::write(dir.join("code.xe"), "test \"exit code\":\n    exit(86)\n    assert(false)\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("run xe test");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("early.xe: fails ... FAILED"), "{stdout}");
    assert!(stdout.contains("inside.xe: exits ... FAILED"), "{stdout}");
    assert!(stdout.contains("fine.xe: passes ... ok"), "{stdout}");
    assert!(stdout.contains("code.xe: exit code ... FAILED"), "{stdout}");
    assert!(stderr.contains("exited before the test finished"), "{stderr}");
    assert!(stdout.contains("1 passed; 3 failed"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fmt_reindents_files_and_checks_them() {
    let dir = scratch_dir();
    let messy = "fun f(a):\n  if a:   \n\treturn [a,\n\t  a]\n\n\n\n\n  # done\n  return \"\"\"\n  kept  \"\"\"\n";
    let tidy = "fun f(a):\n    if a:\n        return [a,\n          a]\n\n\n    # done\n    return \"\"\"\n  kept  \"\"\"\n";
    std::fs::write(dir.join("messy.xe"), messy).unwrap();
    std::fs::write(dir.join("tidy.xe"), tidy).unwrap();
    let xe = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_xe")).args(args).arg(&dir).output().expect("run xe fmt");

    let check = xe(&["fmt", "--check"]);
    assert_eq!(check.status.code(), Some(1));
    let listed = String::from_utf8_lossy(&check.stdout);
    assert!(listed.contains("messy.xe") && !listed.contains("tidy.xe"), "{listed}");
    assert_eq!(std::fs::read_to_string(dir.join("messy.xe")).unwrap(), messy);

    let format = xe(&["fmt"]);
    assert_eq!(format.status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(dir.join("messy.xe")).unwrap(), tidy);
    let again = xe(&["fmt", "--check"]);
    assert_eq!(again.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&again.stdout).contains("All 2 files are already formatted"));

    std::fs::write(dir.join("broken.xe"), "x = \"open\n").unwrap();
    let broken = xe(&["fmt"]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("broken.xe"));

    let mut child = Command::new(env!("CARGO_BIN_EXE_xe"))
        .args(["fmt", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("run xe fmt -");
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), messy.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), tidy);
    let _ = std::fs::remove_dir_all(&dir);
}

const FLAG_SPEC: &str = "opts, rest = flags({\"name\": \"world\", \"count\": 1, \"verbose\": false, \"tag\": [], \"dry_run\": false, \"out\": none})\nprint(opts)\nprint(rest)\n";

#[test]
fn flags_reads_the_command_line() {
    let outcome = run_full(
        FLAG_SPEC,
        "",
        &["a.txt", "--name=Ann", "--count", "3", "-verbose", "--tag", "x", "--tag", "y", "--dry-run", "b.txt", "-5", "--", "--count"],
    );
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(
        outcome.stdout,
        "{\"name\": \"Ann\", \"count\": 3, \"verbose\": true, \"tag\": [\"x\", \"y\"], \"dry_run\": true, \"out\": none}\n[\"a.txt\", \"b.txt\", \"-5\", \"--count\"]\n"
    );
}

#[test]
fn flags_keeps_the_defaults() {
    let outcome = run_full(FLAG_SPEC, "", &[]);
    assert_eq!(
        outcome.stdout,
        "{\"name\": \"world\", \"count\": 1, \"verbose\": false, \"tag\": [], \"dry_run\": false, \"out\": none}\n[]\n"
    );
}

#[test]
fn flags_prints_help_and_exits() {
    let outcome = run_full(FLAG_SPEC, "", &["--help"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let flags = "[flags] [arguments]\n\nFlags:\n  --name <text>     default: world\n  --count <number>  default: 1\n  --verbose\n  --tag <text>      can be given more than once\n  --dry-run\n  --out <text>\n";
    assert!(outcome.stdout.starts_with("Usage: input [flags]"), "{}", outcome.stdout);
    assert!(outcome.stdout.ends_with(flags), "{}", outcome.stdout);
}

#[test]
fn flags_reports_bad_command_lines() {
    let cases = [
        (vec!["--bogus"], "unknown flag '--bogus'; the flags are --name, --count, --verbose, --tag, --dry-run, --out"),
        (vec!["--count", "abc"], "flag --count needs a number, not 'abc'"),
        (vec!["--count"], "flag --count needs a value"),
        (vec!["--verbose=maybe"], "flag --verbose is true or false, not 'maybe'"),
    ];
    for (args, message) in cases {
        let outcome = run_full(FLAG_SPEC, "", &args);
        assert_eq!(outcome.code, 2, "{args:?}");
        assert!(outcome.stderr.contains(&format!(": {message}\nRun '")), "{args:?}: {}", outcome.stderr);
        assert!(outcome.stderr.ends_with(" --help' to see the flags.\n"), "{}", outcome.stderr);
        assert!(outcome.stderr.starts_with(&format!("input: {message}")), "{}", outcome.stderr);
        assert!(!outcome.stderr.contains("Runtime error"), "{}", outcome.stderr);
    }
}

#[test]
fn flags_parses_a_given_list() {
    let source = "opts, rest = flags({\"n\": 2, \"x\": 0.5}, [\"-n\", \"7\", \"--x=-1.5\", \"file\"])\nprint(opts.n * 2, opts.x, rest)\nopts, rest = flags({}, [])\nprint(opts, rest)\nopts, rest = flags({\"help\": false}, [\"--help\"])\nprint(opts)\nopts, rest = flags({\"quiet\": true}, [\"--quiet=false\"])\nprint(opts.quiet)\n";
    assert_eq!(output_of(source), "14 -1.5 [\"file\"]\n{} []\n{\"help\": true}\nfalse\n");
}

#[test]
fn flags_errors_have_kinds() {
    let source = "try:\n    flags({1: 2}, [])\ncatch TypeError as e:\n    print(e)\ntry:\n    flags({\"a\": {}}, [])\ncatch TypeError as e:\n    print(e)\ntry:\n    flags({\"a\": 1}, [3])\ncatch TypeError as e:\n    print(e)\ntry:\n    flags([], [])\ncatch TypeError as e:\n    print(e)\ntry:\n    flags({}, [\"--x\"])\ncatch ValueError as e:\n    print(e)\n";
    assert_eq!(
        output_of(source),
        "flags() needs text flag names\nthe default for flag 'a' must be a boolean, number, text, list or none, not map\nflags() needs a list of text arguments, but one is number\nflags() needs a map of flag names to default values, not list\nunknown flag '--x'; this program takes no flags\n"
    );
}

#[test]
fn flags_help_shows_how_to_turn_off_a_true_default() {
    let source = "opts, rest = flags({\"quiet\": true, \"tag\": [\"a\"]})\n";
    let outcome = run_full(source, "", &["-h"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(
        outcome.stdout.ends_with("Flags:\n  --quiet=false  default: true\n  --tag <text>   can be given more than once, default: [\"a\"]\n"),
        "{}",
        outcome.stdout
    );
}

#[test]
fn flags_given_lists_replace_the_default() {
    let source = "spec = {\"tag\": [\"a\"]}\nopts, rest = flags(spec, [\"--tag\", \"x\", \"--tag\", \"y\"])\nprint(opts.tag, spec)\nopts, rest = flags(spec, [])\nprint(opts.tag)\nappend(opts.tag, \"b\")\nprint(spec)\n";
    assert_eq!(output_of(source), "[\"x\", \"y\"] {\"tag\": [\"a\"]}\n[\"a\"]\n{\"tag\": [\"a\"]}\n");
}

#[test]
fn flags_names_an_unknown_flag_as_typed() {
    let source = "try:\n    flags({\"a\": 1}, [\"-x=3\"])\ncatch ValueError as e:\n    print(e)\n";
    assert_eq!(output_of(source), "unknown flag '-x'; the flags are --a\n");
}

#[test]
fn flags_is_still_a_name() {
    assert_eq!(output_of("flags = [1, 2]\nprint(flags)\n"), "[1, 2]\n");
    assert_eq!(output_of("fun flags(x):\n    return x * 2\nprint(flags(4))\n"), "8\n");
}

fn log_lines(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .map(|line| {
            let (stamp, rest) = line.split_at(20);
            let bytes = stamp.as_bytes();
            for (i, b) in bytes.iter().enumerate() {
                let expected_digit = !matches!(i, 4 | 7 | 10 | 13 | 16 | 19);
                assert_eq!(b.is_ascii_digit(), expected_digit, "{line}");
            }
            assert_eq!((bytes[4], bytes[7], bytes[10], bytes[13], bytes[16], bytes[19]), (b'-', b'-', b'T', b':', b':', b'Z'), "{line}");
            rest.to_string()
        })
        .collect()
}

#[test]
fn log_functions_write_levels_to_standard_error() {
    let source = "log_info(\"loaded\", 42, \"rows\")\nlog_warn(\"disk is\", 91, \"percent full\")\nlog_debug(\"hidden\")\nlog_level(\"DEBUG\")\nlog_debug(\"now shown\", [1, 2])\nlog_level(\"error\")\nlog_warn(\"hidden too\")\nlog_error(\"bad\", {\"a\": 1})\nprint(\"stdout line\")\n";
    let outcome = run_full(source, "", &[]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "stdout line\n");
    assert_eq!(
        log_lines(&outcome.stderr),
        [" INFO  loaded 42 rows", " WARN  disk is 91 percent full", " DEBUG now shown [1, 2]", " ERROR bad {\"a\": 1}"]
    );
}

#[test]
fn log_to_appends_to_a_file() {
    let dir = scratch_dir();
    let path = dir.join("app.log");
    std::fs::write(&path, "old line\n").unwrap();
    let source = format!(
        "log_to({:?})\nlog_info(\"to file\")\nlog_to(none)\nlog_warn(\"back to stderr\")\n",
        path.to_string_lossy()
    );
    let outcome = run_full(&source, "", &[]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(log_lines(&outcome.stderr), [" WARN  back to stderr"]);
    let written = std::fs::read_to_string(&path).unwrap();
    let mut lines = written.lines();
    assert_eq!(lines.next(), Some("old line"));
    assert_eq!(log_lines(&lines.collect::<Vec<_>>().join("\n")), [" INFO  to file"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_errors_have_kinds() {
    let source = "try:\n    log_level(\"loud\")\ncatch ValueError as e:\n    print(e)\ntry:\n    log_to(5)\ncatch TypeError as e:\n    print(e)\ntry:\n    log_to(\"/nonexistent/xe_dir/x.log\")\ncatch IOError as e:\n    print(starts_with(e, \"cannot open log file '/nonexistent/xe_dir/x.log'\"))\n";
    assert_eq!(
        output_of(source),
        "unknown log level 'loud'; use \"debug\", \"info\", \"warn\" or \"error\"\nlog_to() needs a file path or none, not number\ntrue\n"
    );
}

#[test]
fn log_names_can_still_be_used() {
    assert_eq!(
        output_of("log_debug = 3\nlog_to = [1]\nlog_level = \"x\"\nfun log_info(x):\n    return x * 2\nprint(log_debug, log_to, log_level, log_info(4))\n"),
        "3 [1] x 8\n"
    );
}

#[test]
fn flag_messages_use_the_program_name_from_xe_run() {
    let dir = scratch_dir();
    let source = dir.join("report.v2.xe");
    std::fs::write(&source, "opts, rest = flags({\"n\": 1})\nprint(opts.n)\n").unwrap();
    let xe = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xe"));
        command.env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"));
        command
    };
    let run = xe().arg("run").arg(&source).arg("--bad").output().unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{stderr}");
    assert!(stderr.starts_with("report.v2: unknown flag '--bad'"), "{stderr}");
    assert!(stderr.contains("Run 'report.v2 --help'"), "{stderr}");

    let built = dir.join(format!("mytool{}", std::env::consts::EXE_SUFFIX));
    let status = xe().arg("compile").arg(&source).arg("-o").arg(&built).output().unwrap();
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    let exact = std::fs::canonicalize(&built).unwrap();
    for (exe, expected) in [(exact.clone(), "tool"), (dir.join("elsewhere"), "mytool")] {
        let output = Command::new(&built)
            .env("XE_PROGRAM_NAME", "tool")
            .env("XE_PROGRAM_EXE", &exe)
            .arg("--bad")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2));
        assert!(stderr.starts_with(&format!("{expected}: unknown flag '--bad'")), "{stderr}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dates_with_a_fixed_offset() {
    let source = r#"moment = timestamp(2026, 12, 25, 0, 0, 0, "+05:30")
print(moment == timestamp(2026, 12, 24, 18, 30))
print(format_date(moment, "%F %T %z"))
print(format_date(moment, "%F %T %z %A %s", "+05:30"))
print(format_date(moment, "%F %T %z", "-03:45"))
print(date(moment, "+05:30")["day"], date(moment)["day"], date(moment, "UTC")["hour"])
print(timestamp(2026, 12, 25, 1, 2, 3.5, "-01:00"))
for zone in ["Paris", "", "+5:30", "+05:60", "+24:00", "05:30", "+0530", "+é:00"]:
    try:
        date(0, zone)
    catch ValueError as e:
        print(e)
"#;
    assert_eq!(
        output_of(source),
        r#"true
2026-12-24 18:30:00 +0000
2026-12-25 00:00:00 +0530 Friday 1798137000
2026-12-24 14:45:00 -0345
25 24 18
1798164123.5
unknown time zone "Paris"; use "UTC", "local" or an offset like "+05:30"
unknown time zone ""; use "UTC", "local" or an offset like "+05:30"
unknown time zone "+5:30"; use "UTC", "local" or an offset like "+05:30"
unknown time zone "+05:60"; use "UTC", "local" or an offset like "+05:30"
unknown time zone "+24:00"; use "UTC", "local" or an offset like "+05:30"
unknown time zone "05:30"; use "UTC", "local" or an offset like "+05:30"
unknown time zone "+0530"; use "UTC", "local" or an offset like "+05:30"
unknown time zone "+é:00"; use "UTC", "local" or an offset like "+05:30"
"#
    );
}

#[cfg(unix)]
#[test]
fn dates_in_the_local_time_zone() {
    let source = r#"fun show(moment):
    return format_date(moment, "%F %T %z", "local")
print(show(timestamp(2026, 1, 15, 12)))
print(show(timestamp(2026, 7, 15, 12)))
print(date(timestamp(2026, 1, 1, 2), "local")["year"])
for parts in [[1, 15, 8], [7, 15, 8], [3, 8, 1], [3, 8, 2], [3, 8, 3], [11, 1, 0], [11, 1, 1], [11, 1, 2]]:
    month, day, hour = parts
    moment = timestamp(2026, month, day, hour, 30, 0, "local")
    print(month, day, hour, "->", show(moment), moment)
"#;
    let new_york = support::run_with_env(source, "", &[], &[("TZ", "EST5EDT,M3.2.0,M11.1.0")]);
    assert_eq!(
        new_york.stdout,
        "2026-01-15 07:00:00 -0500
2026-07-15 08:00:00 -0400
2025
1 15 8 -> 2026-01-15 08:30:00 -0500 1768483800
7 15 8 -> 2026-07-15 08:30:00 -0400 1784118600
3 8 1 -> 2026-03-08 01:30:00 -0500 1772951400
3 8 2 -> 2026-03-08 03:30:00 -0400 1772955000
3 8 3 -> 2026-03-08 03:30:00 -0400 1772955000
11 1 0 -> 2026-11-01 00:30:00 -0400 1793507400
11 1 1 -> 2026-11-01 01:30:00 -0400 1793511000
11 1 2 -> 2026-11-01 02:30:00 -0500 1793518200
",
        "{}",
        new_york.stderr
    );
    let india = support::run_with_env(source, "", &[], &[("TZ", "IST-5:30")]);
    assert_eq!(india.code, 0, "{}", india.stderr);
    assert!(india.stdout.starts_with("2026-01-15 17:30:00 +0530\n2026-07-15 17:30:00 +0530\n2026\n"), "{}", india.stdout);
}

#[test]
fn projects_run_without_a_file_name() {
    let dir = std::env::temp_dir().join(format!("xe_test_project_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let xe = |folder: &std::path::Path, args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_xe")).args(args).current_dir(folder).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (output.status.success(), text(&output.stdout), text(&output.stderr))
    };
    let (ok, _, errors) = xe(&dir, &["run"]);
    assert!(!ok && errors.contains("no xe.toml found"), "{errors}");
    let (ok, _, errors) = xe(&dir, &["new", "hello"]);
    assert!(ok, "{errors}");
    let project = dir.join("hello");
    assert_eq!(xe(&project, &["run"]).1, "Hello, world!\n");
    assert!(xe(&project, &["test"]).1.contains("1 passed; 0 failed"));
    assert!(xe(&project, &["fmt", "--check"]).0);
    let (ok, _, errors) = xe(&dir, &["new", "hello"]);
    assert!(!ok && errors.contains("already exists"), "{errors}");
    let (ok, _, errors) = xe(&dir, &["new", "9 lives"]);
    assert!(!ok && errors.contains("not a valid project name"), "{errors}");

    let inner = project.join("src").join("deep");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(project.join("src").join("start.xe"), "print(args())\n").unwrap();
    let settings = |text: &str| std::fs::write(project.join("xe.toml"), text).unwrap();
    settings("[project]\nname = \"hello\"\nmain = \"src/start.xe\"\n");
    assert_eq!(xe(&inner, &["run"]).1, "[]\n");
    let (ok, tested, errors) = xe(&inner, &["test"]);
    assert!(ok && tested.contains("1 passed; 0 failed"), "{tested}{errors}");
    assert_eq!(xe(&dir, &["run", "hello", "a", "-o"]).1, "[\"a\", \"-o\"]\n");
    let (ok, _, errors) = xe(&inner, &["compile", "-o", "program"]);
    assert!(ok && inner.join("program").exists(), "{errors}");

    let mistakes = [
        ("", "a [project] section is missing"),
        ("[project]\nversion = \"0.1.0\"\n", "'name' is missing"),
        ("[project]\nname = 5\n", "'name' must be text in quotes"),
        ("[project]\nname = \"a b\"\n", "'a b' is not a valid name"),
        ("[project]\nname = \"a\"\nmian = \"b.xe\"\n", "unknown setting 'mian'"),
        ("[project]\nname = \"a\"\nmain = \"b.xe\"\n", "the main file 'b.xe' does not exist"),
        ("[project]\nname = \"a\"\nxe = \"99.0.0\"\n", "this project needs XE 99.0.0 or newer"),
        ("[project]\nname = \"a\"\nversion = \"one\"\n", "'version' must be a version"),
        ("[project]\nname = \n", "line 2"),
        ("[other]\nname = \"a\"\n", "unknown section 'other'"),
    ];
    for (text, message) in mistakes {
        settings(text);
        let (ok, _, errors) = xe(&project, &["run"]);
        assert!(!ok && errors.contains(message) && errors.contains("xe.toml"), "{text}\n{errors}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
