//! Host-runnable parity check between the Kotlin `external fun` declarations
//! and the Rust `#[no_mangle]` JNI entry points.
//!
//! Both sides are derived from the source files. A hand-maintained list would
//! drift in exactly the same way the symbols it guards do.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const KOTLIN_DIR: &str = "android/app/src/main/kotlin/com/canon/mobileprint/flutter";
const JNI_PREFIX: &str = "Java_com_canon_mobileprint_flutter_";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rust_core sits alongside the Android app")
        .to_path_buf()
}

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Strip `//` and `/* ... */` comments while preserving line structure.
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &src[i..];
        if let Some(body) = rest.strip_prefix("//") {
            let end = body
                .find('\n')
                .map(|n| i + 2 + n)
                .unwrap_or(src.len());
            out.push('\n');
            i = end;
        } else if let Some(body) = rest.strip_prefix("/*") {
            let close = body.find("*/").map(|n| i + 2 + n);
            i = close.map_or(src.len(), |n| n + 2);
        } else {
            let ch = rest.chars().next().expect("char boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Extract the text between the first `(` and its matching `)`.
fn param_list(src: &str, open_paren: usize) -> String {
    let bytes = src.as_bytes();
    let mut depth = 0i32;
    let mut end = None;
    for (off, &b) in bytes.iter().enumerate().skip(open_paren) {
        match b {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' | b'>' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(off + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end.unwrap_or(src.len());
    src[open_paren + 1..end.saturating_sub(1)].to_string()
}

/// Count parameters at the top nesting level.
fn count_params(params: &str) -> Option<usize> {
    let trimmed = params.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    // Rust allows a trailing comma in parameter lists; drop it so it does not
    // count as an empty parameter.
    let trimmed = trimmed.strip_suffix(',').unwrap_or(trimmed).trim_end();
    if trimmed.is_empty() {
        return Some(0);
    }
    let bytes = trimmed.as_bytes();
    let mut depth = 0i32;
    let mut commas = 0usize;
    for &b in bytes {
        match b {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' | b'>' => depth -= 1,
            b',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    Some(commas + 1)
}

/// `(symbol, parameter_count)` for every `external fun` in a Kotlin file.
fn kotlin_externals(path: &Path) -> Vec<(String, usize)> {
    let src = strip_comments(&fs::read_to_string(path).expect("readable Kotlin source"));
    let scope = src
        .lines()
        .find_map(|line| {
            let line = line.trim_start();
            let rest = line
                .strip_prefix("object ")
                .or_else(|| line.strip_prefix("class "))?
                .trim();
            let name = rest.split(|c: char| c.is_whitespace() || c == '(').next()?;
            Some(name.to_string())
        })
        .unwrap_or_else(|| panic!("no class or object scope in {}", path.display()));

    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(rel) = src[cursor..].find("external fun") {
        let after = cursor + rel + "external fun".len();
        // Skip the space between `external fun` and the method name.
        let after = after + src[after..].len() - src[after..].trim_start().len();
        let rest = &src[after..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let open = rest
            .find('(')
            .unwrap_or_else(|| panic!("external fun {name} has no parameter list"));
        let params = param_list(&src, after + open);
        let count = count_params(&params)
            .unwrap_or_else(|| panic!("unparsable parameter list for {name}"));
        out.push((format!("{JNI_PREFIX}{scope}_{name}"), count));
        cursor = after + open + 1;
    }
    out
}

/// `(symbol, parameter_count)` for every exported JNI entry point.
fn rust_jni_exports(lib: &Path) -> Vec<(String, usize)> {
    let src = strip_comments(&fs::read_to_string(lib).expect("readable Rust source"));
    let mut out = Vec::new();
    for marker in ["#[unsafe(no_mangle)]", "#[no_mangle]"] {
        let mut cursor = 0usize;
        while let Some(rel) = src[cursor..].find(marker) {
            let after_marker = cursor + rel + marker.len();
            let rest = &src[after_marker..];
            let trimmed = strip_comments(rest);
            let trimmed = trimmed.trim_start();
            let signature = trimmed
                .strip_prefix("pub extern \"C\" fn ")
                .or_else(|| trimmed.strip_prefix("pub fn "))
                .unwrap_or_else(|| {
                    panic!("expected a pub extern \"C\" fn signature after no_mangle")
                });
            let raw_name: String = signature
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let symbol = if raw_name.starts_with("Java_") {
                raw_name
            } else {
                format!("{JNI_PREFIX}{raw_name}")
            };
            let open = signature
                .find('(')
                .unwrap_or_else(|| panic!("{symbol} has no parameter list"));
            let params = param_list(signature, open);
            let count = count_params(&params)
                .expect("count parameters")
                .saturating_sub(2);
            out.push((symbol, count));
            cursor = after_marker;
        }
    }
    out.sort();
    out.dedup();
    out
}

fn kotlin_symbols() -> Vec<(String, usize)> {
    let dir = repo_root().join(KOTLIN_DIR);
    let mut collected = Vec::new();
    let mut count = 0;
    for entry in fs::read_dir(&dir).expect("Kotlin directory") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("kt") {
            continue;
        }
        // MainActivity.kt drives the native side through CanonCore and therefore
        // declares no externals itself; that is normal, not a gap.
        collected.extend(kotlin_externals(&path));
        count += 1;
    }
    assert!(count >= 2, "expected at least two Kotlin files");
    collected
}

#[test]
fn jni_symbols_match_between_kotlin_and_rust() {
    let mut kotlin = kotlin_symbols();
    kotlin.sort();
    let rust = rust_jni_exports(&crate_root().join("src/lib.rs"));
    assert!(!rust.is_empty(), "no JNI exports detected");

    let kotlin_names: BTreeSet<&str> = kotlin.iter().map(|(s, _)| s.as_str()).collect();
    let rust_names: BTreeSet<&str> = rust.iter().map(|(s, _)| s.as_str()).collect();

    let missing_in_rust: Vec<_> = kotlin_names
        .iter()
        .copied()
        .filter(|s| !rust_names.contains(s))
        .collect();
    let missing_in_kotlin: Vec<_> = rust_names
        .iter()
        .copied()
        .filter(|s| !kotlin_names.contains(s))
        .collect();

    assert!(
        missing_in_rust.is_empty(),
        "Kotlin externals with no matching Rust export: {missing_in_rust:?}"
    );
    assert!(
        missing_in_kotlin.is_empty(),
        "Rust JNI exports with no Kotlin declaration: {missing_in_kotlin:?}"
    );

    for (symbol, rust_count) in &rust {
        let proto = kotlin
            .iter()
            .find(|(s, _)| s == symbol)
            .unwrap_or_else(|| panic!("missing Kotlin prototype for {symbol}"));
        assert_eq!(
            proto.1,
            *rust_count,
            "parameter count mismatch for {symbol}: Kotlin declares {}, Rust expects {}",
            proto.1,
            rust_count
        );
    }
}
