mod support;
use support::{error_of, output_of};

#[test]
fn hashes_match_known_digests() {
    assert_eq!(
        output_of("print(sha256(\"\"))\nprint(sha256(\"abc\"))\nprint(sha384(\"abc\"))\nprint(md5(\"The quick brown fox jumps over the lazy dog\"))\n"),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n\
         ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n\
         cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7\n\
         9e107d9d372bb6826bd81d3542a419d6\n"
    );
}

#[test]
fn hashes_cover_block_boundaries_and_bytes() {
    assert_eq!(
        output_of("print(sha256(\"y\" * 56))\nprint(sha384(\"w\" * 112))\nprint(md5(\"x\" * 55))\nprint(sha256([0, 255, 128]), sha256(to_bytes(\"é😀\")) == sha256(\"é😀\"))\n"),
        "4877e564e5e36e367c7c8d59670774becd3350610b6df4c399c9fa9b66da5813\n\
         6bfad8910a77f20c3bf8e32459065a19774f08ecec5ef6b57f313d72958677b8c0683f881559feb6b4b655f4d7799aaf\n\
         04364420e25c512fd958a70738aa8f72\n\
         f742b965f156c10374bc23aea96e3a8aff8facd6fc079defeaa30219ad86f211 true\n"
    );
}

#[test]
fn base64_round_trips() {
    assert_eq!(
        output_of("print(base64_encode(\"\"), base64_encode(\"f\"), base64_encode(\"fo\"), base64_encode(\"foo\"), base64_encode(\"foob\"))\nprint(base64_encode([0, 255, 128, 1]), base64_decode(\"aGVsbG8\"), base64_decode(\"aGVs bG8=\\n\"))\nprint(base64_decode(base64_encode(\"é😀\")))\n"),
        " Zg== Zm8= Zm9v Zm9vYg==\nAP+AAQ== hello hello\né😀\n"
    );
}

#[test]
fn hash_and_base64_errors() {
    assert!(error_of("print(sha256(5))\n").contains("sha256() needs text or a list of bytes, got number"));
    assert!(error_of("print(md5([1, 300]))\n").contains("md5() needs whole numbers from 0 to 255 in a list of bytes, got 300"));
    assert!(error_of("print(base64_decode(\"ab!d\"))\n").contains("base64_decode() got text that is not valid base64"));
    assert!(error_of("print(base64_decode(\"a\"))\n").contains("not valid base64"));
    assert!(error_of("print(base64_decode(\"YQ===\"))\n").contains("not valid base64"));
    assert!(error_of("print(base64_decode(\"/w==\"))\n").contains("decoded data that is not UTF-8 text"));
}

#[test]
fn secure_random_numbers_and_bytes() {
    assert_eq!(
        output_of("x = secure_random()\nprint(x >= 0 and x < 1, type(x), secure_random() != secure_random())\nb = random_bytes(32)\nprint(length(b), all([v >= 0 and v <= 255 and v == floor(v) for v in b]), b != random_bytes(32), random_bytes(0))\n"),
        "true number true\n32 true true []\n"
    );
    assert!(error_of("print(random_bytes(-1))\n").contains("random_bytes() count must be from 0 to 1048576, got -1"));
    assert!(error_of("print(random_bytes(1.5))\n").contains("random_bytes() count must be a whole number, got 1.5"));
}
