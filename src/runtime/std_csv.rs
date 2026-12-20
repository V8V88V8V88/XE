fn xe_csv_rows(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let bytes = text.as_bytes();
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field: Vec<u8> = Vec::new();
    let mut line = 1;
    let mut position = 0;
    let mut row_started = false;
    while position < bytes.len() {
        let byte = bytes[position];
        if byte == b'"' && field.is_empty() {
            let opened = line;
            position += 1;
            loop {
                match bytes.get(position) {
                    None => xe_raise(
                        "ValueError",
                        &format!("CSV has a quoted field on line {} that is never closed", opened),
                    ),
                    Some(b'"') if bytes.get(position + 1) == Some(&b'"') => {
                        field.push(b'"');
                        position += 2;
                    }
                    Some(b'"') => {
                        position += 1;
                        break;
                    }
                    Some(&other) => {
                        if other == b'\n' {
                            line += 1;
                        }
                        field.push(other);
                        position += 1;
                    }
                }
            }
            row_started = true;
            match bytes.get(position) {
                None | Some(b',') | Some(b'\n') | Some(b'\r') => {}
                Some(_) => xe_raise(
                    "ValueError",
                    &format!("CSV line {} has text after a closing quote", line),
                ),
            }
            continue;
        }
        match byte {
            b',' => {
                row.push(String::from_utf8_lossy(&field).into_owned());
                field.clear();
                row_started = true;
                position += 1;
            }
            b'\r' | b'\n' => {
                if row_started || !field.is_empty() {
                    row.push(String::from_utf8_lossy(&field).into_owned());
                    rows.push(std::mem::take(&mut row));
                }
                field.clear();
                row_started = false;
                position += if byte == b'\r' && bytes.get(position + 1) == Some(&b'\n') { 2 } else { 1 };
                line += 1;
            }
            _ => {
                field.push(byte);
                position += 1;
            }
        }
    }
    if row_started || !field.is_empty() {
        row.push(String::from_utf8_lossy(&field).into_owned());
        rows.push(row);
    }
    rows
}

fn xe_builtin_from_csv(text: &str, header: Option<bool>) -> XeValue {
    let rows = xe_csv_rows(text);
    if !header.unwrap_or(false) {
        return xe_list(
            rows.into_iter()
                .map(|row| xe_list(row.into_iter().map(XeValue::from).collect()))
                .collect(),
        );
    }
    let mut rows = rows.into_iter();
    let Some(names) = rows.next() else {
        return xe_list(Vec::new());
    };
    for (index, name) in names.iter().enumerate() {
        if names[..index].contains(name) {
            xe_raise("ValueError", &format!("CSV header has the column '{}' twice", name));
        }
    }
    let records = rows
        .enumerate()
        .map(|(index, row)| {
            if row.len() > names.len() {
                xe_raise(
                    "ValueError",
                    &format!(
                        "CSV row {} has {} fields, but the header has {}",
                        index + 2,
                        row.len(),
                        names.len()
                    ),
                );
            }
            let mut map = XeMap::default();
            let mut fields = row.into_iter();
            for name in &names {
                let value = fields.next().map_or(XeValue::None, XeValue::from);
                map.insert(XeKey::Text(name.clone()), value);
            }
            XeValue::Map(Rc::new(RefCell::new(map)))
        })
        .collect();
    xe_list(records)
}

fn xe_csv_field(value: &XeValue, out: &mut String) {
    let text = match value {
        XeValue::None => String::new(),
        XeValue::Text(text) => text.to_string(),
        XeValue::Number(_) | XeValue::Boolean(_) => value.to_string(),
        other => xe_raise(
            "TypeError",
            &format!("cannot write {} as a CSV field; use text, a number, a boolean or none", other.type_name()),
        ),
    };
    let starts_file = out.is_empty() && text.starts_with('\u{feff}');
    if starts_file || text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ') {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(&text);
    }
}

fn xe_csv_line(fields: &[XeValue], out: &mut String) {
    let start = out.len();
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        xe_csv_field(field, out);
    }
    if fields.len() == 1 && out.len() == start {
        out.push_str("\"\"");
    }
    out.push('\n');
}

fn xe_builtin_to_csv(rows: &XeValue) -> String {
    let rows: Vec<XeValue> = match rows {
        XeValue::List(items) => items.borrow().iter().cloned().collect(),
        other => xe_raise(
            "TypeError",
            &format!("to_csv() needs a list of rows, not {}", other.type_name()),
        ),
    };
    let mut out = String::new();
    let mut names: Option<Vec<XeKey>> = None;
    for (index, row) in rows.iter().enumerate() {
        match row {
            XeValue::List(fields) => {
                if names.is_some() {
                    xe_raise("TypeError", "to_csv() rows must all be lists or all be maps");
                }
                let fields: Vec<XeValue> = fields.borrow().iter().cloned().collect();
                xe_csv_line(&fields, &mut out);
            }
            XeValue::Map(map) => {
                let map = map.borrow();
                if index == 0 {
                    let keys: Vec<XeKey> = map.iter().map(|(key, _)| key.clone()).collect();
                    let header: Vec<XeValue> = keys.iter().map(|key| key.to_value()).collect();
                    let mut written: Vec<String> = Vec::new();
                    for name in &header {
                        let mut text = String::new();
                        xe_csv_field(name, &mut text);
                        if written.contains(&text) {
                            xe_raise(
                                "ValueError",
                                &format!("to_csv() would write the column '{}' twice; make the keys of the first row different as text", name),
                            );
                        }
                        written.push(text);
                    }
                    xe_csv_line(&header, &mut out);
                    names = Some(keys);
                }
                let Some(keys) = &names else {
                    xe_raise("TypeError", "to_csv() rows must all be lists or all be maps");
                };
                for (key, _) in map.iter() {
                    if !keys.contains(key) {
                        xe_raise(
                            "ValueError",
                            &format!("to_csv() row {} has the key '{}', which the first row does not have", index + 1, key.to_value()),
                        );
                    }
                }
                let fields: Vec<XeValue> =
                    keys.iter().map(|key| map.get(key).cloned().unwrap_or(XeValue::None)).collect();
                xe_csv_line(&fields, &mut out);
            }
            other => xe_raise(
                "TypeError",
                &format!("to_csv() rows must be lists or maps, not {}", other.type_name()),
            ),
        }
    }
    out
}
