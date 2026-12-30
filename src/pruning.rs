use std::collections::HashMap;

struct Item<'a> {
    function: Option<&'a str>,
    text: &'a str,
}

fn function_name(line: &str) -> Option<&str> {
    let line = line.strip_prefix("unsafe ").unwrap_or(line);
    let line = line.strip_prefix("extern \"C\" ").unwrap_or(line);
    let rest = line.strip_prefix("fn ")?;
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
    Some(&rest[..end])
}

fn split(source: &str) -> Vec<Item<'_>> {
    let mut items = Vec::new();
    let mut start = 0;
    let mut at = 0;
    let mut function = None;
    for line in source.split_inclusive('\n') {
        at += line.len();
        let text = line.trim_end();
        if text.is_empty() || text.starts_with([' ', '#', '/', ')', ']']) {
            continue;
        }
        function = function.or_else(|| function_name(text));
        if text.starts_with('}') || text.ends_with([';', '}']) {
            items.push(Item { function: function.take(), text: &source[start..at] });
            start = at;
        }
    }
    if start < source.len() {
        items.push(Item { function: None, text: &source[start..] });
    }
    items
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|word| !word.is_empty())
}

pub fn used_parts(runtime: &[&str], program: &str) -> Vec<String> {
    let parts: Vec<Vec<Item>> = runtime.iter().map(|source| split(source)).collect();
    let items: Vec<&Item> = parts.iter().flatten().collect();
    let mut functions: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(name) = item.function {
            functions.entry(name).or_default().push(index);
        }
    }
    let mut kept: Vec<bool> = items.iter().map(|item| item.function.is_none()).collect();
    let mut pending: Vec<&str> = vec![program];
    pending.extend(items.iter().filter(|item| item.function.is_none()).map(|item| item.text));
    while let Some(text) = pending.pop() {
        for word in words(text) {
            for index in functions.remove(word).unwrap_or_default() {
                kept[index] = true;
                pending.push(items[index].text);
            }
        }
    }
    let mut kept = kept.into_iter();
    parts
        .iter()
        .map(|items| items.iter().filter(|_| kept.next() == Some(true)).map(|item| item.text).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_the_program_reaches_and_everything_that_is_not_a_function() {
        let runtime = "use a;\n\nstruct S {\n    x: i32,\n}\n\nimpl S {\n    fn m(&self) {\n        by_impl();\n    }\n}\n\n/// Note\n#[inline]\nfn used(\n    a: i32,\n) -> i32 {\n    helper()\n}\n\nfn helper() {}\n\nfn unused() {\n    only_unused()\n}\n\nfn only_unused() {}\nfn by_impl() {}\n";
        let kept = used_parts(&[runtime, "fn other() {}\n"], "fn main() { used(1) }");
        assert_eq!(kept[0], runtime.replace("fn unused() {\n    only_unused()\n}\n\n", "").replace("\nfn only_unused() {}\n", ""));
        assert_eq!(kept[1], "");
    }
}
