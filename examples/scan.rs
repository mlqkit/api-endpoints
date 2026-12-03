//! Parses Java/Kotlin sources on disk and prints the routes it finds.
//!
//! `cargo run --example scan -- <dir-or-file>…`
//!
//! A development aid: it exercises the same scanner the plugin uses, against
//! real projects, without loading the IDE.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: scan <dir-or-file>…");
        std::process::exit(2);
    }

    let root = &args[0];
    let mut total = 0usize;
    let mut files = 0usize;
    for arg in &args {
        walk(Path::new(arg), root, &mut files, &mut total);
    }
    eprintln!("--- {total} routes from {files} files");
}

fn walk(path: &Path, root: &str, files: &mut usize, total: &mut usize) {
    if openidea_api_endpoints::is_generated(&path.to_string_lossy(), root) {
        return;
    }
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "target" || name == ".git" || name == "node_modules" {
                continue;
            }
            walk(&entry.path(), root, files, total);
        }
        return;
    }

    let is_source = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext == "java" || ext == "kt");
    if !is_source {
        return;
    }

    let Ok(text) = std::fs::read_to_string(path) else { return };
    let routes = openidea_api_endpoints::scanner::parse_file(&text);
    if routes.is_empty() {
        return;
    }
    *files += 1;
    for route in routes {
        *total += 1;
        println!(
            "{:<7} {:<52} {}#{}  {}:{}",
            route.method,
            route.path,
            route.class_name,
            route.handler,
            path.display(),
            route.line + 1
        );
    }
}
