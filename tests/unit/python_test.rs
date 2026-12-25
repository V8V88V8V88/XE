#[path = "support/mod.rs"]
mod support;

use std::fmt::Write;
use std::process::Command;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }
}

fn number(random: &mut Random, depth: usize) -> String {
    if depth == 0 || random.below(5) == 0 {
        return random
            .pick(&["a", "b", "c", "l[0]", "l[1]", "l[-1]", "m[i][j]", "m[j][i]", "2", "7", "0.5", "1.25"])
            .to_string();
    }
    match random.below(10) {
        0 => format!("(-{})", number(random, depth - 1)),
        1 => format!("abs({})", number(random, depth - 1)),
        2 => format!("({} if {} else {})", number(random, depth - 1), truth(random, depth - 1), number(random, depth - 1)),
        _ => {
            let op = random.pick(&["+", "+", "-", "-", "*", "*", "/", "//", "%"]);
            format!("({} {op} {})", number(random, depth - 1), number(random, depth - 1))
        }
    }
}

fn truth(random: &mut Random, depth: usize) -> String {
    let op = random.pick(&["<", "<=", ">", ">=", "==", "!="]);
    let compared = format!("{} {op} {}", number(random, depth), number(random, depth));
    match random.below(4) {
        0 => format!("not ({compared})"),
        1 => format!("({compared} and {} < {})", number(random, 0), number(random, 0)),
        2 => format!("({compared} or {} > {})", number(random, 0), number(random, 0)),
        _ => compared,
    }
}

fn list(random: &mut Random) -> String {
    let source = random.pick(&["l", "m[i]", "sorted(l)", "l + m[j]", "[a, b, c] * 2", "[x * a - b for x in l]"]);
    let part = random.pick(&["", "[1:]", "[:-1]", "[::-1]", "[1:3]", "[::2]"]);
    format!("({source}){part}")
}

fn same(xe: &str, python: &str) -> bool {
    let words = |line: &str| -> Vec<String> {
        line.replace(['[', ']', ','], " ").split_whitespace().map(str::to_string).collect()
    };
    let (xe, python) = (words(xe), words(python));
    xe.len() == python.len()
        && xe.iter().zip(&python).all(|(x, p)| match (x.parse::<f64>(), p.parse::<f64>()) {
            (Ok(x), Ok(p)) => x == p || (x.is_nan() && p.is_nan()),
            _ => *x == p.to_lowercase(),
        })
}

fn compare(seed: u64) {
    let mut random = Random(seed);
    let expressions: Vec<String> = (0..60)
        .map(|n| match n % 4 {
            0 => list(&mut random),
            1 => truth(&mut random, 2),
            _ => number(&mut random, 3),
        })
        .collect();
    let values = [
        "3, 4, 5, [1, 2, 3, 4, 5, 6, 7, 8, 9], [[1, 2], [3, 4]]",
        "-7, 2, 0, [0.5, 1.5, -2.5, 3.5, 4.5, 5.5, 6.5, 7.5], [[0.1, 0.2], [0.3, 0.4]]",
        "1.5, -3, 2.25, [4, 0.5, -1], [[-1, 0.1], [7, -2.5]]",
        "0, 10, -0.75, [9, 8, 7, 6, 5, 4, 3, 2, 1, 0.1], [[5, 5], [5, 5]]",
    ];

    let mut xe = String::new();
    let mut python = String::new();
    for (n, expression) in expressions.iter().enumerate() {
        writeln!(xe, "fun f{n}(a, b, c, l, m, i, j):\n    return {expression}\n").unwrap();
        writeln!(python, "def f{n}(a, b, c, l, m, i, j):\n    return {expression}\n").unwrap();
    }
    for n in 0..expressions.len() {
        for value in values {
            for place in ["0, 1", "1, 1"] {
                writeln!(xe, "try:\n    print(f{n}({value}, {place}))\ncatch e:\n    print(\"error\")").unwrap();
                writeln!(python, "try:\n    print(f{n}({value}, {place}))\nexcept Exception:\n    print(\"error\")").unwrap();
            }
        }
    }

    let file = support::scratch_dir().join("program.py");
    std::fs::write(&file, &python).expect("write the Python program");
    let expected = Command::new("python3").arg("-I").arg(&file).output().expect("start python3");
    assert!(expected.status.success(), "{}", String::from_utf8_lossy(&expected.stderr));
    let expected = String::from_utf8_lossy(&expected.stdout).to_string();
    let got = support::run_xe(&xe).unwrap_or_else(|error| panic!("seed {seed}: {error}"));

    let calls = values.len() * 2;
    let mut differences = Vec::new();
    for (line, (xe, python)) in got.lines().zip(expected.lines()).enumerate() {
        if !same(xe, python) {
            let (n, call) = (line / calls, line % calls);
            let place = ["0, 1", "1, 1"][call % 2];
            differences.push(format!(
                "{}\n    with a, b, c, l, m, i, j = {}, {place}\n    XE:     {xe}\n    Python: {python}",
                expressions[n],
                values[call / 2],
            ));
        }
    }
    assert_eq!(got.lines().count(), expected.lines().count(), "seed {seed}: a different number of lines");
    assert!(
        differences.is_empty(),
        "seed {seed}: {} results differ\n{}",
        differences.len(),
        differences.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn random_programs_agree_with_python() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not installed, so there is nothing to compare with");
        return;
    }
    let seeds: Vec<u64> = match std::env::var("XE_SEED") {
        Ok(seed) => vec![seed.parse().expect("XE_SEED is a number")],
        Err(_) => (1..=6).map(|n| n * 7919).collect(),
    };
    let failures: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = seeds.iter().map(|&seed| scope.spawn(move || compare(seed))).collect();
        runs.into_iter()
            .filter_map(|run| run.join().err())
            .map(|error| error.downcast_ref::<String>().cloned().unwrap_or_else(|| "a comparison failed".to_string()))
            .collect()
    });
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
