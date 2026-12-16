// Both crates must come from one immutable upstream source. Cargo checks out
// that revision independently of the canonical helper's reviewed submodule.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, resolve, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const target = "wasm32-wasip1";
const runnerSource =
  /^git\+https:\/\/github\.com\/the-long-ride\/aevra\.git\?rev=([a-f0-9]{40})#\1$/;

export function pinnedGuest(packages) {
  const runners = packages.filter((p) => p.name === "aevra-code-mode");
  if (runners.length !== 1 || !runnerSource.test(runners[0].source ?? "")) {
    throw new Error("Expected one revision-pinned Aevra Code Mode runner");
  }
  const manifest = runners[0].manifest_path;
  return {
    manifest: resolve(dirname(manifest), "../guest/Cargo.toml"),
    revision: runnerSource.exec(runners[0].source)[1],
  };
}

function prepare() {
  const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" })
    .match(/^host: (\S+)$/m)?.[1];
  if (!host) throw new Error("Cannot determine the native Rust target");
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--locked", "--format-version=1", "--filter-platform", host],
      { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
    ),
  );
  const { manifest, revision } = pinnedGuest(metadata.packages);
  const output = join(root, "target", "code-mode");
  const build = join(output, "guest-build");
  execFileSync(
    "cargo",
    [
      "build", "--release", "--locked", "--target", target,
      "--manifest-path", manifest, "--target-dir", build,
    ],
    { cwd: root, stdio: "inherit" },
  );
  const wasm = join(build, target, "release", "aevra-code-mode-guest.wasm");
  if (!readFileSync(wasm).subarray(0, 8).equals(Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]))) {
    throw new Error("Code Mode guest was not a WebAssembly module");
  }
  // Compile only the project-owned guest. Native bytes are target-specific
  // and are never taken from a release download or a client argument.
  const runner = resolve(dirname(manifest), "../runner/Cargo.toml");
  const native = join(output, "native-build");
  execFileSync(
    "cargo",
    [
      "build", "--release", "--locked", "--manifest-path", runner,
      "--target-dir", native, "--target", host,
      "--bin", "aevra-code-mode-compile", "--features", "compile-guest",
    ],
    { cwd: root, stdio: "inherit" },
  );
  const name = "aevra-code-mode-compile" + (process.platform === "win32" ? ".exe" : "");
  const precompile = join(native, host, "release", name);
  const artifact = join(output, "aevra-code-mode.cwasm");
  execFileSync(precompile, [wasm, artifact], { cwd: root, stdio: "inherit" });
  const digest = createHash("sha256").update(readFileSync(artifact)).digest("hex");
  writeFileSync(artifact + ".stamp", [revision, host, digest].join("\n") + "\n");
  console.log("Prepared local sandbox guest", revision);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  prepare();
}
