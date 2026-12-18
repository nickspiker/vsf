//! `kvr` (RSA verification key), `kgr` (RSA signing key, the first of the `kg` family), `kge` (Ed25519 signing seed) and the post-quantum signing keys `kgf`, `kgn` and `kgs`: each survives a flatten and parse with its bytes and its marker, and the inspector never prints a signing key's bytes.
#![allow(deprecated)]

use vsf::VsfType;

fn round_trip(v: VsfType, marker: &[u8]) -> VsfType {
    let flat = v.flatten();
    assert_eq!(&flat[..marker.len()], marker, "wire marker");
    assert_eq!(flat.len(), v.byte_len(), "byte_len agrees with flatten");
    let mut at = 0;
    let back = vsf::decoding::parse::parse(&flat, &mut at).expect("parses");
    assert_eq!(at, flat.len(), "parse consumed the whole value");
    back
}

#[test]
fn rsa_verification_key_round_trips() {
    // An RSA-4096 modulus is 512 bytes; the bytes themselves are only a pattern here.
    let n: Vec<u8> = (0..512).map(|i| (i * 7 + 3) as u8).collect();
    match round_trip(VsfType::kvr(n.clone()), b"kvr") {
        VsfType::kvr(b) => assert_eq!(b, n),
        other => panic!("came back as {other:?}"),
    }
}

#[test]
fn rsa_signing_key_round_trips() {
    // p ‖ q of an RSA-4096 key: two 256-byte primes.
    let pq: Vec<u8> = (0..512).map(|i| (i * 13 + 5) as u8).collect();
    match round_trip(VsfType::kgr(pq.clone()), b"kgr") {
        VsfType::kgr(b) => assert_eq!(b, pq),
        _ => panic!("kgr came back as another type"),
    }
}

#[cfg(feature = "inspect")]
#[test]
fn signing_key_never_shown() {
    let pq: Vec<u8> = vec![0xA5; 512];
    for shown in [vsf::inspect::format_value_literal(&VsfType::kgr(pq.clone())), vsf::inspect::format_value(&VsfType::kgr(pq.clone()))] {
        assert!(shown.contains("kgr"), "names the type: {shown}");
        assert!(!shown.to_ascii_lowercase().contains("a5a5"), "prints no key bytes: {shown}");
    }
}

#[test]
fn ed25519_signing_seed_round_trips() {
    // An Ed25519 signing seed is 32 bytes (RFC 8032's private key); the bytes are only a pattern here.
    let seed: Vec<u8> = (0..32).map(|i| (i * 11 + 9) as u8).collect();
    match round_trip(VsfType::kge(seed.clone()), b"kge") {
        VsfType::kge(b) => assert_eq!(b, seed),
        _ => panic!("kge came back as another type"),
    }
}

#[cfg(feature = "inspect")]
#[test]
fn ed25519_signing_seed_never_shown() {
    let seed: Vec<u8> = vec![0xA5; 32];
    for shown in [vsf::inspect::format_value_literal(&VsfType::kge(seed.clone())), vsf::inspect::format_value(&VsfType::kge(seed.clone()))] {
        assert!(shown.contains("kge"), "names the type: {shown}");
        assert!(!shown.to_ascii_lowercase().contains("a5a5"), "prints no key bytes: {shown}");
    }
}

/// The post-quantum signing keys of the `kg` family: Falcon (`kgf`), FN-DSA on Spirix arithmetic (`kgn`) and SPHINCS+ / SLH-DSA (`kgs`). The bytes are only a pattern; the lengths are the schemes' own at their smallest parameter sets.
#[test]
fn post_quantum_signing_keys_round_trip() {
    let pattern = |n: usize| (0..n).map(|i| (i * 17 + 3) as u8).collect::<Vec<u8>>();
    let falcon = pattern(1281);
    match round_trip(VsfType::kgf(falcon.clone()), b"kgf") {
        VsfType::kgf(b) => assert_eq!(b, falcon),
        _ => panic!("kgf came back as another type"),
    }
    match round_trip(VsfType::kgn(falcon.clone()), b"kgn") {
        VsfType::kgn(b) => assert_eq!(b, falcon),
        _ => panic!("kgn came back as another type"),
    }
    let sphincs = pattern(64);
    match round_trip(VsfType::kgs(sphincs.clone()), b"kgs") {
        VsfType::kgs(b) => assert_eq!(b, sphincs),
        _ => panic!("kgs came back as another type"),
    }
    // The same bytes under `kgf` and `kgn` are keys of different schemes.
    assert_ne!(VsfType::kgf(falcon.clone()), VsfType::kgn(falcon));
}

#[cfg(feature = "inspect")]
#[test]
fn post_quantum_signing_keys_never_shown() {
    for (name, key) in [("kgf", VsfType::kgf(vec![0xA5; 1281])), ("kgn", VsfType::kgn(vec![0xA5; 1281])), ("kgs", VsfType::kgs(vec![0xA5; 64]))] {
        for shown in [vsf::inspect::format_value_literal(&key), vsf::inspect::format_value(&key)] {
            assert!(shown.contains(name), "names the type: {shown}");
            assert!(!shown.to_ascii_lowercase().contains("a5a5"), "prints no key bytes: {shown}");
        }
    }
}
