use crate::{
    candidate::digest,
    output::{destination_key, require_absent, write_new},
    source_intake::read_regular,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

const FORMAT: &str = "caac-code-contract-v1";
const ACCEPTED_LIMIT: usize = 64 * 1024 * 1024;
const NOT_USED: &str = "No contract uses this definition now.";
const LIMITS: [&str; 2] = [
    "CAAC did not prove that the function bodies obey the contract.",
    "Blood checks requires and ensures at run time. An incorrect body can pass for some inputs.",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    language: String,
    tool: String,
    files: Vec<LockedFile>,
    definitions: Vec<Definition>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LockedFile {
    name: String,
    sha256: String,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Lock {
    Signature,
    Definition,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    name: String,
    kind: String,
    lock: Lock,
    signature: String,
    attributes: Vec<String>,
    hash: Option<String>,
    text: Option<String>,
    used_by: Option<String>,
}

struct Package {
    contract: Contract,
    unlocked: BTreeMap<String, Definition>,
    without_contract: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Acceptance {
    status: String,
    owner: String,
    contract_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: String,
    contract_sha256: String,
    acceptance: Acceptance,
    contract: Contract,
}

#[derive(Serialize)]
struct Change {
    code: &'static str,
    name: String,
    old: Option<String>,
    new: Option<String>,
    reason: String,
}

#[derive(Serialize)]
pub struct Recorded {
    status: &'static str,
    experimental: bool,
    contract_sha256: String,
    definitions: usize,
    public_functions_without_contract: Vec<String>,
    limits: [&'static str; 2],
}

#[derive(Serialize)]
pub struct Report {
    status: &'static str,
    experimental: bool,
    accepted_contract_sha256: String,
    changes: Vec<Change>,
    public_functions_without_contract: Vec<String>,
    limits: [&'static str; 2],
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        i32::from(!self.changes.is_empty())
    }
}

impl Contract {
    fn sha256(&self) -> Result<String, String> {
        serde_json::to_vec(self)
            .map(|bytes| digest(&bytes))
            .map_err(|error| error.to_string())
    }

    fn definitions(&self) -> Result<BTreeMap<&str, &Definition>, String> {
        unique(&self.definitions, |definition| &definition.name)
    }

    fn files(&self) -> Result<BTreeMap<&str, &LockedFile>, String> {
        unique(&self.files, |file| &file.name)
    }
}

impl Definition {
    fn differs(&self, other: &Self) -> Result<bool, String> {
        Ok(self.kind != other.kind
            || self.lock != other.lock
            || self.hash != other.hash
            || self.attributes != other.attributes
            || !blood::same_signature(&self.signature, &other.signature)?)
    }

    fn describe(&self) -> String {
        self.text.clone().unwrap_or_else(|| {
            self.attributes
                .iter()
                .chain([&self.signature])
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
}

fn unique<'a, T>(
    items: &'a [T],
    name: impl Fn(&'a T) -> &'a String,
) -> Result<BTreeMap<&'a str, &'a T>, String> {
    let mut map = BTreeMap::new();
    for item in items {
        if map.insert(name(item).as_str(), item).is_some() {
            return Err(format!("The contract repeats the name {}", name(item)));
        }
    }
    Ok(map)
}

fn users(name: &str, definitions: &BTreeMap<&str, &Definition>) -> Option<String> {
    let mut chain: Vec<&str> = Vec::new();
    let mut current = name;
    while let Some(user) = definitions
        .get(current)
        .and_then(|definition| definition.used_by.as_deref())
    {
        if chain.contains(&user) {
            break;
        }
        chain.push(user);
        current = user;
    }
    (!chain.is_empty()).then(|| {
        format!(
            "The contract uses this definition through {}.",
            chain.join(", then ")
        )
    })
}

fn change(
    code: &'static str,
    name: &str,
    old: Option<String>,
    new: Option<String>,
    reason: impl Into<String>,
) -> Change {
    Change {
        code,
        name: name.into(),
        old,
        new,
        reason: reason.into(),
    }
}

fn compare_files(accepted: &Contract, current: &Contract) -> Result<Vec<Change>, String> {
    let (old, new) = (accepted.files()?, current.files()?);
    let mut changes = Vec::new();
    for (name, file) in &old {
        let text = Some(file.text.clone());
        match new.get(name) {
            None => changes.push(change(
                "contract-removed",
                name,
                text,
                None,
                "The file is not in the package.",
            )),
            Some(other) if other.sha256 != file.sha256 => changes.push(change(
                "contract-changed",
                name,
                text,
                Some(other.text.clone()),
                "The bytes of the file changed.",
            )),
            Some(_) => {}
        }
    }
    for (name, file) in new {
        if !old.contains_key(name) {
            changes.push(change(
                "contract-added",
                name,
                None,
                Some(file.text.clone()),
                "The accepted contract does not contain this file.",
            ));
        }
    }
    Ok(changes)
}

fn compare_definitions(accepted: &Contract, package: &Package) -> Result<Vec<Change>, String> {
    let (old, new) = (accepted.definitions()?, package.contract.definitions()?);
    let mut changes = Vec::new();
    for (name, definition) in &old {
        let before = Some(definition.describe());
        if let Some(other) = new.get(name) {
            if !definition.differs(other)? {
                continue;
            }
            let reason = if definition.attributes != other.attributes {
                Some("The attributes of the function changed.".into())
            } else if definition.used_by.is_some() && other.used_by.is_none() {
                Some(NOT_USED.into())
            } else {
                users(name, &old).or_else(|| users(name, &new))
            };
            changes.push(change(
                "contract-changed",
                name,
                before,
                Some(other.describe()),
                reason.unwrap_or_else(|| "The definition changed.".into()),
            ));
        } else if let Some(other) = package.unlocked.get(*name) {
            changes.push(change(
                "contract-changed",
                name,
                before,
                Some(other.describe()),
                if definition.used_by.is_some() {
                    NOT_USED
                } else {
                    "The definition is not public now."
                },
            ));
        } else {
            changes.push(change(
                "contract-removed",
                name,
                before,
                None,
                users(name, &old).unwrap_or_else(|| "The definition is not in the package.".into()),
            ));
        }
    }
    for (name, definition) in &new {
        if !old.contains_key(name) {
            changes.push(change(
                "contract-added",
                name,
                None,
                Some(definition.describe()),
                users(name, &new).unwrap_or_else(|| {
                    "The accepted contract does not contain this definition.".into()
                }),
            ));
        }
    }
    Ok(changes)
}

fn compare_acceptance(record: &Record) -> Result<Vec<Change>, String> {
    let acceptance = &record.acceptance;
    let actual = record.contract.sha256()?;
    let mut changes = Vec::new();
    if acceptance.status != "accepted" || acceptance.owner.trim().is_empty() {
        changes.push(change(
            "acceptance-pending",
            "acceptance",
            Some(acceptance.status.clone()),
            None,
            "The owner must set the status to accepted and give a name.",
        ));
    } else if acceptance.contract_sha256 != actual {
        changes.push(change(
            "acceptance-mismatch",
            "acceptance.contract_sha256",
            Some(acceptance.contract_sha256.clone()),
            Some(actual.clone()),
            "The owner did not accept the contract that is in the file.",
        ));
    }
    if record.contract_sha256 != actual {
        changes.push(change(
            "acceptance-mismatch",
            "contract_sha256",
            Some(record.contract_sha256.clone()),
            Some(actual),
            "The contract in the file changed after CAAC recorded it.",
        ));
    }
    Ok(changes)
}

fn checkout(directory: &Path) -> Result<(PathBuf, PathBuf), String> {
    let directory = directory
        .canonicalize()
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    if !directory.is_dir() {
        return Err(format!(
            "Select a package directory: {}",
            directory.display()
        ));
    }
    let root = directory
        .ancestors()
        .filter(|path| path.join(".git").symlink_metadata().is_ok())
        .last()
        .unwrap_or(&directory)
        .to_path_buf();
    Ok((directory, root))
}

fn require_outside(path: &Path, root: &Path) -> Result<(), String> {
    let refuse = || {
        Err(format!(
            "Keep the accepted contract outside the checkout: {}",
            path.display()
        ))
    };
    let absolute = std::path::absolute(path).map_err(|error| error.to_string())?;
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        if component == Component::ParentDir {
            resolved.pop();
            continue;
        }
        resolved.push(component);
        if resolved.is_symlink() {
            if resolved.starts_with(root) {
                return refuse();
            }
            resolved = resolved.canonicalize().map_err(|error| error.to_string())?;
        }
    }
    if resolved.starts_with(root) || destination_key(path)?.starts_with(root) {
        return refuse();
    }
    Ok(())
}

pub fn record(directory: &Path, out: &Path) -> Result<Recorded, String> {
    let (directory, root) = checkout(directory)?;
    require_outside(out, &root)?;
    require_absent(out)?;
    let package = blood::read(&directory, &root)?;
    let contract_sha256 = package.contract.sha256()?;
    let recorded = Recorded {
        status: "recorded",
        experimental: true,
        contract_sha256: contract_sha256.clone(),
        definitions: package.contract.definitions.len(),
        public_functions_without_contract: package.without_contract,
        limits: LIMITS,
    };
    let record = Record {
        format: FORMAT.into(),
        contract_sha256,
        acceptance: Acceptance {
            status: "pending".into(),
            owner: String::new(),
            contract_sha256: String::new(),
        },
        contract: package.contract,
    };
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    if bytes.len() > ACCEPTED_LIMIT {
        return Err("The contract is larger than the file limit.".into());
    }
    write_new(out, &bytes)?;
    Ok(recorded)
}

pub fn check(directory: &Path, accepted: &Path) -> Result<Report, String> {
    let (directory, root) = checkout(directory)?;
    require_outside(accepted, &root)?;
    let bytes = read_regular(accepted, ACCEPTED_LIMIT)
        .map_err(|error| format!("{}: {error}", accepted.display()))?;
    let record: Record = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid code contract file: {error}"))?;
    if record.format != FORMAT {
        return Err(format!("Use the code contract format {FORMAT}"));
    }
    let package = blood::read(&directory, &root)?;
    if record.contract.language != package.contract.language {
        return Err(format!(
            "The accepted contract is for {}, not {}",
            record.contract.language, package.contract.language
        ));
    }
    let mut changes = compare_acceptance(&record)?;
    if record.contract.tool != package.contract.tool {
        changes.push(change(
            "tool-changed",
            "tool",
            Some(record.contract.tool.clone()),
            Some(package.contract.tool.clone()),
            "A different tool version can give a different contract for the same code.",
        ));
    }
    changes.extend(compare_files(&record.contract, &package.contract)?);
    changes.extend(compare_definitions(&record.contract, &package)?);
    Ok(Report {
        status: if changes.is_empty() {
            "passed"
        } else {
            "blocked"
        },
        experimental: true,
        accepted_contract_sha256: record.acceptance.contract_sha256,
        changes,
        public_functions_without_contract: package.without_contract,
        limits: LIMITS,
    })
}

mod blood {
    use super::{Contract, Definition, Lock, LockedFile, Package};
    use crate::{
        acceptance_gate::valid_sha256,
        candidate::digest,
        output::{destination_key, private_tempdir},
        source_intake::read_regular,
    };
    use serde::{Deserialize, de::DeserializeOwned};
    use std::{
        collections::{BTreeMap, BTreeSet, VecDeque},
        env, fs,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const MANIFEST: &str = "package.blood";
    const LOCKFILE: &str = "package.lock";
    const WORKSPACE: &str = "workspace.blood";
    const FILE_LIMIT: usize = 8 * 1024 * 1024;
    const TOTAL_LIMIT: usize = 128 * 1024 * 1024;
    const COUNT_LIMIT: usize = 20_000;
    const OUTPUT_LIMIT: u64 = 64 * 1024 * 1024;
    const TIME_LIMIT: Duration = Duration::from_secs(300);
    const SHOW_BATCH: usize = 200;
    const OPERATORS: [&str; 27] = [
        "..=", "<<=", ">>=", "=>", "->", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "??",
        "..", "+=", "-=", "*=", "/=", "%=", "|=", "&=", "^=", "${", "$$", "::", "//",
    ];

    const INTERPOLATOR_CALLS: [&str; 4] = ["begin", "lit", "val", "finish"];

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Kind {
        Word,
        Text,
        Symbol,
        Comment,
    }

    #[derive(Clone, Copy, Debug)]
    struct Token<'a> {
        kind: Kind,
        text: &'a str,
        spaced: bool,
    }

    impl Token<'_> {
        fn is_word(&self, word: &str) -> bool {
            self.kind == Kind::Word && self.text == word
        }

        fn is_symbol(&self, symbol: &str) -> bool {
            self.kind == Kind::Symbol && self.text == symbol
        }

        fn ends_operand(&self) -> bool {
            matches!(self.kind, Kind::Word | Kind::Text) || matches!(self.text, ")" | "]" | "}")
        }
    }

    struct Lexer<'a> {
        source: &'a str,
        position: usize,
    }

    fn is_word_character(character: char) -> bool {
        character == '_' || character.is_alphanumeric()
    }

    fn quoted_end(source: &str, start: usize, interpolates: bool) -> Result<usize, String> {
        let unterminated = || "A Blood string does not end".to_string();
        let quote = if source[start..].starts_with("\"\"\"") {
            "\"\"\""
        } else {
            &source[start..start + 1]
        };
        let mut position = start + quote.len();
        loop {
            let rest = &source[position..];
            let next = rest.chars().next().ok_or_else(unterminated)?;
            if rest.starts_with(quote) {
                return Ok(position + quote.len());
            }
            if next == '\\' {
                let escaped = rest.chars().nth(1).ok_or_else(unterminated)?;
                position += 1 + escaped.len_utf8();
            } else if interpolates && rest.starts_with("$$") {
                position += 2;
            } else if interpolates && rest.starts_with("${") {
                position = interpolation_end(source, position + 2)?;
            } else {
                position += next.len_utf8();
            }
        }
    }

    fn interpolation_end(source: &str, start: usize) -> Result<usize, String> {
        let mut lexer = Lexer {
            source,
            position: start,
        };
        let mut depth = 1;
        while let Some(token) = lexer.next()? {
            if token.is_symbol("{") {
                depth += 1;
            } else if token.is_symbol("}") {
                depth -= 1;
                if depth == 0 {
                    return Ok(lexer.position);
                }
            }
        }
        Err("A Blood string does not end".into())
    }

    impl<'a> Lexer<'a> {
        fn next(&mut self) -> Result<Option<Token<'a>>, String> {
            let rest = &self.source[self.position..];
            let trimmed =
                rest.trim_start_matches(|character: char| character.is_ascii_whitespace());
            let start = self.position + rest.len() - trimmed.len();
            let Some(first) = trimmed.chars().next() else {
                self.position = self.source.len();
                return Ok(None);
            };
            let (kind, end) = if trimmed.starts_with("//") {
                (
                    Kind::Comment,
                    start + trimmed.find('\n').unwrap_or(trimmed.len()),
                )
            } else if first == '"' || first == '\'' {
                (Kind::Text, quoted_end(self.source, start, first == '"')?)
            } else if is_word_character(first) {
                let length = trimmed
                    .find(|character| !is_word_character(character))
                    .unwrap_or(trimmed.len());
                let (word, after) = trimmed.split_at(length);
                let hashes = after.len() - after.trim_start_matches('#').len();
                if matches!(word, "b" | "c") && after.starts_with('"') {
                    (Kind::Text, quoted_end(self.source, start + length, false)?)
                } else if word == "r" && after[hashes..].starts_with('"') {
                    let close = format!("\"{}", "#".repeat(hashes));
                    let body = start + length + hashes + 1;
                    let end = self.source[body..]
                        .find(&close)
                        .ok_or("A Blood string does not end")?;
                    (Kind::Text, body + end + close.len())
                } else {
                    (Kind::Word, start + length)
                }
            } else {
                let length = OPERATORS
                    .iter()
                    .find(|operator| trimmed.starts_with(**operator))
                    .map_or(first.len_utf8(), |operator| operator.len());
                (Kind::Symbol, start + length)
            };
            let spaced = start > self.position;
            self.position = end;
            Ok(Some(Token {
                kind,
                text: &self.source[start..end],
                spaced,
            }))
        }
    }

    fn tokens(source: &str) -> Result<Vec<Token<'_>>, String> {
        let mut lexer = Lexer {
            source,
            position: 0,
        };
        let mut tokens = Vec::new();
        while let Some(token) = lexer.next()? {
            tokens.push(token);
        }
        Ok(tokens)
    }

    fn canonical(signature: &str) -> Result<Vec<&str>, String> {
        let tokens = tokens(signature)?;
        let mut canonical = Vec::new();
        let mut braces = 0;
        for (index, token) in tokens.iter().enumerate() {
            if token.kind == Kind::Comment {
                return Err("Blood returned a comment in a signature".into());
            }
            let statement_can_start = braces > 0
                && token.spaced
                && index > 0
                && tokens[index - 1].ends_operand()
                && token.kind == Kind::Symbol;
            let joined_to_next = tokens.get(index + 1).is_some_and(|next| !next.spaced);
            let separates = match token.text {
                "(" | "[" => true,
                "-" | "|" | "||" | "&" | "&&" | "*" | "<" | "." | ".." => joined_to_next,
                _ => false,
            };
            if statement_can_start && separates {
                canonical.push(" ");
            }
            canonical.push(token.text);
            match token.text {
                "{" => braces += 1,
                "}" => braces -= 1,
                _ => {}
            }
        }
        Ok(canonical)
    }

    pub(super) fn same_signature(left: &str, right: &str) -> Result<bool, String> {
        Ok(left == right || canonical(left)? == canonical(right)?)
    }

    fn has_clause(signature: &str) -> Result<bool, String> {
        Ok(tokens(signature)?
            .iter()
            .any(|token| token.is_word("requires") || token.is_word("ensures")))
    }

    fn attributes(text: &str) -> Result<Vec<String>, String> {
        let mut lexer = Lexer {
            source: text,
            position: 0,
        };
        let mut attributes: Vec<String> = Vec::new();
        let mut previous = "";
        let mut depth = 0;
        let mut in_namespace = false;
        while let Some(token) = lexer.next()? {
            if token.kind == Kind::Comment {
                continue;
            }
            if in_namespace {
                in_namespace = !token.is_symbol(";");
                continue;
            }
            if attributes.is_empty() && token.is_word("namespace") {
                in_namespace = true;
                continue;
            }
            if depth == 0 && token.is_symbol("@") {
                attributes.push("@".into());
            } else if let Some(attribute) = attributes.last_mut().filter(|_| {
                depth > 0 || matches!(token.text, "(" | ".") || matches!(previous, "@" | ".")
            }) {
                if token.kind == Kind::Word && previous.ends_with(is_word_character) {
                    attribute.push(' ');
                }
                attribute.push_str(token.text);
                match token.text {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
            } else {
                return Ok(attributes);
            }
            previous = token.text;
        }
        Err("Blood returned a function without a declaration".into())
    }

    fn words(text: &str) -> impl Iterator<Item = &str> {
        text.split(|character| !is_word_character(character))
            .filter(|word| !word.is_empty())
    }

    fn names<'a>(tokens: &[Token<'a>]) -> BTreeSet<&'a str> {
        let mut names = BTreeSet::new();
        let mut follows_word = false;
        for token in tokens.iter().filter(|token| token.kind != Kind::Comment) {
            names.extend(words(token.text));
            if token.kind == Kind::Text
                && (token.text.contains("${") || (follows_word && !token.spaced))
            {
                names.extend(INTERPOLATOR_CALLS);
            }
            follows_word = token.kind == Kind::Word;
        }
        names
    }

    fn definition_names(text: &str) -> BTreeSet<&str> {
        tokens(text).map_or_else(
            |_| words(text).chain(INTERPOLATOR_CALLS).collect(),
            |tokens| names(&tokens),
        )
    }

    fn expression_names(signature: &str) -> Result<BTreeSet<&str>, String> {
        let tokens = tokens(signature)?;
        let expressions = tokens
            .iter()
            .position(|token| {
                token.is_word("requires")
                    || token.is_word("ensures")
                    || (token.kind == Kind::Symbol && token.text.contains('='))
            })
            .map_or(&[][..], |start| &tokens[start..]);
        let unlabelled = expressions
            .iter()
            .enumerate()
            .filter(|(index, token)| {
                token.kind != Kind::Word
                    || !expressions
                        .get(index + 1)
                        .is_some_and(|next| next.is_symbol(":"))
            })
            .map(|(_, token)| *token)
            .collect::<Vec<_>>();
        Ok(names(&unlabelled))
    }

    fn last_name(name: &str) -> &str {
        name.rsplit(|character| !is_word_character(character))
            .find(|word| !word.is_empty())
            .unwrap_or(name)
    }

    fn check_dependencies(manifest: &str, lock: Option<&str>) -> Result<(), String> {
        let mut has_dependency = false;
        for text in [Some(manifest), lock].into_iter().flatten() {
            let mut tokens = tokens(text)?;
            tokens.retain(|token| token.kind != Kind::Comment);
            for (index, token) in tokens.iter().enumerate() {
                let next = tokens.get(index + 1);
                if token.is_word("Path") {
                    return Err("The package has a local path dependency".into());
                }
                if token.is_word("url") && next.is_some_and(|next| next.is_symbol(":")) {
                    let remote = tokens.get(index + 2).is_some_and(|value| {
                        ["\"https://", "\"ssh://", "\"git@"]
                            .iter()
                            .any(|scheme| value.text.starts_with(scheme))
                    });
                    if !remote {
                        return Err("The package has a dependency without a remote URL".into());
                    }
                }
                if token.is_word("Dep") {
                    has_dependency = true;
                    if !has_source(&tokens[index + 1..]) {
                        return Err(
                            "The package has a workspace dependency or a dependency without a source"
                                .into(),
                        );
                    }
                }
            }
        }
        if has_dependency && lock.is_none() {
            return Err(format!(
                "The package has dependencies. Run blood pkg lock to create {LOCKFILE}"
            ));
        }
        Ok(())
    }

    fn has_source(tokens: &[Token<'_>]) -> bool {
        let mut depth = 0;
        for (index, token) in tokens.iter().enumerate() {
            match token.text {
                "{" | "[" | "(" => depth += 1,
                "}" | "]" | ")" => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return false;
            }
            if depth == 1
                && token.is_word("source")
                && tokens
                    .get(index + 1)
                    .is_some_and(|next| next.is_symbol(":"))
            {
                return true;
            }
        }
        false
    }

    struct Copied {
        files: BTreeSet<String>,
        bytes: usize,
    }

    fn copy_sources(
        source: &Path,
        destination: &Path,
        prefix: &str,
        copied: &mut Copied,
    ) -> Result<(), String> {
        let entries = fs::read_dir(source).map_err(|error| error.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            let name = entry.file_name();
            let is_source = Path::new(&name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("blood"))
                || (prefix.is_empty() && name == LOCKFILE);
            if kind.is_symlink() {
                if is_source || path.is_dir() {
                    return Err(format!(
                        "The package contains a symbolic link: {}",
                        path.display()
                    ));
                }
                continue;
            }
            if name == ".git" || !(kind.is_dir() || is_source) {
                continue;
            }
            let name = name
                .to_str()
                .ok_or_else(|| format!("Use a UTF-8 file name: {}", path.display()))?;
            let relative = format!("{prefix}{name}");
            let target = destination.join(name);
            if kind.is_dir() {
                copy_sources(&path, &target, &format!("{relative}/"), copied)?;
                continue;
            }
            let bytes = read_regular(&path, FILE_LIMIT)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            copied.bytes += bytes.len();
            copied.files.insert(relative);
            if copied.bytes > TOTAL_LIMIT || copied.files.len() > COUNT_LIMIT {
                return Err("The package is larger than the source limit".into());
            }
            fs::create_dir_all(destination).map_err(|error| error.to_string())?;
            fs::write(&target, bytes).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn find_program(root: &Path) -> Result<PathBuf, String> {
        let path = env::var_os("PATH").unwrap_or_default();
        let program = env::split_paths(&path)
            .map(|directory| directory.join("blood"))
            .find(|program| program.is_file())
            .ok_or("Install Blood and add it to PATH")?;
        let program = std::path::absolute(program).map_err(|error| error.to_string())?;
        let resolved = program.canonicalize().map_err(|error| error.to_string())?;
        if destination_key(&program)?.starts_with(root) || resolved.starts_with(root) {
            return Err(format!(
                "Use a blood command from outside the checkout: {}",
                program.display()
            ));
        }
        Ok(program)
    }

    fn excerpt(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes)
            .chars()
            .map(|character| {
                if character.is_control() && character != '\n' {
                    ' '
                } else {
                    character
                }
            })
            .take(1200)
            .collect::<String>()
            .trim()
            .to_owned()
    }

    struct Output {
        success: bool,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    }

    fn run_limited(
        command: &mut Command,
        logs: &Path,
        size: u64,
        deadline: Instant,
    ) -> Result<Output, String> {
        let paths = [logs.join("stdout"), logs.join("stderr")];
        let create = |path: &PathBuf| fs::File::create(path).map_err(|error| error.to_string());
        let mut child = command
            .stdin(Stdio::null())
            .stdout(create(&paths[0])?)
            .stderr(create(&paths[1])?)
            .spawn()
            .map_err(|error| format!("Cannot run blood: {error}"))?;
        let within_size = || {
            paths
                .iter()
                .all(|path| fs::metadata(path).is_ok_and(|metadata| metadata.len() <= size))
        };
        let status = loop {
            let status = child.try_wait().map_err(|error| error.to_string())?;
            let failure = if !within_size() {
                Some("Blood wrote more output than the limit")
            } else if status.is_none() && Instant::now() >= deadline {
                Some("Blood used more time than the limit")
            } else {
                None
            };
            if let Some(failure) = failure {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failure.into());
            }
            if let Some(status) = status {
                break status;
            }
            thread::sleep(Duration::from_millis(5));
        };
        let [stdout, stderr] = paths.map(|path| fs::read(path).map_err(|error| error.to_string()));
        Ok(Output {
            success: status.success(),
            stdout: stdout?,
            stderr: stderr?,
        })
    }

    struct Tool {
        program: PathBuf,
        base: PathBuf,
        deadline: Instant,
        _temporary: tempfile::TempDir,
    }

    impl Tool {
        fn new(root: &Path) -> Result<Self, String> {
            let program = find_program(root)?;
            let temporary = private_tempdir("caac-code-").map_err(|error| error.to_string())?;
            let base = temporary
                .path()
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if base.starts_with(root) {
                return Err("Set the temporary directory outside the checkout".into());
            }
            for name in ["source", "home", "temp", "logs"] {
                fs::create_dir(base.join(name)).map_err(|error| error.to_string())?;
            }
            Ok(Self {
                program,
                base,
                deadline: Instant::now() + TIME_LIMIT,
                _temporary: temporary,
            })
        }

        fn source(&self) -> PathBuf {
            self.base.join("source")
        }

        fn run(&self, arguments: &[&str]) -> Result<Output, String> {
            let mut command = Command::new(&self.program);
            command
                .args(arguments)
                .current_dir(self.source())
                .env_clear()
                .envs(env::var_os("PATH").map(|path| ("PATH", path)))
                .env("HOME", self.base.join("home"))
                .env("TMPDIR", self.base.join("temp"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("BLOOD_TOOLCHAIN_AUTO", "0");
            run_limited(
                &mut command,
                &self.base.join("logs"),
                OUTPUT_LIMIT,
                self.deadline,
            )
        }

        fn version(&self) -> Result<String, String> {
            let output = self.run(&["-V"])?;
            let version = String::from_utf8(output.stdout)
                .map_err(|_| "Blood returned an invalid version")?
                .trim()
                .to_owned();
            if !output.success || !version.starts_with("blood ") || version.lines().count() != 1 {
                return Err(format!(
                    "Blood did not give its version: {}",
                    excerpt(&output.stderr)
                ));
            }
            Ok(version)
        }

        fn json<T: DeserializeOwned>(&self, arguments: &[&str]) -> Result<T, String> {
            let command = arguments
                .iter()
                .take(2)
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            let arguments = std::iter::once("--json")
                .chain(arguments.iter().copied())
                .collect::<Vec<_>>();
            let output = self.run(&arguments)?;
            if !output.success {
                let details = if output.stdout.is_empty() {
                    &output.stderr
                } else {
                    &output.stdout
                };
                return Err(format!("blood {command} failed: {}", excerpt(details)));
            }
            serde_json::from_slice(&output.stdout)
                .map_err(|error| format!("blood {command} returned unexpected JSON: {error}"))
        }
    }

    #[derive(Deserialize)]
    struct Checked {
        ok: bool,
    }

    #[derive(Deserialize)]
    struct Outline {
        outline: Vec<Outlined>,
        skipped: u64,
    }

    #[derive(Deserialize)]
    struct Outlined {
        name: String,
        kind: String,
        file: String,
        visibility: String,
    }

    #[derive(Deserialize)]
    struct Mapped {
        name: String,
        kind: String,
        file: String,
        sig: String,
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Shown {
        Many { ok: bool, items: Vec<Source> },
        One(Source),
    }

    #[derive(Deserialize)]
    struct Source {
        name: String,
        hash: String,
        text: String,
    }

    struct Found {
        kind: String,
        signature: String,
        hash: String,
        text: String,
        visibility: Option<String>,
    }

    fn is_test_file(file: &str) -> bool {
        let name = file.rsplit('/').next().unwrap_or(file);
        name == "tests.blood" || name.ends_with("_tests.blood") || name.ends_with("_spec.blood")
    }

    fn read_definitions(
        tool: &Tool,
        files: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, Found>, String> {
        let outline: Outline = tool.json(&["map", "--outline"])?;
        if outline.skipped != 0 {
            return Err(format!("Blood skipped {} definitions", outline.skipped));
        }
        let home = tool.base.join("home");
        let is_ours = |name: &str, file: &str| {
            if files.contains(file) {
                Ok(true)
            } else if file.starts_with("std/") || Path::new(file).starts_with(&home) {
                Ok(false)
            } else {
                Err(format!("Blood found {name} in an unknown file: {file}"))
            }
        };
        let mut outlined = BTreeMap::new();
        for item in outline.outline {
            if is_ours(&item.name, &item.file)?
                && let Some(repeated) = outlined.insert(item.name.clone(), item)
            {
                return Err(format!("Blood repeated the name {}", repeated.name));
            }
        }
        let mut mapped = BTreeMap::new();
        for item in tool.json::<Vec<Mapped>>(&["map", "--all", "--in", "."])? {
            if is_ours(&item.name, &item.file)?
                && item.kind != "test"
                && let Some(repeated) = mapped.insert(item.name.clone(), item)
            {
                return Err(format!("Blood repeated the name {}", repeated.name));
            }
        }
        for (name, item) in &outlined {
            if !mapped
                .get(name)
                .is_some_and(|other| other.kind == item.kind && other.file == item.file)
            {
                return Err(format!("The two Blood lists do not agree about {name}"));
            }
            if !matches!(item.visibility.as_str(), "pub" | "priv") {
                return Err(format!("Blood gave an unknown visibility for {name}"));
            }
        }
        if let Some((name, _)) = mapped
            .iter()
            .find(|(name, item)| !outlined.contains_key(*name) && !is_test_file(&item.file))
        {
            return Err(format!("The two Blood lists do not agree about {name}"));
        }

        let mut sources = BTreeMap::new();
        let names = mapped.keys().map(String::as_str).collect::<Vec<_>>();
        for batch in names.chunks(SHOW_BATCH) {
            let arguments = std::iter::once("show")
                .chain(batch.iter().copied())
                .collect::<Vec<_>>();
            let items = match tool.json(&arguments)? {
                Shown::Many { ok: true, items } => items,
                Shown::Many { .. } => return Err("Blood did not show each definition".into()),
                Shown::One(item) => vec![item],
            };
            for item in items {
                if !valid_sha256(&item.hash) || item.text.trim().is_empty() {
                    return Err(format!("Blood did not give the content of {}", item.name));
                }
                sources.insert(item.name.clone(), item);
            }
        }
        mapped
            .into_iter()
            .map(|(name, item)| {
                let source = sources
                    .remove(&name)
                    .ok_or_else(|| format!("Blood did not show {name}"))?;
                let found = Found {
                    kind: item.kind,
                    signature: item.sig,
                    hash: source.hash,
                    text: source.text,
                    visibility: outlined.get(&name).map(|item| item.visibility.clone()),
                };
                Ok((name, found))
            })
            .collect()
    }

    fn locks(
        found: &BTreeMap<String, Found>,
    ) -> Result<BTreeMap<String, (Lock, Option<String>)>, String> {
        let mut by_last_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for name in found.keys() {
            by_last_name.entry(last_name(name)).or_default().push(name);
        }
        let mut locks = BTreeMap::new();
        let mut queue = VecDeque::new();
        for (name, definition) in found {
            if definition.kind != "fn" {
                if definition.visibility.is_some() || definition.kind == "impl" {
                    locks.insert(name.clone(), (Lock::Definition, None));
                    if definition.kind != "layer" {
                        queue.push_back((name.as_str(), definition_names(&definition.text), true));
                    }
                }
            } else if definition.visibility.as_deref() == Some("pub") {
                locks.insert(name.clone(), (Lock::Signature, None));
                queue.push_back((name, words(&definition.signature).collect(), false));
                let names = expression_names(&definition.signature)
                    .map_err(|error| format!("{name}: {error}"))?;
                queue.push_back((name, names, true));
            }
        }
        while let Some((user, names, follows_functions)) = queue.pop_front() {
            for name in names
                .into_iter()
                .filter_map(|name| by_last_name.get(name))
                .flatten()
            {
                let definition = &found[*name];
                if (definition.kind == "fn" && !follows_functions)
                    || locks
                        .get(*name)
                        .is_some_and(|(lock, _)| *lock == Lock::Definition)
                {
                    continue;
                }
                locks.insert(
                    (*name).to_owned(),
                    (Lock::Definition, Some(user.to_owned())),
                );
                if definition.kind != "layer" {
                    queue.push_back((name, definition_names(&definition.text), true));
                }
            }
        }
        Ok(locks)
    }

    fn locked_file(name: &str, bytes: Vec<u8>) -> Result<LockedFile, String> {
        Ok(LockedFile {
            name: name.into(),
            sha256: digest(&bytes),
            text: String::from_utf8(bytes).map_err(|_| format!("{name} must use UTF-8"))?,
        })
    }

    pub(super) fn read(directory: &Path, root: &Path) -> Result<Package, String> {
        if directory.join(WORKSPACE).symlink_metadata().is_ok() {
            return Err("Select one package, not a Blood workspace".into());
        }
        let tool = Tool::new(root)?;
        let source = tool.source();
        let mut copied = Copied {
            files: BTreeSet::new(),
            bytes: 0,
        };
        copy_sources(directory, &source, "", &mut copied)?;
        if !copied.files.contains(MANIFEST) {
            return Err(format!(
                "{} does not contain {MANIFEST}",
                directory.display()
            ));
        }
        let read_copy = |name: &str| fs::read(source.join(name)).map_err(|error| error.to_string());
        let mut files = vec![locked_file(MANIFEST, read_copy(MANIFEST)?)?];
        if copied.files.contains(LOCKFILE) {
            files.push(locked_file(LOCKFILE, read_copy(LOCKFILE)?)?);
        }
        let lock = files.get(1).map(|file| file.text.as_str());
        check_dependencies(&files[0].text, lock)?;

        let version = tool.version()?;
        let checked: Checked = tool.json(&["check"])?;
        if !checked.ok {
            return Err("blood check did not pass".into());
        }
        let found = read_definitions(&tool, &copied.files)?;
        let lock_after = match fs::read(source.join(LOCKFILE)) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.to_string()),
        };
        if lock_after.as_deref() != lock.map(str::as_bytes) {
            return Err(format!(
                "Blood changed {LOCKFILE}. Run blood pkg lock and examine the result"
            ));
        }

        let mut locks = locks(&found)?;
        let mut package = Package {
            contract: Contract {
                language: "blood".into(),
                tool: version,
                files,
                definitions: Vec::new(),
            },
            unlocked: BTreeMap::new(),
            without_contract: Vec::new(),
        };
        for (name, found) in found {
            let is_function = found.kind == "fn";
            if is_function
                && found.visibility.as_deref() == Some("pub")
                && !has_clause(&found.signature)?
            {
                package.without_contract.push(name.clone());
            }
            let locked = locks.remove(&name);
            let (lock, used_by) = locked.clone().unwrap_or((Lock::Signature, None));
            let complete = lock == Lock::Definition;
            let definition = Definition {
                attributes: if is_function {
                    attributes(&found.text).map_err(|error| format!("{name}: {error}"))?
                } else {
                    Vec::new()
                },
                name: name.clone(),
                kind: found.kind,
                lock,
                signature: found.signature,
                hash: complete.then_some(found.hash),
                text: complete.then_some(found.text),
                used_by,
            };
            if locked.is_some() {
                package.contract.definitions.push(definition);
            } else {
                package.unlocked.insert(name, definition);
            }
        }
        Ok(package)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn spaces_do_not_change_a_signature() {
            assert!(
                same_signature(
                    "fn f(a: u64) -> u64 requires a > 0 ensures { r => ok(r, a) }",
                    "fn f(a:u64)->u64 requires a>0 ensures {r=>ok(r,a)}",
                )
                .unwrap()
            );
        }

        #[test]
        fn spaces_in_strings_and_statement_breaks_change_a_signature() {
            for (left, right) in [
                (r#"requires a != "x  y""#, r#"requires a != "x y""#),
                (
                    r##"requires a != r#"x " y"#"##,
                    r##"requires a != r#"x "  y"#"##,
                ),
                ("requires a != ' '", "requires a != '  '"),
                (
                    r#"requires "${f("a  b")}" == a"#,
                    r#"requires "${f("a b")}" == a"#,
                ),
                (
                    "ensures { r => let t = r -b < 0 }",
                    "ensures { r => let t = r - b < 0 }",
                ),
                (
                    "ensures { r => let t = r (b) }",
                    "ensures { r => let t = r(b) }",
                ),
            ] {
                assert!(!same_signature(left, right).unwrap(), "{left}");
            }
        }

        #[test]
        fn expressions_start_at_the_first_default_value() {
            let names = |signature| expression_names(signature).unwrap();
            assert!(names("pub fn p.f(g: u64) -> u64").is_empty());
            for signature in [
                "pub fn p.f(a: u64, b: u64 = g()) -> u64",
                "pub fn p.f(a: Vec<u64>=g()) -> u64",
                "pub fn p.f(a: Map<u64, Vec<u64>>=g()) -> u64",
                "pub fn p.f(a: O = O { n: g() }) -> u64",
                "pub fn p.f(a: u64 = two<u64, u64>(1, q.g()), c: u64) -> u64",
                "pub fn p.f(a: u64 = 1, c: str = \"x, )\", d: u64 = g()) -> u64",
            ] {
                assert!(names(signature).contains("g"), "{signature}");
                assert!(!names(signature).contains("f"), "{signature}");
            }
            assert!(!names("pub fn p.f(a: u64 = 1, g: u64) -> u64").contains("g"));
            assert!(names("fn p.f(a: u64) -> u64 requires f(a) > 0").contains("f"));
        }

        #[test]
        fn names_do_not_come_from_comments() {
            for literal in [
                "\"a // \"",
                "\"a\n// \"",
                "\"5$\"",
                "\"$${ a\"",
                "\"${s(\"}\")} x\"",
                "\"${s(\"a ${s(\"b\")}\")} x\"",
                "b\"${ a\"",
                "b\"a\\\"${\"",
                "r\"${ a\\\"",
                "r#\"a \"// b\"#",
                "\"\"\"\n // \"a\\\"\"\"\n\"\"\"",
                "'\"'",
                "'\\''",
            ] {
                let text = format!("fn f() {{ {literal} // g(\"\n h() }}");
                let names = definition_names(&text);
                assert!(names.contains("h") && !names.contains("g"), "{text}");
            }
        }

        #[test]
        fn names_include_the_calls_of_an_interpolator() {
            for text in ["fn f() { p.tag\"a\" }", "fn f() { \"${tag\"a\"}\" }"] {
                assert!(
                    INTERPOLATOR_CALLS
                        .iter()
                        .all(|call| definition_names(text).contains(call))
                );
            }
            assert!(!definition_names("fn f() { \"a\" }").contains("begin"));
        }

        #[test]
        fn unreadable_definitions_give_each_name() {
            let names = definition_names("fn f() { \" // g()");
            assert!(names.contains("g") && names.contains("begin"));
        }

        #[test]
        fn unreadable_signatures_are_errors() {
            assert!(same_signature("requires a // b", "requires a").is_err());
            assert!(same_signature("requires \"a", "requires a").is_err());
        }

        #[test]
        fn attributes_stop_at_the_declaration() {
            let text = "namespace a.b;\n/// @doc\n@overflow( wrap ) // note\n@cli.Arg(a: \"x  y\") @inline\npub fn f() -> u64 { \"@no\" }";
            assert_eq!(
                attributes(text).unwrap(),
                ["@overflow(wrap)", "@cli.Arg(a:\"x  y\")", "@inline"]
            );
            assert!(attributes("namespace a;\nfn f() { \"").unwrap().is_empty());
        }

        #[test]
        fn local_dependencies_are_errors() {
            let lock = Some("Lock { deps: [] }");
            for manifest in [
                "Package { deps: [Dep { name: \"a\", source: .Path { path: \"a\" } }] }",
                "Package { deps: [Dep { name: \"a\" }] }",
                "Package { deps: [Dep { name: \"source: .Blood\" } Dep { name: \"b\", source: .Blood }] }",
                "Package { test_deps: [Dep { name: \"a\" // source: .Blood\n }] }",
                "Package { deps: [Dep { name: \"a\", source: .Git { url: \"file:///a\" } }] }",
                "Package { deps: [Dep { name: \"a\", source: .Git { url: \"../a\" } }] }",
            ] {
                assert!(check_dependencies(manifest, lock).is_err(), "{manifest}");
            }
            let remote = "Package { deps: [Dep { name: \"a\", source: .Blood }] }";
            assert!(check_dependencies(remote, lock).is_ok());
            assert!(check_dependencies(remote, None).is_err());
            assert!(check_dependencies("Package { name: \"a\" }", None).is_ok());
        }

        #[cfg(unix)]
        #[test]
        fn output_and_time_have_limits() {
            let logs = tempfile::tempdir().unwrap();
            let run = |script: &str, size, time| {
                run_limited(
                    Command::new("/bin/sh").args(["-c", script]),
                    logs.path(),
                    size,
                    Instant::now() + time,
                )
                .err()
                .unwrap_or_default()
            };
            let long = Duration::from_secs(30);
            assert!(run("echo 123456789", 4, long).contains("more output"));
            assert!(run("while :; do echo 1; done", 1000, long).contains("more output"));
            assert!(run("exec sleep 20", 1000, Duration::from_millis(50)).contains("more time"));
        }
    }
}
