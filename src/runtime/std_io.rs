// XE runtime module: console input and output beyond print() and input().

fn xe_builtin_write(args: Vec<XeValue>) {
    let text = args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
    let mut out = io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

fn xe_builtin_eprint(args: Vec<XeValue>) {
    let line = args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
    let _ = io::stdout().flush();
    let _ = writeln!(io::stderr().lock(), "{}", line);
}

fn xe_builtin_read_line() -> XeValue {
    let mut line = String::new();
    match io::stdin().lock().read_line(&mut line) {
        Ok(0) => XeValue::None,
        Ok(_) => {
            line.truncate(line.trim_end_matches(['\n', '\r']).len());
            XeValue::from(line)
        }
        Err(e) => xe_raise("IOError", &format!("cannot read from standard input: {}", e)),
    }
}

fn xe_builtin_read_all() -> String {
    let mut text = String::new();
    match io::Read::read_to_string(&mut io::stdin().lock(), &mut text) {
        Ok(_) => text,
        Err(e) => xe_raise("IOError", &format!("cannot read from standard input: {}", e)),
    }
}
