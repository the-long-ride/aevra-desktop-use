// Reject stale guest artifacts after switching target, runner revision or branch.
// Release builds always prepare the guest from source; the stamp is an
// additional consistency check, not a signature for third-party artifacts.
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};

const PREPARE: &str = "run node scripts/prepare-code-mode.mjs before building Desktop";

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let lockfile = root.join("Cargo.lock");
    println!("cargo:rerun-if-changed={}", lockfile.display());
    let lock = fs::read_to_string(lockfile).expect("read desktop Cargo.lock");
    let revision = lock
        .split("[[package]]")
        .find(|entry| {
            entry
                .lines()
                .any(|line| line == "name = \"aevra-code-mode\"")
        })
        .and_then(|entry| {
            entry.lines().find_map(|line| {
                line.strip_prefix("source = \"git+https://github.com/the-long-ride/aevra.git?rev=")
            })
        })
        .and_then(|line| line.strip_suffix('"')?.split_once('#'))
        .filter(|(pin, id)| {
            pin == id && id.len() == 40 && id.bytes().all(|x| x.is_ascii_hexdigit())
        })
        .map(|(_, id)| id)
        .expect("expected a revision-pinned Code Mode runner");
    let asset = root.join("target/code-mode/aevra-code-mode.cwasm");
    let stamp = asset.with_extension("cwasm.stamp");
    println!("cargo:rerun-if-changed={}", asset.display());
    println!("cargo:rerun-if-changed={}", stamp.display());
    let target = env::var("TARGET").unwrap();
    assert_eq!(
        env::var("HOST").unwrap(),
        target,
        "build the guest natively"
    );
    let embedded = PathBuf::from(env::var_os("AEVRA_CODE_MODE_PRECOMPILED").expect(PREPARE));
    assert_eq!(
        asset.canonicalize().expect(PREPARE),
        embedded.canonicalize().expect(PREPARE)
    );
    let checksum = Sha256::digest(fs::read(asset).expect(PREPARE));
    let expected = format!("{revision}\n{target}\n{checksum:x}\n");
    assert_eq!(
        fs::read_to_string(stamp).expect(PREPARE),
        expected,
        "{PREPARE}"
    );
}
