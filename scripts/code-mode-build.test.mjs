import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pinnedGuest } from "./prepare-code-mode.mjs";

test("runner and guest have exactly one approved, full, immutable revision", () => {
  const id = "a".repeat(40);
  const pkg = {
    name: "aevra-code-mode",
    source: "git+https://github.com/the-long-ride/aevra.git?rev=" + id + "#" + id,
    manifest_path: resolve("tooling/code-mode/runner/Cargo.toml"),
  };
  assert.deepEqual(pinnedGuest([pkg]), {
    revision: id, manifest: resolve("tooling/code-mode/guest/Cargo.toml"),
  });
  for (const source of [
    null, pkg.source.replace("aevra.git", "other.git"),
    pkg.source.replace("?rev=", "?branch="), pkg.source.slice(0, -1) + "b",
  ]) {
    assert.throws(() => pinnedGuest([{ ...pkg, source }]), /revision-pinned/);
  }
  assert.throws(() => pinnedGuest([pkg, pkg]), /revision-pinned/);
});

test("native CI and packaging build the pinned guest before desktop binaries", () => {
  for (const file of ["ci.yml", "release.yml"]) {
    const yml = readFileSync(".github/workflows/" + file, "utf8");
    const i = yml.indexOf("node scripts/prepare-code-mode.mjs");
    assert.ok(i > 0 && i < yml.indexOf("cargo build --release --locked"));
    assert.ok(yml.includes("rustup target add wasm32-wasip1"));
  }
});

test("each GUI and CLI release packages the upstream Code Mode notices", () => {
  for (const name of ["AEVRA-CORE", "WASMTIME", "BOA-MIT", "BOA-UNLICENSE"]) {
    const notice = readFileSync(`packaging/licenses/code-mode/${name}.txt`, "utf8");
    assert.match(notice, /Permission is hereby granted|Apache License|public domain/);
  }
  const ci = readFileSync(".github/workflows/ci.yml", "utf8");
  assert.match(ci, /cargo test -p desktop-app --no-default-features --lib --locked --test code_mode_stdio/);
  const release = readFileSync(".github/workflows/release.yml", "utf8");
  assert.equal(
    release.match(/(?:Copy-Item -Recurse|cp -R) packaging\/licenses\/code-mode /g)?.length,
    6,
    "each OS must ship both notices directories",
  );
});
