//! API Endpoints — a browsable catalogue of the HTTP routes in a project.
//!
//! Two surfaces share one scanner:
//! - a web tool window and a quick-search dialog: search, group by module ›
//!   controller, jump to source;
//! - the IDE's `endpoints` extension point, which feeds Search Everywhere,
//!   `.http` URL completion and the "Open in HTTP Client" gutter action.
//!
//! Parsing is incremental: each project keeps the routes parsed from each file,
//! and a file-changed event drops only the files that changed.

pub mod scanner;

use std::collections::{HashMap, HashSet};

use openidea_plugin::endpoints::{Endpoint, EndpointsProvider};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Context, Error, Event, EventKind, Invocation, Location, Plugin, Position, Project, Range,
    TextQuery, host, register_plugin,
};

const VIEW_ID: &str = "endpoints";
/// The quick-search dialog opened by the shortcut.
const GOTO_ID: &str = "goto";
/// Reading a file per controller is the expensive part; bound it.
const MAX_FILES: usize = 600;
const MAX_ROWS: usize = 10_000;
/// How many distinct constant classes one scan may read from disk.
const MAX_CONSTANT_LOOKUPS: usize = 64;

#[derive(Default)]
pub struct ApiEndpoints {
    /// Per project root.
    cache: HashMap<String, ProjectCache>,
}

#[derive(Default)]
struct ProjectCache {
    /// Routes per source file, kept until that file changes.
    parsed: HashMap<String, Vec<scanner::Route>>,
}

struct Scan {
    rows: Vec<Row>,
    files: usize,
    modules: usize,
    truncated: bool,
    root: String,
    dirs: Vec<String>,
}

/// One route as the pages receive it. Field names are one letter to keep the
/// message small: a big project sends thousands of rows on every open.
#[derive(Clone, serde::Serialize)]
struct Row {
    #[serde(rename = "m")]
    method: String,
    #[serde(rename = "p")]
    path: String,
    #[serde(rename = "c")]
    class: String,
    #[serde(rename = "h")]
    handler: String,
    #[serde(rename = "f")]
    file: String,
    #[serde(rename = "l")]
    line: u32,
    #[serde(rename = "o")]
    column: u32,
    #[serde(rename = "k")]
    module: String,
    #[serde(rename = "w")]
    framework: String,
    #[serde(rename = "s")]
    service: Option<String>,
}

#[derive(Default, serde::Deserialize)]
struct PageMsg {
    #[serde(default)]
    op: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    line: u32,
    #[serde(default)]
    column: u32,
}

impl ApiEndpoints {
    fn scan(&mut self, ctx: &Invocation, force: bool) -> Result<Scan, Error> {
        let project = ctx
            .project()
            .ok_or_else(|| Error::Failed("Open a project first".into()))?;
        let root = project.root()?;

        if force {
            self.cache.remove(&root);
        }

        let files = mapping_files(&project, &root)?;
        let dirs = module_dirs(&project, &root)?;
        let wanted: HashSet<&str> = files.iter().map(String::as_str).collect();

        let entry = self.cache.entry(root.clone()).or_default();
        entry.parsed.retain(|path, _| wanted.contains(path.as_str()));

        // Only files without a cached parse are read. A save therefore costs a
        // search plus one file, not the whole project.
        let mut lookup = ConstantLookup::new(&project);
        for file in files.iter().take(MAX_FILES) {
            if entry.parsed.contains_key(file) {
                continue;
            }
            let Ok(text) = project.read_file(file) else { continue };
            let routes =
                scanner::parse_file_with(&text, &mut |class, name| lookup.get(class, name));
            entry.parsed.insert(file.clone(), routes);
        }

        let mut rows = Vec::new();
        let mut truncated = files.len() > MAX_FILES;
        'outer: for file in files.iter().take(MAX_FILES) {
            let Some(routes) = entry.parsed.get(file) else { continue };
            let module = module_of(file, &dirs, &root);
            for route in routes {
                if rows.len() >= MAX_ROWS {
                    truncated = true;
                    break 'outer;
                }
                rows.push(Row {
                    method: route.method.clone(),
                    path: route.path.clone(),
                    class: route.class_name.clone(),
                    handler: route.handler.clone(),
                    file: file.clone(),
                    line: route.line,
                    column: route.column,
                    module: module.clone(),
                    framework: route.frame.label().to_string(),
                    service: route.service.clone(),
                });
            }
        }

        rows.sort_by(|a, b| {
            (&a.module, &a.class, &a.path, &a.method).cmp(&(&b.module, &b.class, &b.path, &b.method))
        });

        Ok(Scan {
            files: files.len(),
            modules: dirs.len(),
            truncated,
            root,
            dirs,
            rows,
        })
    }

    /// Sends the page everything it needs; the page renders it.
    fn send(&mut self, view: &str, ctx: &Invocation, force: bool) -> Result<(), Error> {
        let payload = match self.scan(ctx, force) {
            Ok(scan) => {
                let current = current_module(ctx, &scan);
                let stats = serde_json::json!({
                    "endpoints": scan.rows.len(),
                    "files": scan.files,
                    "modules": scan.modules,
                    "truncated": scan.truncated,
                });
                serde_json::json!({
                    "type": "data",
                    "rows": scan.rows,
                    "stats": stats,
                    "current": current,
                    "locale": host::locale(),
                })
                .to_string()
            }
            Err(error) => serde_json::json!({
                "type": "error",
                "message": error.to_string(),
            })
            .to_string(),
        };
        host::post_view_message(view, &payload)
    }
}

impl Plugin for ApiEndpoints {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        let _ = host::subscribe(EventKind::FilesChanged);
        let _ = host::subscribe(EventKind::ProjectClosed);
        Ok(())
    }

    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "goto" => {
                host::reveal_view(GOTO_ID)?;
                // Revealing an open dialog does nothing; put the caret back in
                // its filter either way.
                let _ = host::post_view_message(GOTO_ID, r#"{"type":"focus"}"#);
                Ok(None)
            }
            "open" => {
                host::reveal_view(VIEW_ID)?;
                // Put the caret in the filter when the window was already open.
                let _ = host::post_view_message(VIEW_ID, r#"{"type":"focus"}"#);
                Ok(None)
            }
            "refresh" => {
                host::reveal_view(VIEW_ID)?;
                let scan = self.scan(ctx, true)?;
                let _ = self.send(VIEW_ID, ctx, false);
                Ok(Some(format!(
                    "{} endpoints from {} files",
                    scan.rows.len(),
                    scan.files
                )))
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }

    fn handle_events(&mut self, events: &[Event], _ctx: &Invocation) {
        let mut stale = false;
        for event in events {
            match event {
                Event::FilesChanged(changed) => {
                    let touched: Vec<&String> = changed
                        .created
                        .iter()
                        .chain(&changed.modified)
                        .chain(&changed.removed)
                        .filter(|path| is_source(path))
                        .collect();
                    if touched.is_empty() {
                        continue;
                    }
                    match &changed.project {
                        Some(project) => {
                            let key = project.replace('\\', "/");
                            let mut matched = false;
                            for (root, cache) in self.cache.iter_mut() {
                                if root.replace('\\', "/") != key {
                                    continue;
                                }
                                matched = true;
                                for path in &touched {
                                    cache.parsed.remove(*path);
                                }
                            }
                            // An unfamiliar root shape: drop everything rather
                            // than serve routes parsed from a changed file.
                            if !matched {
                                self.cache.clear();
                            }
                        }
                        None => self.cache.clear(),
                    }
                    stale = true;
                }
                Event::ProjectClosed(root) => {
                    self.cache.remove(root);
                }
                _ => {}
            }
        }
        if stale {
            // The page asks for fresh data when it sees this; a page that is
            // not open simply never receives it.
            let _ = host::post_view_message(VIEW_ID, r#"{"type":"stale"}"#);
        }
    }
}

impl Views for ApiEndpoints {
    fn render(
        &mut self,
        _view: &str,
        _viewport: Option<Viewport>,
        ctx: &Invocation,
    ) -> Result<View, Error> {
        // Web views are drawn by their page; this is only a fallback body.
        let scan = self.scan(ctx, false)?;
        Ok(View::message(&format!(
            "{} endpoints in {} files",
            scan.rows.len(),
            scan.files
        )))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW_ID && view != GOTO_ID {
            return Ok(());
        }
        let ViewEvent::Message(text) = event else {
            return Ok(());
        };
        let msg: PageMsg = serde_json::from_str(&text).unwrap_or_default();
        match msg.op.as_str() {
            "hello" => self.send(view, ctx, false),
            "refresh" => self.send(view, ctx, true),
            "open" => {
                if msg.path.is_empty() {
                    return Ok(());
                }
                host::open_location(&msg.path, msg.line, msg.column)
            }
            _ => Ok(()),
        }
    }
}

impl EndpointsProvider for ApiEndpoints {
    fn endpoints(&mut self, ctx: &Invocation) -> Result<Vec<Endpoint>, Error> {
        let scan = self.scan(ctx, false)?;
        Ok(scan
            .rows
            .into_iter()
            .map(|row| {
                let framework = match &row.service {
                    Some(service) => format!("Feign ({service})"),
                    None => row.framework.clone(),
                };
                Endpoint {
                    method: (row.method != "ANY").then(|| row.method.clone()),
                    path: row.path,
                    framework,
                    handler: Some(format!("{}#{}", row.class, row.handler)),
                    location: Location {
                        path: row.file,
                        range: Range::new(
                            Position::new(row.line, row.column),
                            Position::new(row.line, row.column),
                        ),
                    },
                }
            })
            .collect())
    }
}

// ------------------------------------------------------------------ scanning

/// The module of the file open in the invoking window, when it is inside the
/// project. The pages use it for their "only this module" filter.
fn current_module(ctx: &Invocation, scan: &Scan) -> Option<String> {
    let editor = ctx.editor()?;
    let path = editor.path();
    let root = scan.root.replace('\\', "/");
    let normalized = path.replace('\\', "/");
    if !normalized.starts_with(root.trim_end_matches('/')) {
        return None;
    }
    Some(module_of(&path, &scan.dirs, &scan.root))
}

fn mapping_files(project: &Project, root: &str) -> Result<Vec<String>, Error> {
    let query = TextQuery {
        pattern: r"@(?:Request|Get|Post|Put|Delete|Patch)Mapping\b|@FeignClient\b|@Path\b|@(?:GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\b".into(),
        regex: true,
        include: vec!["**/*.java".into(), "**/*.kt".into()],
        ..Default::default()
    };
    let found = project.search_text(&query, 8_000)?;
    let mut files: Vec<String> = found
        .matches
        .into_iter()
        .map(|hit| hit.location.path)
        .filter(|path| !is_generated(path, root))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

fn module_dirs(project: &Project, root: &str) -> Result<Vec<String>, Error> {
    let mut dirs = Vec::new();
    for glob in ["**/pom.xml", "**/build.gradle", "**/build.gradle.kts"] {
        let Ok(found) = project.find_files(glob, 2_000) else { continue };
        for file in found {
            if is_generated(&file, root) {
                continue;
            }
            if let Some((parent, _)) = file.rsplit_once(['/', '\\']) {
                dirs.push(parent.to_string());
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    Ok(dirs)
}

/// `ApiPaths.BASE` where `ApiPaths` lives in another file: find the class file
/// by name, read it once per scan, and reuse its `String NAME = "…"` values.
struct ConstantLookup<'a> {
    project: &'a Project,
    cache: HashMap<String, HashMap<String, String>>,
    budget: usize,
}

impl<'a> ConstantLookup<'a> {
    fn new(project: &'a Project) -> Self {
        Self {
            project,
            cache: HashMap::new(),
            budget: MAX_CONSTANT_LOOKUPS,
        }
    }

    fn get(&mut self, class: &str, name: &str) -> Option<String> {
        if class.is_empty() {
            return None;
        }
        if !self.cache.contains_key(class) {
            if self.budget == 0 {
                return None;
            }
            self.budget -= 1;
            let mut constants = HashMap::new();
            for extension in ["java", "kt"] {
                let glob = format!("**/{class}.{extension}");
                let Ok(files) = self.project.find_files(&glob, 5) else { continue };
                for file in files {
                    if let Ok(text) = self.project.read_file(&file) {
                        constants.extend(scanner::constants_in(&text));
                    }
                }
            }
            self.cache.insert(class.to_string(), constants);
        }
        self.cache.get(class).and_then(|map| map.get(name)).cloned()
    }
}

fn module_of(file: &str, dirs: &[String], root: &str) -> String {
    let norm = |path: &str| path.replace('\\', "/");
    let normalized = norm(file);
    let root_norm = norm(root).trim_end_matches('/').to_string();
    let base = |path: &str| {
        norm(path)
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    };

    let mut best: Option<&String> = None;
    for dir in dirs {
        let candidate = norm(dir);
        if normalized.starts_with(&format!("{candidate}/"))
            && best.map_or(true, |current| candidate.len() > norm(current).len())
        {
            best = Some(dir);
        }
    }

    let Some(dir) = best else { return base(root) };
    let dir_norm = norm(dir).trim_end_matches('/').to_string();
    if dir_norm == root_norm {
        return base(root);
    }
    match dir_norm.strip_prefix(&format!("{root_norm}/")) {
        Some(rel) if !rel.is_empty() => rel.to_string(),
        _ => base(dir),
    }
}

/// Directories whose contents are copies or build output, not the project's
/// own sources: hidden directories (`.merge_tooling`, `.git`, `.idea`) and the
/// usual output folders. Paths are compared relative to the project root, so a
/// project that itself lives in a dot-directory still works.
pub fn is_generated(path: &str, root: &str) -> bool {
    const OUTPUT: &[&str] = &["target", "build", "out", "bin", "dist", "node_modules", "_orig"];
    let normalized = path.replace('\\', "/");
    let root = root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let relative = normalized.strip_prefix(root).unwrap_or(&normalized);
    relative
        .split('/')
        .filter(|segment| !segment.is_empty())
        .any(|segment| {
            (segment.len() > 1 && segment.starts_with('.'))
                || OUTPUT.iter().any(|dir| dir.eq_ignore_ascii_case(segment))
        })
}

fn is_source(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".java")
        || lower.ends_with(".kt")
        || lower.ends_with("pom.xml")
        || lower.ends_with("build.gradle")
        || lower.ends_with("build.gradle.kts")
}

register_plugin!(ApiEndpoints, views, endpoints);

#[cfg(test)]
mod tests {
    use super::{is_generated, is_source, module_of};

    #[test]
    fn module_is_the_nearest_build_root() {
        let root = r"E:\p";
        let dirs = vec![
            r"E:\p\service-a".to_string(),
            r"E:\p\service-a\sub".to_string(),
        ];
        assert_eq!(module_of(r"E:\p\service-a\src\A.java", &dirs, root), "service-a");
        assert_eq!(
            module_of(r"E:\p\service-a\sub\src\A.java", &dirs, root),
            "service-a/sub"
        );
        assert_eq!(module_of(r"E:\p\other\A.java", &dirs, root), "p");
        assert_eq!(module_of(r"E:\p\pom.xml", &[], root), "p");
    }

    #[test]
    fn generated_directories_are_skipped() {
        assert!(is_generated(r"E:\p\.merge_tooling\_orig\a\A.java", r"E:\p"));
        assert!(is_generated(r"E:\p\svc\target\classes\A.java", r"E:\p"));
        assert!(is_generated(r"E:\p\web\node_modules\x\A.js", r"E:\p"));
        assert!(!is_generated(r"E:\p\svc\src\A.java", r"E:\p"));
        // A project that itself lives in a dot-directory is not filtered away.
        assert!(!is_generated(
            r"E:\work\.projects\p\src\A.java",
            r"E:\work\.projects\p"
        ));
    }

    #[test]
    fn only_sources_and_build_files_invalidate() {
        assert!(is_source(r"E:\p\A.java"));
        assert!(is_source(r"E:\p\A.kt"));
        assert!(is_source(r"E:\p\pom.xml"));
        assert!(is_source(r"E:\p\build.gradle.kts"));
        assert!(!is_source(r"E:\p\readme.md"));
        assert!(!is_source(r"E:\p\A.class"));
    }
}
