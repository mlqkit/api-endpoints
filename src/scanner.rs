//! Spring MVC / JAX-RS / Feign route extraction.
//!
//! This is a tolerant tokenizer rather than a real parser. It understands the
//! parts of Java and Kotlin that matter here: comments and strings (so an
//! annotation inside a comment is not a route), annotations with arguments,
//! type declarations and method declarations. Annotations attach to the next
//! type or method, the way the compiler reads them.
//!
//! Positions are zero-based lines and UTF-16 columns, which is what the IDE
//! wants for `location`.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    Spring,
    Feign,
    JaxRs,
}

impl Frame {
    pub fn label(self) -> &'static str {
        match self {
            Frame::Spring => "Spring",
            Frame::Feign => "Feign",
            Frame::JaxRs => "JAX-RS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// `GET`, `POST`, … or `ANY` (`@RequestMapping` without a method).
    pub method: String,
    /// Full path, always starting with `/`.
    pub path: String,
    pub class_name: String,
    pub handler: String,
    /// Zero-based line of the method name.
    pub line: u32,
    /// UTF-16 column of the method name.
    pub column: u32,
    pub frame: Frame,
    /// `@FeignClient` target service, when it could be read.
    pub service: Option<String>,
}

const MAX_ROUTES_PER_FILE: usize = 256;

pub fn parse_file(text: &str) -> Vec<Route> {
    parse_file_with(text, &mut |_, _| None)
}

/// The same parse, with a way to resolve `Qualifier.NAME` constants defined in
/// other files (`ApiPaths.BASE`). `resolve(class, name)` returns the value.
pub fn parse_file_with(
    text: &str,
    resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
) -> Vec<Route> {
    let tokens = tokenize(text);
    let consts = collect_constants(&tokens);
    Parser {
        tokens,
        consts,
        resolve,
        i: 0,
        depth: 0,
        pending: Vec::new(),
        stack: Vec::new(),
        out: Vec::new(),
    }
    .run()
}

/// The `String NAME = "value"` constants of a file, for resolving qualified
/// references from another file.
pub fn constants_in(text: &str) -> HashMap<String, String> {
    collect_constants(&tokenize(text))
}

/// `String PREFIX = "/x";` and Kotlin `const val PREFIX = "/x"`, for the very
/// common `@GetMapping(PREFIX + "/queryById")` shape. Same file only.
fn collect_constants(tokens: &[Token]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for i in 1..tokens.len().saturating_sub(2) {
        let (Kind::Ident(kind), Kind::Ident(name)) = (&tokens[i - 1].kind, &tokens[i].kind) else {
            continue;
        };
        if kind != "String" && kind != "val" {
            continue;
        }
        let Some(Token { kind: Kind::Punct('='), .. }) = tokens.get(i + 1) else { continue };
        let Some(Token { kind: Kind::Str(value), .. }) = tokens.get(i + 2) else { continue };
        map.insert(name.clone(), value.clone());
    }
    map
}

// ------------------------------------------------------------------ tokens

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Ident(String),
    Str(String),
    Punct(char),
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    line: u32,
    col: u32,
}

fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut line = 0u32;
    let mut col = 0u32;
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            col = 0;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            col += c.len_utf16() as u32;
            i += 1;
            continue;
        }

        // Comments: `//` to end of line, `/* … */` (Kotlin allows nesting).
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let mut depth = 1usize;
            i += 2;
            col += 2;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                    col += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                    col += 2;
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                        col = 0;
                    } else {
                        col += chars[i].len_utf16() as u32;
                    }
                    i += 1;
                }
            }
            continue;
        }

        // Text blocks and Kotlin raw strings: `""" … """`.
        if c == '"' && i + 2 < chars.len() && chars[i + 1] == '"' && chars[i + 2] == '"' {
            let start_line = line;
            let start_col = col;
            i += 3;
            col += 3;
            let mut value = String::new();
            while i < chars.len() {
                if i + 2 < chars.len() && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    col += 3;
                    break;
                }
                let ch = chars[i];
                if ch == '\n' {
                    line += 1;
                    col = 0;
                } else {
                    col += ch.len_utf16() as u32;
                }
                value.push(ch);
                i += 1;
            }
            out.push(Token { kind: Kind::Str(value), line: start_line, col: start_col });
            continue;
        }

        if c == '"' {
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut value = String::new();
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    value.push(match next {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                    i += 2;
                    col += 2;
                    continue;
                }
                if ch == '"' || ch == '\n' {
                    if ch == '"' {
                        i += 1;
                        col += 1;
                    }
                    break;
                }
                value.push(ch);
                col += ch.len_utf16() as u32;
                i += 1;
            }
            out.push(Token { kind: Kind::Str(value), line: start_line, col: start_col });
            continue;
        }

        if c == '\'' {
            i += 1;
            col += 1;
            while i < chars.len() && chars[i] != '\'' && chars[i] != '\n' {
                if chars[i] == '\\' {
                    i += 1;
                    col += 1;
                }
                i += 1;
                col += 1;
            }
            if i < chars.len() && chars[i] == '\'' {
                i += 1;
                col += 1;
            }
            continue;
        }

        if c.is_alphanumeric() || c == '_' || c == '$' {
            let start_line = line;
            let start_col = col;
            let mut ident = String::new();
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                ident.push(chars[i]);
                col += chars[i].len_utf16() as u32;
                i += 1;
            }
            out.push(Token { kind: Kind::Ident(ident), line: start_line, col: start_col });
            continue;
        }

        // Numbers carry nothing we need; skip `123`, `0x1f`, `1.5f`, `1_000`.
        if c.is_ascii_digit() {
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
                col += 1;
            }
            continue;
        }

        out.push(Token { kind: Kind::Punct(c), line, col });
        col += 1;
        i += 1;
    }

    out
}

// --------------------------------------------------------------- structure

#[derive(Debug, Clone)]
struct Ann {
    name: String,
    args: Option<Vec<Token>>,
}

impl Ann {
    fn is_mapping(&self) -> bool {
        matches!(
            self.name.as_str(),
            "RequestMapping"
                | "GetMapping"
                | "PostMapping"
                | "PutMapping"
                | "DeleteMapping"
                | "PatchMapping"
                | "Path"
                | "GET"
                | "POST"
                | "PUT"
                | "DELETE"
                | "PATCH"
                | "HEAD"
                | "OPTIONS"
        )
    }

    /// The strings of `value` or `path`, falling back to the positional value.
    /// Same-file constants and `Qualifier.NAME` references are substituted.
    fn paths(
        &self,
        consts: &HashMap<String, String>,
        resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
    ) -> Vec<String> {
        let mut strings = Vec::new();
        if let Some(args) = &self.args {
            for (key, tokens) in split_attrs(args) {
                if key.as_deref() == Some("value") || key.as_deref() == Some("path") {
                    strings.extend(path_values(&tokens, consts, resolve));
                }
            }
            if strings.is_empty()
                && let Some(tokens) = positional(args)
            {
                strings.extend(path_values(&tokens, consts, resolve));
            }
        }
        strings
    }

    /// `@RequestMapping(method = RequestMethod.GET)` and `method = {GET, POST}`.
    fn verbs(&self) -> Vec<String> {
        let Some(args) = &self.args else { return Vec::new() };
        let mut out = Vec::new();
        for (key, tokens) in split_attrs(args) {
            if key.as_deref() != Some("method") {
                continue;
            }
            for token in &tokens {
                if let Kind::Ident(word) = &token.kind
                    && is_http_verb(word)
                {
                    out.push(word.clone());
                }
            }
        }
        out
    }
}

fn is_http_verb(word: &str) -> bool {
    matches!(word, "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS")
}

/// Top-level `key = value` pairs of an annotation's arguments.
fn split_attrs(args: &[Token]) -> Vec<(Option<String>, Vec<Token>)> {
    let mut parts: Vec<Vec<Token>> = Vec::new();
    let mut current: Vec<Token> = Vec::new();
    let mut depth = 0i32;
    for token in args {
        match &token.kind {
            Kind::Punct('(') | Kind::Punct('[') | Kind::Punct('{') => depth += 1,
            Kind::Punct(')') | Kind::Punct(']') | Kind::Punct('}') => depth -= 1,
            Kind::Punct(',') if depth <= 0 => {
                parts.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(token.clone());
    }
    if !current.is_empty() {
        parts.push(current);
    }

    let mut out = Vec::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        if let (Kind::Ident(key), Some(Token { kind: Kind::Punct('='), .. })) =
            (&part[0].kind, part.get(1))
            && part.get(2).map(|t| !matches!(t.kind, Kind::Punct('='))).unwrap_or(true)
        {
            out.push((Some(key.clone()), part[2..].to_vec()));
        } else {
            out.push((None, part));
        }
    }
    out
}

fn positional(args: &[Token]) -> Option<Vec<Token>> {
    split_attrs(args)
        .into_iter()
        .find_map(|(key, tokens)| if key.is_none() { Some(tokens) } else { None })
}

fn strings_of(tokens: &[Token]) -> Vec<String> {
    tokens
        .iter()
        .filter_map(|t| match &t.kind {
            Kind::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[derive(Debug)]
struct TypeCtx {
    name: String,
    prefix: Vec<String>,
    frame: Frame,
    service: Option<String>,
    controller: bool,
    /// Brace depth outside the type's body.
    depth: usize,
}

// ------------------------------------------------------------------ parser

struct Parser<'a> {
    tokens: Vec<Token>,
    consts: HashMap<String, String>,
    resolve: &'a mut dyn FnMut(&str, &str) -> Option<String>,
    i: usize,
    depth: usize,
    pending: Vec<Ann>,
    stack: Vec<TypeCtx>,
    out: Vec<Route>,
}

impl Parser<'_> {
    fn run(mut self) -> Vec<Route> {
        while self.i < self.tokens.len() {
            let token = self.tokens[self.i].clone();
            match &token.kind {
                Kind::Punct('@') => self.annotation(),
                Kind::Punct('{') => {
                    self.depth += 1;
                    self.pending.clear();
                    self.i += 1;
                }
                Kind::Punct('}') => {
                    self.depth = self.depth.saturating_sub(1);
                    while self.stack.last().is_some_and(|ctx| ctx.depth >= self.depth) {
                        self.stack.pop();
                    }
                    self.pending.clear();
                    self.i += 1;
                }
                Kind::Punct(';') | Kind::Punct(')') => {
                    self.pending.clear();
                    self.i += 1;
                }
                Kind::Ident(word) if is_type_keyword(word) => self.type_decl(),
                Kind::Ident(word) => {
                    let is_call = matches!(
                        self.tokens.get(self.i + 1).map(|t| &t.kind),
                        Some(Kind::Punct('('))
                    );
                    // `new Foo(` and `return bar(` are not declarations.
                    let after_keyword = self.i > 0
                        && matches!(
                            self.tokens.get(self.i - 1).map(|t| &t.kind),
                            Some(Kind::Ident(prev)) if is_keyword(prev)
                        );
                    if is_call && !is_keyword(word) && !after_keyword && self.has_mapping() {
                        self.method(word.clone(), token.line, token.col);
                    } else {
                        self.i += 1;
                    }
                }
                _ => self.i += 1,
            }
        }
        self.out
    }

    fn has_mapping(&self) -> bool {
        self.pending.iter().any(Ann::is_mapping)
    }

    fn annotation(&mut self) {
        let start = self.i;
        self.i += 1; // past '@'
        // Kotlin use-site target: `@get:JsonProperty`.
        if let (Some(Kind::Ident(_)), Some(Token { kind: Kind::Punct(':'), .. })) =
            (self.tokens.get(self.i).map(|t| &t.kind), self.tokens.get(self.i + 1))
        {
            self.i += 2;
        }
        let Some(Kind::Ident(name)) = self.tokens.get(self.i).map(|t| t.kind.clone()) else {
            self.i = start + 1;
            return;
        };
        self.i += 1;

        // `@interface Foo` declares an annotation type, not an annotation.
        if name == "interface" {
            self.type_decl_after_keyword();
            return;
        }

        let args = if matches!(self.tokens.get(self.i).map(|t| &t.kind), Some(Kind::Punct('('))) {
            Some(self.paren_args())
        } else {
            None
        };
        self.pending.push(Ann { name, args });
    }

    /// Reads `( … )` starting at the current token and leaves `i` past it.
    fn paren_args(&mut self) -> Vec<Token> {
        let mut depth = 0i32;
        let mut out = Vec::new();
        while self.i < self.tokens.len() {
            let token = self.tokens[self.i].clone();
            self.i += 1;
            match &token.kind {
                Kind::Punct('(') => {
                    depth += 1;
                    if depth == 1 {
                        continue;
                    }
                }
                Kind::Punct(')') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            out.push(token);
        }
        out
    }

    fn type_decl(&mut self) {
        self.i += 1; // past `class` / `interface` / `enum` / `object`
        // Kotlin: `enum class Foo`.
        if let Some(Kind::Ident(next)) = self.tokens.get(self.i).map(|t| t.kind.clone())
            && next == "class"
        {
            self.i += 1;
        }
        self.type_decl_after_keyword();
    }

    fn type_decl_after_keyword(&mut self) {
        let Some(Kind::Ident(name)) = self.tokens.get(self.i).map(|t| t.kind.clone()) else {
            return;
        };
        self.i += 1;

        let anns: Vec<Ann> = self.pending.drain(..).collect();
        let has = |n: &str| anns.iter().any(|a| a.name == n);

        let frame = if has("FeignClient") {
            Frame::Feign
        } else if has("Path") {
            Frame::JaxRs
        } else {
            Frame::Spring
        };

        let controller = has("RestController")
            || has("Controller")
            || has("RequestMapping")
            || has("FeignClient")
            || has("Path");

        let mut prefix = Vec::new();
        let mut service = None;
        for ann in &anns {
            match ann.name.as_str() {
                "RequestMapping" | "Path" => {
                    let paths = ann.paths(&self.consts, &mut *self.resolve);
                    if !paths.is_empty() {
                        prefix = paths;
                    }
                }
                "FeignClient" => {
                    // `value`/`name` and a positional argument are aliases for
                    // the service name, not a route prefix; only `path` is one.
                    let path = feign_path(ann, &self.consts, &mut *self.resolve);
                    if !path.is_empty() {
                        prefix = path;
                    }
                    service = feign_service(ann, &self.consts, &mut *self.resolve);
                }
                _ => {}
            }
        }
        if prefix.is_empty() {
            prefix.push(String::new());
        }

        self.stack.push(TypeCtx { name, prefix, frame, service, controller, depth: self.depth });
    }

    fn method(&mut self, name: String, line: u32, col: u32) {
        let anns: Vec<Ann> = self.pending.drain(..).collect();
        self.i += 1; // past the method name; '(' is handled by the main loop

        let Some(ctx) = self.stack.last() else { return };
        if !ctx.controller {
            return;
        }

        let mut verbs: Vec<String> = Vec::new();
        let mut paths: Vec<String> = Vec::new();

        for ann in &anns {
            let name = ann.name.as_str();
            match name {
                "GetMapping" => {
                    verbs.push("GET".into());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "PostMapping" => {
                    verbs.push("POST".into());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "PutMapping" => {
                    verbs.push("PUT".into());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "DeleteMapping" => {
                    verbs.push("DELETE".into());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "PatchMapping" => {
                    verbs.push("PATCH".into());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "RequestMapping" => {
                    verbs.extend(ann.verbs());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                "Path" => {
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                verb if is_http_verb(verb) => {
                    verbs.push(verb.to_string());
                    paths.extend(ann.paths(&self.consts, &mut *self.resolve));
                }
                _ => {}
            }
        }

        if verbs.is_empty() {
            verbs.push("ANY".into());
        }
        if paths.is_empty() {
            paths.push(String::new());
        }
        verbs.dedup();
        paths.sort();
        paths.dedup();

        let mut emitted = 0usize;
        for verb in &verbs {
            for class_path in &ctx.prefix {
                for path in &paths {
                    if emitted >= MAX_ROUTES_PER_FILE {
                        return;
                    }
                    let full = join_path(class_path, path);
                    if self.out.iter().rev().take(emitted).any(|r| {
                        r.method == *verb
                            && r.path == full
                            && r.class_name == ctx.name
                            && r.handler == name
                    }) {
                        continue;
                    }
                    self.out.push(Route {
                        method: verb.clone(),
                        path: full,
                        class_name: ctx.name.clone(),
                        handler: name.clone(),
                        line,
                        column: col,
                        frame: ctx.frame,
                        service: ctx.service.clone(),
                    });
                    emitted += 1;
                }
            }
        }
    }
}

/// The route prefix of `@FeignClient(path = "…")`. Feign's `value` and `name`
/// are aliases for the service name, and a positional argument is `value`, so
/// neither supplies a prefix.
fn feign_path(
    ann: &Ann,
    consts: &HashMap<String, String>,
    resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
) -> Vec<String> {
    let Some(args) = &ann.args else { return Vec::new() };
    let mut out = Vec::new();
    for (key, tokens) in split_attrs(args) {
        if key.as_deref() == Some("path") {
            out.extend(path_values(&tokens, consts, resolve));
        }
    }
    out
}

fn feign_service(
    ann: &Ann,
    consts: &HashMap<String, String>,
    resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
    let Some(args) = &ann.args else { return None };
    for want in ["name", "value"] {
        for (key, tokens) in split_attrs(args) {
            if key.as_deref() != Some(want) {
                continue;
            }
            let value = eval_expr(&tokens, consts, resolve)
                .or_else(|| strings_of(&tokens).into_iter().next());
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                return Some(value);
            }
        }
    }
    positional(args)
        .and_then(|tokens| {
            eval_expr(&tokens, consts, resolve)
                .or_else(|| strings_of(&tokens).into_iter().next())
        })
        .filter(|v| !v.is_empty())
}

/// The paths of a `value`/`path` expression: a single value, an array, or a
/// concatenation of string literals and same-file constants.
fn path_values(
    tokens: &[Token],
    consts: &HashMap<String, String>,
    resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
) -> Vec<String> {
    let inner = strip_braces(tokens);
    let items = split_top(inner, ',');
    let mut out = Vec::new();
    for item in items {
        if item.is_empty() {
            continue;
        }
        match eval_expr(&item, consts, resolve) {
            Some(value) => out.push(value),
            None => out.extend(strings_of(&item)),
        }
    }
    if out.is_empty() {
        out.extend(strings_of(tokens));
    }
    out
}

fn strip_braces(tokens: &[Token]) -> &[Token] {
    if tokens.len() >= 2
        && matches!(tokens[0].kind, Kind::Punct('{'))
        && matches!(tokens[tokens.len() - 1].kind, Kind::Punct('}'))
    {
        &tokens[1..tokens.len() - 1]
    } else {
        tokens
    }
}

/// Splits on `separator` at nesting depth zero.
fn split_top(tokens: &[Token], separator: char) -> Vec<Vec<Token>> {
    let mut parts = Vec::new();
    let mut current = Vec::new();
    let mut depth = 0i32;
    for token in tokens {
        match &token.kind {
            Kind::Punct('(') | Kind::Punct('[') | Kind::Punct('{') => depth += 1,
            Kind::Punct(')') | Kind::Punct(']') | Kind::Punct('}') => depth -= 1,
            Kind::Punct(c) if *c == separator && depth <= 0 => {
                parts.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(token.clone());
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// Evaluates `"a" + PREFIX + "/b"`: string literals and same-file constants.
fn eval_expr(
    tokens: &[Token],
    consts: &HashMap<String, String>,
    resolve: &mut dyn FnMut(&str, &str) -> Option<String>,
) -> Option<String> {
    let mut out = String::new();
    for part in split_top(tokens, '+') {
        match part.as_slice() {
            [Token { kind: Kind::Str(value), .. }] => out.push_str(value),
            [Token { kind: Kind::Ident(name), .. }] => out.push_str(consts.get(name)?),
            [Token { kind: Kind::Ident(class), .. }, Token { kind: Kind::Punct('.'), .. }, Token { kind: Kind::Ident(last), .. }] => {
                match consts.get(last) {
                    Some(value) => out.push_str(value),
                    None => out.push_str(&resolve(class, last)?),
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

fn is_type_keyword(word: &str) -> bool {
    matches!(word, "class" | "interface" | "enum" | "record" | "object")
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "new"
            | "synchronized"
            | "try"
            | "do"
            | "else"
            | "assert"
            | "throw"
            | "super"
            | "this"
            | "case"
    )
}

/// `/api` + `/users/{id}` → `/api/users/{id}`; empty parts collapse.
pub fn join_path(class_path: &str, method_path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for part in [class_path, method_path] {
        for segment in part.split('/') {
            if !segment.is_empty() {
                segments.push(segment);
            }
        }
    }
    if segments.is_empty() {
        "/".into()
    } else {
        format!("/{}", segments.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routes(src: &str) -> Vec<(String, String, String, String)> {
        parse_file(src)
            .into_iter()
            .map(|r| (r.method, r.path, r.class_name, r.handler))
            .collect()
    }

    fn detailed(src: &str) -> Vec<Route> {
        parse_file(src)
    }

    #[test]
    fn spring_class_and_method_mappings() {
        let src = r#"
@RestController
@RequestMapping("/api/users")
public class UserController {
    @GetMapping
    public List<User> list() { return null; }

    @GetMapping("/{id}")
    public User one(@PathVariable Long id) { return null; }

    @PostMapping(path = "/create")
    public void create(@RequestBody User body) {}
}
"#;
        assert_eq!(
            routes(src),
            vec![
                ("GET".into(), "/api/users".into(), "UserController".into(), "list".into()),
                ("GET".into(), "/api/users/{id}".into(), "UserController".into(), "one".into()),
                ("POST".into(), "/api/users/create".into(), "UserController".into(), "create".into()),
            ]
        );
    }

    #[test]
    fn request_mapping_methods_and_multiple_paths() {
        let src = r#"
@Controller
@RequestMapping(value = {"/a", "/b"})
class C {
    @RequestMapping(value = {"/x", "/y"}, method = {RequestMethod.GET, RequestMethod.POST})
    public String both() { return ""; }

    @RequestMapping("/any")
    public String any() { return ""; }
}
"#;
        let got = routes(src);
        assert!(got.contains(&("GET".into(), "/a/x".into(), "C".into(), "both".into())));
        assert!(got.contains(&("POST".into(), "/b/y".into(), "C".into(), "both".into())));
        assert!(got.contains(&("ANY".into(), "/a/any".into(), "C".into(), "any".into())));
        assert_eq!(got.len(), 2 * 2 * 2 + 2);
    }

    #[test]
    fn feign_client() {
        let src = r#"
@FeignClient(name = "user-service", path = "/inner")
public interface UserClient {
    @GetMapping("/users/{id}")
    User get(@PathVariable("id") Long id);
}
"#;
        let got = detailed(src);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].path, "/inner/users/{id}");
        assert_eq!(got[0].frame, Frame::Feign);
        assert_eq!(got[0].service.as_deref(), Some("user-service"));
        assert_eq!(got[0].handler, "get");
    }

    #[test]
    fn feign_service_name_is_not_a_path_prefix() {
        let positional = r#"
@FeignClient("inventory")
public interface InventoryClient {
    @GetMapping("/items")
    String items();
}
"#;
        let got = detailed(positional);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].path, "/items");
        assert_eq!(got[0].service.as_deref(), Some("inventory"));

        let aliased = r#"
@FeignClient(value = "inventory", path = "/v1")
public interface InventoryClient {
    @GetMapping("/items")
    String items();
}
"#;
        let got = detailed(aliased);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].path, "/v1/items");
        assert_eq!(got[0].service.as_deref(), Some("inventory"));

        // `name` is the control that already worked; `value` must behave the
        // same way, not add a second prefix.
        let named = r#"
@FeignClient(name = "inventory", path = "/v1")
public interface InventoryClient {
    @GetMapping("/items")
    String items();
}
"#;
        let got = detailed(named);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].path, "/v1/items");
    }

    #[test]
    fn jaxrs() {
        let src = r#"
@Path("/rest")
public class Res {
    @GET
    @Path("/items/{id}")
    public Item item(@PathParam("id") String id) { return null; }
}
"#;
        let got = detailed(src);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].method, "GET");
        assert_eq!(got[0].path, "/rest/items/{id}");
        assert_eq!(got[0].frame, Frame::JaxRs);
    }

    #[test]
    fn kotlin_controller() {
        let src = r#"
@RestController
@RequestMapping("/kotlin")
class KController {
    @GetMapping("/ping")
    fun ping(): String = "pong"

    @PostMapping(value = ["/multi", "/many"])
    fun multi() {}
}
"#;
        let got = routes(src);
        assert!(got.contains(&("GET".into(), "/kotlin/ping".into(), "KController".into(), "ping".into())));
        assert!(got.contains(&("POST".into(), "/kotlin/multi".into(), "KController".into(), "multi".into())));
        assert!(got.contains(&("POST".into(), "/kotlin/many".into(), "KController".into(), "multi".into())));
    }

    #[test]
    fn comments_and_strings_are_ignored() {
        let src = r#"
// @GetMapping("/ghost")
/* @PostMapping("/ghost2") */
@RestController
class C {
    String s = "@DeleteMapping(\"/ghost3\")";
    @GetMapping("/real")
    public void real() {}
}
"#;
        assert_eq!(routes(src), vec![("GET".into(), "/real".into(), "C".into(), "real".into())]);
    }

    #[test]
    fn plain_classes_contribute_nothing() {
        let src = r#"
class Service {
    @RequestMapping("/not-a-controller")
    public void run() {}
}
"#;
        assert!(routes(src).is_empty());
    }

    #[test]
    fn method_position_is_the_method_name() {
        let src = "@RestController\nclass C {\n    @GetMapping(\"/x\")\n    public void thing() {}\n}\n";
        let got = detailed(src);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].line, 3);
        assert_eq!(got[0].column, 16);
    }

    #[test]
    fn nested_and_annotated_arguments() {
        let src = r#"
@RestController
@RequestMapping("/outer")
class Outer {
    @GetMapping("/a")
    public void a() {}

    @RestController
    @RequestMapping("/inner")
    static class Inner {
        @GetMapping("/b")
        public void b() {}
    }

    @GetMapping("/c")
    public void c() {}
}
"#;
        let got = routes(src);
        assert!(got.contains(&("GET".into(), "/outer/a".into(), "Outer".into(), "a".into())));
        // A nested controller is a controller of its own: Spring does not
        // compose the outer class's mapping into its paths.
        assert!(got.contains(&("GET".into(), "/inner/b".into(), "Inner".into(), "b".into())));
        assert!(got.contains(&("GET".into(), "/outer/c".into(), "Outer".into(), "c".into())));
    }

    #[test]
    fn same_file_constants_are_resolved() {
        let src = r#"
@FeignClient(name = "svc")
public interface ISampleService {
    String PREFIX = "sampleInfo";

    @GetMapping(PREFIX + "/queryById")
    Object queryById(String id);

    @PostMapping(value = {PREFIX + "/add", PREFIX + "/save"})
    void add();
}
"#;
        let got = routes(src);
        assert!(got.contains(&("GET".into(), "/sampleInfo/queryById".into(), "ISampleService".into(), "queryById".into())));
        assert!(got.contains(&("POST".into(), "/sampleInfo/add".into(), "ISampleService".into(), "add".into())));
        assert!(got.contains(&("POST".into(), "/sampleInfo/save".into(), "ISampleService".into(), "add".into())));
    }

    #[test]
    fn class_prefix_constant_defined_later() {
        let src = r#"
@RestController
@RequestMapping(BASE)
class C {
    static final String BASE = "/api";
    @GetMapping("/x")
    public void x() {}
}
"#;
        assert_eq!(routes(src), vec![("GET".into(), "/api/x".into(), "C".into(), "x".into())]);
    }

    #[test]
    fn qualified_constants_resolve_through_the_lookup() {
        let src = r#"
@RestController
@RequestMapping(ApiPaths.BASE)
class C {
    @GetMapping(ApiPaths.ITEMS + "/{id}")
    public void one() {}
}
"#;
        let mut resolve = |class: &str, name: &str| -> Option<String> {
            match (class, name) {
                ("ApiPaths", "BASE") => Some("/api".into()),
                ("ApiPaths", "ITEMS") => Some("/items".into()),
                _ => None,
            }
        };
        let routes = parse_file_with(src, &mut resolve);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].path, "/api/items/{id}");
    }

    #[test]
    fn join_path_collapses_slashes() {
        assert_eq!(join_path("", "/a"), "/a");
        assert_eq!(join_path("/a/", "/b/"), "/a/b");
        assert_eq!(join_path("/", ""), "/");
        assert_eq!(join_path("", ""), "/");
    }
}
