mod support;
use std::fs;
use std::path::Path;
use support::{error_of, output_of, run_full, scratch_dir};

/// Runs a program that must succeed, with `d` set to the scratch directory.
fn run_in(dir: &Path, body: &str) -> String {
    let source = format!("d = args()[0]\n{body}");
    let outcome = run_full(&source, "", &[dir.to_str().expect("unicode scratch path")]);
    assert_eq!(outcome.code, 0, "program failed:\n{}\nsource:\n{source}", outcome.stderr);
    outcome.stdout
}

/// Runs a program that must fail, with `d` set to the scratch directory, and returns its error output.
fn fail_in(dir: &Path, body: &str) -> String {
    let source = format!("d = args()[0]\n{body}");
    let outcome = run_full(&source, "", &[dir.to_str().expect("unicode scratch path")]);
    assert_ne!(outcome.code, 0, "program should have failed but printed:\n{}\nsource:\n{source}", outcome.stdout);
    outcome.stderr
}

fn sep() -> String {
    std::path::MAIN_SEPARATOR.to_string()
}

#[test]
fn read_lines_handles_both_line_endings() {
    let dir = scratch_dir();
    fs::write(dir.join("a.txt"), "one\r\ntwo\n\nlast\n").unwrap();
    fs::write(dir.join("b.txt"), "x\ny").unwrap();
    fs::write(dir.join("empty.txt"), "").unwrap();
    fs::write(dir.join("blank.txt"), "\n").unwrap();
    let out = run_in(
        &dir,
        "print(read_lines(path_join(d, \"a.txt\")))\nprint(read_lines(path_join(d, \"b.txt\")))\nprint(read_lines(path_join(d, \"empty.txt\")))\nprint(read_lines(path_join(d, \"blank.txt\")))\n",
    );
    assert_eq!(out, "[\"one\", \"two\", \"\", \"last\"]\n[\"x\", \"y\"]\n[]\n[\"\"]\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_lines_reports_missing_file_and_invalid_utf8() {
    let dir = scratch_dir();
    fs::write(dir.join("bad.bin"), [0xff, 0xfe, 0x41]).unwrap();
    let missing = fail_in(&dir, "read_lines(path_join(d, \"missing.txt\"))\n");
    assert!(missing.contains("cannot read file '"), "{missing}");
    assert!(missing.contains("missing.txt'"), "{missing}");
    let invalid = fail_in(&dir, "read_lines(path_join(d, \"bad.bin\"))\n");
    assert!(invalid.contains("cannot read file '"), "{invalid}");
    assert!(invalid.contains("valid UTF-8"), "{invalid}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_bytes_reads_a_file_that_is_not_utf8() {
    let dir = scratch_dir();
    fs::write(dir.join("bad.bin"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    fs::write(dir.join("empty.bin"), "").unwrap();
    let out = run_in(&dir, "print(read_bytes(path_join(d, \"bad.bin\")))\nprint(read_bytes(path_join(d, \"empty.bin\")))\n");
    assert_eq!(out, "[255, 254, 0, 65]\n[]\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn all_byte_values_round_trip() {
    let dir = scratch_dir();
    let out = run_in(
        &dir,
        "p = path_join(d, \"all.bin\")\nbytes = [i for i in range(256)]\nwrite_bytes(p, bytes)\nback = read_bytes(p)\nprint(length(back), back == bytes, file_size(p))\n",
    );
    assert_eq!(out, "256 true 256\n");
    let expected: Vec<u8> = (0..=255).collect();
    assert_eq!(fs::read(dir.join("all.bin")).unwrap(), expected);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn write_bytes_overwrites_and_append_bytes_appends() {
    let dir = scratch_dir();
    let out = run_in(
        &dir,
        "p = path_join(d, \"x.bin\")\nwrite_bytes(p, [1, 2, 3])\nwrite_bytes(p, [9])\nappend_bytes(p, [10, 255])\nappend_bytes(p, [])\nprint(read_bytes(p))\nq = path_join(d, \"new.bin\")\nappend_bytes(q, [7])\nprint(read_bytes(q))\nwrite_bytes(q, [])\nprint(file_size(q))\n",
    );
    assert_eq!(out, "[9, 10, 255]\n[7]\n0\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn write_bytes_rejects_bad_items() {
    let dir = scratch_dir();
    let out = run_in(
        &dir,
        "p = path_join(d, \"x.bin\")\nfor bad in [[1, 2.5], [256], [0, 0, -1], [1, \"a\"], [none], [[1]]]:\n    try:\n        write_bytes(p, bad)\n    catch e:\n        print(e)\ntry:\n    append_bytes(p, [3, 300])\ncatch e:\n    print(e)\nprint(file_exists(p))\n",
    );
    assert_eq!(
        out,
        "write_bytes() needs whole numbers from 0 to 255, but item 1 is 2.5\n\
         write_bytes() needs whole numbers from 0 to 255, but item 0 is 256\n\
         write_bytes() needs whole numbers from 0 to 255, but item 2 is -1\n\
         write_bytes() needs whole numbers from 0 to 255, but item 1 is text (a)\n\
         write_bytes() needs whole numbers from 0 to 255, but item 0 is none (none)\n\
         write_bytes() needs whole numbers from 0 to 255, but item 0 is list ([1])\n\
         append_bytes() needs whole numbers from 0 to 255, but item 1 is 300\n\
         false\n"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn write_bytes_rejects_a_non_list() {
    let dir = scratch_dir();
    let out = run_in(
        &dir,
        "w = write_bytes\ntry:\n    w(path_join(d, \"x.bin\"), \"abc\")\ncatch e:\n    print(e)\n",
    );
    assert_eq!(out, "write_bytes() needs a list of bytes, got text\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn write_bytes_reports_io_failure() {
    let dir = scratch_dir();
    let err = fail_in(&dir, "write_bytes(path_join(d, \"no_such_dir\", \"x.bin\"), [1])\n");
    assert!(err.contains("cannot write file '"), "{err}");
    let err = fail_in(&dir, "append_bytes(path_join(d, \"no_such_dir\", \"x.bin\"), [1])\n");
    assert!(err.contains("cannot append to file '"), "{err}");
    let err = fail_in(&dir, "read_bytes(path_join(d, \"nope.bin\"))\n");
    assert!(err.contains("cannot read file '"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn list_dir_is_sorted_and_gives_names_only() {
    let dir = scratch_dir();
    fs::write(dir.join("b.txt"), "").unwrap();
    fs::write(dir.join("a.txt"), "").unwrap();
    fs::write(dir.join("C.txt"), "").unwrap();
    fs::create_dir(dir.join("sub")).unwrap();
    fs::write(dir.join("sub").join("inner.txt"), "").unwrap();
    fs::create_dir(dir.join("empty")).unwrap();
    let out = run_in(&dir, "print(list_dir(d))\nprint(list_dir(path_join(d, \"empty\")))\nprint(d.list_dir().length())\n");
    assert_eq!(out, "[\"C.txt\", \"a.txt\", \"b.txt\", \"empty\", \"sub\"]\n[]\n5\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn list_dir_reports_missing_directory() {
    let err = error_of("list_dir(\"xe_no_such_directory_here\")\n");
    assert!(err.contains("cannot list directory 'xe_no_such_directory_here': "), "{err}");
    let out = output_of("try:\n    list_dir(\"xe_no_such_directory_here\")\ncatch e:\n    print(\"caught\", e.starts_with(\"cannot list directory\"))\n");
    assert_eq!(out, "caught true\n");
}

#[test]
fn make_dir_creates_parents_and_accepts_existing() {
    let dir = scratch_dir();
    fs::write(dir.join("file.txt"), "x").unwrap();
    let out = run_in(
        &dir,
        "p = path_join(d, \"a\", \"b\", \"c\")\nprint(is_dir(p))\nmake_dir(p)\nmake_dir(p)\nprint(is_dir(p), is_file(p))\ntry:\n    make_dir(path_join(d, \"file.txt\"))\ncatch e:\n    print(e.starts_with(\"cannot create directory '\"))\n",
    );
    assert_eq!(out, "false\ntrue false\ntrue\n");
    assert!(dir.join("a").join("b").join("c").is_dir());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remove_file_deletes_only_files() {
    let dir = scratch_dir();
    fs::write(dir.join("f.txt"), "x").unwrap();
    fs::create_dir(dir.join("sub")).unwrap();
    let out = run_in(
        &dir,
        "p = path_join(d, \"f.txt\")\nremove_file(p)\nprint(file_exists(p))\nfor target in [p, path_join(d, \"sub\")]:\n    try:\n        remove_file(target)\n    catch e:\n        print(e.starts_with(\"cannot remove file '\" + target + \"': \"))\nprint(is_dir(path_join(d, \"sub\")))\n",
    );
    assert_eq!(out, "false\ntrue\ntrue\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remove_dir_needs_recursive_for_non_empty() {
    let dir = scratch_dir();
    fs::create_dir(dir.join("empty")).unwrap();
    fs::create_dir_all(dir.join("full").join("deep")).unwrap();
    fs::write(dir.join("full").join("deep").join("f.txt"), "x").unwrap();
    let out = run_in(
        &dir,
        "e = path_join(d, \"empty\")\nf = path_join(d, \"full\")\nremove_dir(e)\nprint(is_dir(e))\ntry:\n    remove_dir(f)\ncatch err:\n    print(err.starts_with(\"cannot remove directory '\" + f + \"': \"))\ntry:\n    remove_dir(f, false)\ncatch err:\n    print(\"still\", is_dir(f))\nremove_dir(f, true)\nprint(is_dir(f))\ntry:\n    remove_dir(f, true)\ncatch err:\n    print(err.starts_with(\"cannot remove directory '\"))\n",
    );
    assert_eq!(out, "false\ntrue\nstill true\nfalse\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rename_moves_files_and_directories() {
    let dir = scratch_dir();
    fs::write(dir.join("a.txt"), "hello").unwrap();
    fs::create_dir(dir.join("old")).unwrap();
    fs::write(dir.join("old").join("in.txt"), "x").unwrap();
    let out = run_in(
        &dir,
        "a = path_join(d, \"a.txt\")\nb = path_join(d, \"b.txt\")\nrename(a, b)\nprint(file_exists(a), read_file(b))\nrename(path_join(d, \"old\"), path_join(d, \"new\"))\nprint(list_dir(path_join(d, \"new\")), is_dir(path_join(d, \"old\")))\ntry:\n    rename(a, b)\ncatch e:\n    print(e.starts_with(\"cannot rename '\" + a + \"' to '\" + b + \"': \"))\n",
    );
    assert_eq!(out, "false hello\n[\"in.txt\"] false\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_file_copies_and_overwrites() {
    let dir = scratch_dir();
    fs::write(dir.join("a.bin"), [0u8, 255, 10]).unwrap();
    fs::write(dir.join("b.bin"), "previous contents").unwrap();
    let out = run_in(
        &dir,
        "a = path_join(d, \"a.bin\")\nb = path_join(d, \"b.bin\")\ncopy_file(a, b)\nprint(read_bytes(b), is_file(a))\nm = path_join(d, \"missing\")\ntry:\n    copy_file(m, b)\ncatch e:\n    print(e.starts_with(\"cannot copy file '\" + m + \"' to '\" + b + \"': \"))\n",
    );
    assert_eq!(out, "[0, 255, 10] true\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn is_file_and_is_dir_are_false_for_missing_paths() {
    let dir = scratch_dir();
    fs::write(dir.join("f.txt"), "x").unwrap();
    let out = run_in(
        &dir,
        "f = path_join(d, \"f.txt\")\nm = path_join(d, \"missing\")\nprint(is_file(f), is_dir(f))\nprint(is_file(d), is_dir(d))\nprint(is_file(m), is_dir(m))\nprint(f.is_file(), d.is_dir())\n",
    );
    assert_eq!(out, "true false\nfalse true\nfalse false\ntrue true\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn file_size_and_file_modified_describe_a_file() {
    let dir = scratch_dir();
    fs::write(dir.join("f.txt"), "héllo").unwrap();
    fs::write(dir.join("empty"), "").unwrap();
    let out = run_in(
        &dir,
        "f = path_join(d, \"f.txt\")\nprint(file_size(f), file_size(path_join(d, \"empty\")), f.file_size())\nm = file_modified(f)\nprint(type(m), m > 1700000000, m < 100000000000)\nprint(file_modified(d) > 1700000000)\n",
    );
    assert_eq!(out, "6 0 6\nnumber true true\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn file_size_and_file_modified_fail_for_missing_paths() {
    let size = error_of("file_size(\"xe_missing_file\")\n");
    assert!(size.contains("cannot get the size of 'xe_missing_file': "), "{size}");
    let modified = error_of("file_modified(\"xe_missing_file\")\n");
    assert!(modified.contains("cannot get the modification time of 'xe_missing_file': "), "{modified}");
    let out = output_of("try:\n    file_size(\"xe_missing_file\")\ncatch e:\n    print(\"caught\")\n");
    assert_eq!(out, "caught\n");
}

#[test]
fn path_join_uses_the_platform_separator() {
    let out = output_of("print(path_join(\"a\", \"b\", \"c.txt\"))\nprint(path_join(\"a\"))\nprint(\"a\".path_join(\"b\"))\nprint(path_join(\"a\", \"\"))\n");
    let s = sep();
    assert_eq!(out, format!("a{s}b{s}c.txt\na\na{s}b\na{s}\n"));
}

#[test]
fn path_join_lets_an_absolute_part_replace_earlier_parts() {
    let dir = scratch_dir();
    let out = run_in(&dir, "print(path_join(\"a\", \"b\", d) == d)\nprint(path_join(\"a\", d, \"x\") == path_join(d, \"x\"))\n");
    assert_eq!(out, "true\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn path_join_rejects_parts_that_are_not_text() {
    let err = error_of("path_join(\"a\", 3)\n");
    assert!(err.contains("path_join() needs text parts, but part 1 is number (3)"), "{err}");
    let out = output_of("try:\n    path_join(none, \"a\")\ncatch e:\n    print(e)\n");
    assert_eq!(out, "path_join() needs text parts, but part 0 is none (none)\n");
}

#[test]
fn path_parts_are_extracted() {
    let out = output_of(
        "p = \"a/b/c.txt\"\nprint(path_name(p), path_parent(p), path_stem(p), path_extension(p))\nprint(p.path_name(), p.path_parent(), p.path_stem(), p.path_extension())\nprint(path_stem(\"archive.tar.gz\"), path_extension(\"archive.tar.gz\"))\n",
    );
    assert_eq!(out, "c.txt a/b c txt\nc.txt a/b c txt\narchive.tar gz\n");
}

#[test]
fn path_parts_are_empty_when_absent() {
    let out = output_of(
        "print([path_parent(\"c.txt\"), path_parent(\"\"), path_extension(\"a/b/c\"), path_extension(\".hidden\"), path_stem(\".hidden\"), path_name(\"\"), path_stem(\"\"), path_name(\"a/b/\"), path_name(\"a/..\")])\n",
    );
    assert_eq!(out, "[\"\", \"\", \"\", \"\", \".hidden\", \"\", \"\", \"b\", \"\"]\n");
}

#[test]
fn absolute_path_does_not_need_the_path_to_exist() {
    let dir = scratch_dir();
    let out = run_in(
        &dir,
        "print(absolute_path(d) == d)\na = absolute_path(\"xe_not_there.txt\")\nprint(path_name(a), a != \"xe_not_there.txt\", file_exists(a))\nprint(absolute_path(a) == a)\n",
    );
    assert_eq!(out, "true\nxe_not_there.txt true false\ntrue\n");
    let err = error_of("absolute_path(\"\")\n");
    assert!(err.contains("cannot make an absolute path from ''"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn temp_dir_is_an_existing_directory() {
    let out = output_of("t = temp_dir()\nprint(is_dir(t), t == absolute_path(t))\n");
    assert_eq!(out, "true true\n");
    assert_eq!(output_of("print(temp_dir())\n").trim_end(), std::env::temp_dir().to_string_lossy());
}

#[test]
fn fs_builtins_work_as_values() {
    let dir = scratch_dir();
    fs::write(dir.join("f.txt"), "a\nb\n").unwrap();
    let out = run_in(
        &dir,
        "join = path_join\nlines = read_lines\nrm = remove_dir\nmk = make_dir\np = join(d, \"f.txt\")\nprint(lines(p))\nsub = join(d, \"s\", \"t\")\nmk(sub)\nrm(join(d, \"s\"), true)\nprint(is_dir(join(d, \"s\")))\nnames = [path_name(x) for x in [\"a/b\", \"c/d.e\"]]\nprint(names)\nt = temp_dir\nprint(t() == temp_dir())\n",
    );
    assert_eq!(out, "[\"a\", \"b\"]\nfalse\n[\"b\", \"d.e\"]\ntrue\n");
    let _ = fs::remove_dir_all(&dir);
}
