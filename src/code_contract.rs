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
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    kind: String,
    lock: Lock,
    signature: String,
    attributes: Option<String>,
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
    fn differs(&self, other: &Self) -> bool {
        self.kind != other.kind
            || self.package != other.package
            || self.lock != other.lock
            || self.hash != other.hash
            || self.attributes != other.attributes
            || !blood::same_signature(&self.signature, &other.signature)
    }

    fn move_to(&self, other: &Self) -> Option<String> {
        let place = |definition: &Self| definition.package.clone().unwrap_or("(none)".into());
        (self.package != other.package).then(|| {
            format!(
                "The definition moved from the package {} to the package {}.",
                place(self),
                place(other)
            )
        })
    }

    fn describe(&self) -> String {
        self.text.clone().unwrap_or_else(|| {
            self.attributes
                .iter()
                .map(|text| text.trim_end())
                .chain([self.signature.as_str()])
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
            if !definition.differs(other) {
                continue;
            }
            let reason = if let Some(moved) = definition.move_to(other) {
                Some(moved)
            } else if definition.attributes != other.attributes {
                Some("The attributes or the other text before the word fn changed.".into())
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
                definition.move_to(other).unwrap_or_else(|| {
                    if definition.used_by.is_some() {
                        NOT_USED.into()
                    } else {
                        "The definition is not public now.".into()
                    }
                }),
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
    require_outside(out, &root)?;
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
        path::{Component, Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const MANIFEST: &str = "package.blood";
    const LOCKFILE: &str = "package.lock";
    const WORKSPACE: &str = "workspace.blood";
    const PLACEHOLDER_TEXT: &str = "// CAAC does not read this package.\n";
    const FILE_LIMIT: usize = 8 * 1024 * 1024;
    const TOTAL_LIMIT: usize = 128 * 1024 * 1024;
    const COUNT_LIMIT: usize = 20_000;
    const OUTPUT_LIMIT: u64 = 64 * 1024 * 1024;
    const TIME_LIMIT: Duration = Duration::from_secs(300);
    const SHOW_BATCH: usize = 200;
    const OWNED_TYPES: [&str; 18] = [
        "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f32", "f64", "bool", "str", "Vec",
        "Option", "Result", "Map", "Set", "Box",
    ];
    const INTERPOLATOR_CALLS: [&str; 4] = ["begin", "lit", "val", "finish"];

    fn is_word_character(character: char) -> bool {
        character == '_' || character.is_ascii_alphanumeric()
    }

    fn words(text: &str) -> impl Iterator<Item = &str> {
        text.split(|character| !is_word_character(character))
            .filter(|word| !word.is_empty())
    }

    fn word_positions<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
        text.match_indices(word)
            .map(|(position, _)| position)
            .filter(move |position| {
                !text[..*position].ends_with(is_word_character)
                    && !text[position + word.len()..].starts_with(is_word_character)
            })
    }

    fn last_name(name: &str) -> &str {
        words(name).last().unwrap_or(name)
    }

    fn names(text: &str) -> BTreeSet<&str> {
        let calls = text.contains('"').then_some(INTERPOLATOR_CALLS);
        words(text).chain(calls.into_iter().flatten()).collect()
    }

    fn expression_names(signature: &str) -> BTreeSet<&str> {
        ["=", "requires", "ensures"]
            .iter()
            .filter_map(|start| signature.find(start))
            .min()
            .map_or_else(BTreeSet::new, |start| names(&signature[start..]))
    }

    fn joins(last: char, first: char) -> bool {
        let is_operator = |character| "=<>!&|+-*/%^?:$~#@".contains(character);
        (is_word_character(last) && is_word_character(first))
            || (is_operator(last) && is_operator(first))
            || last == '.'
            || first == '.'
    }

    fn without_spaces(signature: &str) -> String {
        let mut result = String::new();
        for part in signature.split_ascii_whitespace() {
            if let (Some(last), Some(first)) = (result.chars().last(), part.chars().next())
                && joins(last, first)
            {
                result.push(' ');
            }
            result.push_str(part);
        }
        result
    }

    pub(super) fn same_signature(left: &str, right: &str) -> bool {
        left == right
            || (![left, right].iter().any(|text| text.contains(['"', '\'']))
                && without_spaces(left) == without_spaces(right))
    }

    fn ends_operand(part: &str) -> bool {
        let ends_with = |text: &str, symbols: &str| {
            text.ends_with(|last| is_word_character(last) || symbols.contains(last))
        };
        !matches!(part, "requires" | "ensures")
            && (ends_with(part, ")]}\"'?")
                || part
                    .strip_suffix('>')
                    .is_some_and(|before| ends_with(before, ")]>")))
    }

    fn can_hide_a_line_break(signature: &str) -> bool {
        let parts = signature.split_ascii_whitespace().collect::<Vec<_>>();
        (1..parts.len()).any(|index| {
            let (before, after) = (parts[index - 1], parts[index]);
            let starts_operand = after.starts_with(['(', '[', '.', '"', '\''])
                || (after.starts_with('-') && after != "-" && !after.starts_with("->"));
            let is_pattern = after.starts_with('.')
                && before == "is"
                && index > 1
                && ends_operand(parts[index - 2]);
            ends_operand(before) && starts_operand && !is_pattern
        })
    }

    struct Types<'a> {
        found: &'a BTreeMap<String, Found>,
        owned: BTreeSet<&'a str>,
    }

    impl<'a> Types<'a> {
        fn new(found: &'a BTreeMap<String, Found>) -> Self {
            let owned = found
                .iter()
                .filter(|(_, item)| matches!(item.kind.as_str(), "struct" | "enum" | "refined"))
                .map(|(name, _)| name.as_str())
                .collect();
            let mut types = Self { found, owned };
            loop {
                let owned = types
                    .owned
                    .iter()
                    .copied()
                    .filter(|name| types.declares_owned(&found[*name]))
                    .collect::<BTreeSet<_>>();
                if owned.len() == types.owned.len() {
                    return types;
                }
                types.owned = owned;
            }
        }

        fn resolve(&self, user: &Found, path: &str) -> Option<(&'a str, &'a Found)> {
            let namespace = user
                .text
                .strip_prefix("namespace ")
                .and_then(|text| text.split_once(';'))
                .map_or("", |(namespace, _)| namespace);
            self.found
                .get_key_value(&format!("{namespace}.{path}"))
                .or_else(|| self.found.get_key_value(path))
                .map(|(name, item)| (name.as_str(), item))
        }

        fn is_owned_path(&self, user: &Found, path: &str) -> bool {
            match self.resolve(user, path) {
                Some((name, _)) => self.owned.contains(name),
                None => {
                    OWNED_TYPES.contains(&path.strip_prefix("std.").unwrap_or(path))
                        || path.bytes().all(|byte| byte.is_ascii_digit())
                }
            }
        }

        fn is_owned(&self, user: &Found, types: &str) -> bool {
            !types.trim().is_empty()
                && types.chars().all(|character| {
                    is_word_character(character)
                        || character.is_ascii_whitespace()
                        || ".,;()<>[]".contains(character)
                })
                && slices_have_lengths(types)
                && paths(types).all(|(_, path)| self.is_owned_path(user, path))
        }

        fn declares_owned(&self, item: &Found) -> bool {
            if item.kind == "refined" {
                return item.signature.split_once('=').is_some_and(|(_, law)| {
                    word_positions(law, "where")
                        .next()
                        .is_some_and(|end| self.is_owned(item, &law[..end]))
                });
            }
            let text = without_comments(&item.text);
            let Some(start) = word_positions(&text, &item.kind).next() else {
                return false;
            };
            let text = &text[start..];
            let is_readable = !["//", "->", "=>"].iter().any(|mark| text.contains(mark))
                && text.chars().all(|character| {
                    is_word_character(character)
                        || character.is_ascii_whitespace()
                        || ".,:;()<>[]{}=@\"-+".contains(character)
                });
            is_readable
                && slices_have_lengths(text)
                && paths(text).all(|(position, path)| {
                    let before = &text[..position];
                    let is_name = text[position + path.len()..].trim_start().starts_with(':');
                    let is_type = before.trim_end().ends_with(':') || depth(before) != Some(0);
                    is_name || !is_type || self.is_owned_path(item, path)
                })
        }

        fn is_text(&self, user: &Found, types: &str) -> bool {
            let mut paths = paths(types);
            let (first, next) = (paths.next(), paths.next());
            first.is_some_and(|(_, path)| {
                next.is_none()
                    && match self.resolve(user, path) {
                        Some((_, item)) => {
                            item.kind == "refined"
                                && word_positions(&item.signature, "str").count() > 0
                        }
                        None => path.strip_prefix("std.").unwrap_or(path) == "str",
                    }
            })
        }

        fn borrows_in_the_body(&self, function: &Found, signature: &str) -> bool {
            let result_can_borrow = signature.match_indices("->").any(|(position, arrow)| {
                let (result, rest) = split_type(&signature[position + arrow.len()..]);
                let has_origins = !result.trim().is_empty()
                    && rest
                        .strip_prefix("from")
                        .is_some_and(|rest| rest.trim_start().starts_with('{'));
                !has_origins && (self.is_text(function, result) || !self.is_owned(function, result))
            });
            let parameter_can_keep_a_view = word_positions(signature, "mut").any(|position| {
                let rest = &signature[position + "mut".len()..];
                let kind = rest
                    .split_once(':')
                    .filter(|(name, _)| name.trim().chars().all(is_word_character))
                    .map_or(rest, |(_, kind)| kind);
                !self.is_owned(function, split_type(kind).0)
            });
            result_can_borrow || parameter_can_keep_a_view
        }
    }

    fn paths(text: &str) -> impl Iterator<Item = (usize, &str)> {
        text.split(|character| !is_word_character(character) && character != '.')
            .filter(|path| !path.is_empty())
            .map(|path| (path.as_ptr() as usize - text.as_ptr() as usize, path))
    }

    fn depth(text: &str) -> Option<usize> {
        text.chars()
            .try_fold(0_usize, |depth, character| match character {
                '(' | '[' | '<' => Some(depth + 1),
                ')' | ']' | '>' => depth.checked_sub(1),
                _ => Some(depth),
            })
    }

    fn slices_have_lengths(text: &str) -> bool {
        let mut groups = Vec::new();
        for character in text.chars() {
            match character {
                '(' | '[' | '<' => groups.push((character, false)),
                ';' => {
                    if let Some((_, has_length)) = groups.last_mut() {
                        *has_length = true;
                    }
                }
                ')' | ']' | '>' => match groups.pop() {
                    None | Some(('[', false)) => return false,
                    Some(_) => {}
                },
                _ => {}
            }
        }
        groups.is_empty()
    }

    fn split_type(text: &str) -> (&str, &str) {
        let clauses = ["from", "needs", "fails", "requires", "ensures"]
            .iter()
            .flat_map(|word| word_positions(text, word))
            .collect::<BTreeSet<_>>();
        let mut depth = 0;
        for (position, character) in text.char_indices() {
            if depth == 0 && (")]>,=".contains(character) || clauses.contains(&position)) {
                return text.split_at(position);
            }
            match character {
                '(' | '[' | '<' => depth += 1,
                ')' | ']' | '>' => depth -= 1,
                _ => {}
            }
        }
        (text, "")
    }

    fn without_comments(text: &str) -> String {
        let mut has_quote = false;
        text.lines()
            .flat_map(|line| {
                let code = line.split("//").next().unwrap_or(line);
                has_quote |= code.contains(['"', '\'']);
                [if has_quote { line } else { code }, "\n"]
            })
            .collect()
    }

    fn has_clause(signature: &str) -> bool {
        signature.split('"').step_by(2).any(|code| {
            ["requires", "ensures"].iter().any(|clause| {
                word_positions(code, clause).any(|position| !code[..position].ends_with("r#"))
            })
        })
    }

    fn attributes(text: &str) -> Result<Option<String>, String> {
        let end = word_positions(text, "fn")
            .last()
            .ok_or("Blood returned a function without the word fn")?;
        let before = &text[..end];
        Ok(before.contains('@').then(|| before.to_owned()))
    }

    const UNREADABLE: &str = "CAAC cannot read the text of package.blood or package.lock";

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Token<'a> {
        Word(&'a str),
        Mark(char),
        Text(&'a str),
    }

    fn quoted(body: &str) -> Option<&str> {
        let mut escaped = false;
        let end = body.char_indices().find_map(|(position, character)| {
            let closes = character == '"' && !escaped;
            escaped = character == '\\' && !escaped;
            closes.then_some(position)
        })?;
        Some(&body[..end])
    }

    fn tokens(text: &str) -> Result<Vec<Token<'_>>, String> {
        let mut tokens = Vec::new();
        let mut rest = text;
        while let Some(character) = rest.chars().next() {
            let raw = rest.strip_prefix('r').and_then(|after| {
                let body = after.trim_start_matches('#');
                Some((after.len() - body.len(), body.strip_prefix('"')?))
            });
            let length = if rest.starts_with("//") {
                rest.find(['\n', '\r']).unwrap_or(rest.len())
            } else if rest.starts_with("/*") || character == '\'' {
                return Err(UNREADABLE.into());
            } else if character == '"' {
                let value = quoted(&rest[1..]).ok_or(UNREADABLE)?;
                tokens.push(Token::Text(value));
                value.len() + 2
            } else if let Some((hashes, body)) = raw {
                let end = format!("\"{}", "#".repeat(hashes));
                let value = &body[..body.find(&end).ok_or(UNREADABLE)?];
                tokens.push(Token::Text(value));
                "r\"".len() + hashes + value.len() + end.len()
            } else if is_word_character(character) {
                let word = rest
                    .strip_prefix("r#")
                    .filter(|word| word.starts_with(is_word_character))
                    .unwrap_or(rest);
                let length = word
                    .find(|next| !is_word_character(next))
                    .unwrap_or(word.len());
                tokens.push(Token::Word(&word[..length]));
                rest.len() - word.len() + length
            } else {
                if !(character.is_ascii_whitespace() || character == '\u{feff}') {
                    tokens.push(Token::Mark(character));
                }
                character.len_utf8()
            };
            rest = &rest[length..];
        }
        Ok(tokens)
    }

    fn count(tokens: &[Token], word: &str) -> usize {
        tokens
            .iter()
            .filter(|token| **token == Token::Word(word))
            .count()
    }

    fn local_dependency(text: &str) -> Result<Option<&'static str>, String> {
        let tokens = tokens(text)?;
        let count = |word| count(&tokens, word);
        Ok(if count("Path") > 0 {
            Some("The package has a local path dependency")
        } else if count("Workspace") > 0 || count("Dep") > count("source") {
            Some("The package has a workspace dependency or a dependency without a source")
        } else {
            None
        })
    }

    fn has_test_mark(text: &str) -> Result<bool, String> {
        Ok(count(&tokens(text)?, "Test") > 0)
    }

    fn check_remote_urls(text: &str) -> Result<(), String> {
        let tokens = tokens(text)?;
        let is_remote = |following: &[Token]| {
            matches!(following, [Token::Mark(':'), Token::Text(url), ..]
                if ["https://", "ssh://", "git@"]
                    .iter()
                    .any(|scheme| url.starts_with(scheme)))
        };
        if (0..tokens.len())
            .any(|index| tokens[index] == Token::Word("url") && !is_remote(&tokens[index + 1..]))
        {
            return Err("The package has a dependency without a remote URL".into());
        }
        Ok(())
    }

    fn check_dependencies(manifest: &str, lock: Option<&str>) -> Result<(), String> {
        let mut has_dependency = false;
        for text in [Some(manifest), lock].into_iter().flatten() {
            if let Some(refusal) = local_dependency(text)? {
                return Err(refusal.into());
            }
            check_remote_urls(text)?;
            has_dependency |= count(&tokens(text)?, "Dep") > 0;
        }
        if has_dependency && lock.is_none() {
            return Err(format!(
                "The package has dependencies. Run blood pkg lock to create {LOCKFILE}"
            ));
        }
        Ok(())
    }

    fn check_line_ends(bytes: &[u8]) -> Result<(), &'static str> {
        for (index, byte) in bytes.iter().enumerate() {
            if *byte == b'\r' && bytes.get(index + 1) != Some(&b'\n') {
                return Err("The file has a carriage return without a line feed");
            }
            if *byte == b'\x0b' {
                return Err("The file has a vertical tab");
            }
        }
        Ok(())
    }

    fn check_special_names(directory: &Path) -> Result<(), String> {
        let names = fs::read_dir(directory)
            .and_then(|entries| {
                entries
                    .map(|entry| entry.map(|entry| entry.file_name()))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error| error.to_string())?;
        for expected in [MANIFEST, LOCKFILE, WORKSPACE] {
            let has_alias = names
                .iter()
                .any(|name| name != expected && name.eq_ignore_ascii_case(expected));
            let is_found = directory.join(expected).symlink_metadata().is_ok();
            if has_alias || (is_found && !names.iter().any(|name| name == expected)) {
                return Err(format!(
                    "The package has a file name that is almost {expected}. Use the exact name"
                ));
            }
        }
        Ok(())
    }

    #[derive(Default)]
    struct Sources {
        digests: BTreeMap<String, String>,
        bytes: usize,
    }

    fn read_sources(
        source: &Path,
        copy: Option<&Path>,
        prefix: &str,
        sources: &mut Sources,
    ) -> Result<(), String> {
        let entries = fs::read_dir(source).map_err(|error| error.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            let name = entry.file_name();
            let extension = Path::new(&name)
                .extension()
                .filter(|extension| !kind.is_dir() && extension.eq_ignore_ascii_case("blood"));
            if extension.is_some_and(|extension| extension != "blood") {
                return Err(format!("Use the exact suffix .blood: {}", path.display()));
            }
            let is_source = extension.is_some() || (prefix.is_empty() && name == LOCKFILE);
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
            let target = copy.map(|directory| directory.join(name));
            if kind.is_dir() {
                read_sources(&path, target.as_deref(), &format!("{relative}/"), sources)?;
                continue;
            }
            let bytes = read_regular(&path, FILE_LIMIT)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            check_line_ends(&bytes).map_err(|error| format!("{relative}: {error}"))?;
            sources.bytes += bytes.len();
            sources.digests.insert(relative, digest(&bytes));
            if sources.bytes > TOTAL_LIMIT || sources.digests.len() > COUNT_LIMIT {
                return Err("The package is larger than the source limit".into());
            }
            if let (Some(directory), Some(target)) = (copy, target) {
                fs::create_dir_all(directory).map_err(|error| error.to_string())?;
                fs::write(target, bytes).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    struct Listed {
        relative: String,
        path: PathBuf,
        owner: String,
    }

    impl Listed {
        fn is_package_manifest(&self) -> bool {
            self.relative
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(MANIFEST))
        }

        fn is_manifest(&self) -> bool {
            self.relative == WORKSPACE || self.relative == LOCKFILE || self.is_package_manifest()
        }
    }

    #[derive(Default)]
    struct Workspace {
        listed: Vec<Listed>,
        packages: BTreeSet<String>,
        problems: Vec<(String, String)>,
    }

    impl Workspace {
        fn list(root: &Path) -> Result<Self, String> {
            let mut workspace = Self::default();
            workspace.list_directory(root, "", "")?;
            Ok(workspace)
        }

        fn list_directory(
            &mut self,
            directory: &Path,
            prefix: &str,
            owner: &str,
        ) -> Result<(), String> {
            let is_package = fs::read_dir(directory)
                .map_err(|error| error.to_string())?
                .any(|entry| {
                    entry.is_ok_and(|entry| {
                        entry.file_name() == MANIFEST
                            && entry.file_type().is_ok_and(|kind| kind.is_file())
                    })
                });
            let owner = if is_package {
                self.packages.insert(prefix.to_owned());
                prefix
            } else {
                owner
            };
            if let Err(problem) = check_special_names(directory) {
                if prefix.is_empty() {
                    return Err(problem);
                }
                self.problems.push((owner.to_owned(), problem));
            }
            let entries = fs::read_dir(directory).map_err(|error| error.to_string())?;
            for entry in entries {
                let entry = entry.map_err(|error| error.to_string())?;
                let path = entry.path();
                let kind = entry.file_type().map_err(|error| error.to_string())?;
                let name = entry.file_name();
                let extension = Path::new(&name)
                    .extension()
                    .filter(|extension| !kind.is_dir() && extension.eq_ignore_ascii_case("blood"));
                if extension.is_some_and(|extension| extension != "blood") {
                    let problem = format!("Use the exact suffix .blood: {}", path.display());
                    self.problems.push((owner.to_owned(), problem));
                    continue;
                }
                let is_source = extension.is_some() || (prefix.is_empty() && name == LOCKFILE);
                if kind.is_symlink() {
                    if is_source || path.is_dir() {
                        let problem =
                            format!("The workspace contains a symbolic link: {}", path.display());
                        if prefix.is_empty() && (name == WORKSPACE || name == LOCKFILE) {
                            return Err(problem);
                        }
                        self.problems.push((owner.to_owned(), problem));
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
                if kind.is_dir() {
                    self.list_directory(&path, &format!("{relative}/"), owner)?;
                    continue;
                }
                if self.listed.len() >= COUNT_LIMIT {
                    return Err("The workspace is larger than the source limit".into());
                }
                self.listed.push(Listed {
                    relative,
                    path,
                    owner: owner.to_owned(),
                });
            }
            Ok(())
        }

        fn check(&self, is_copied: impl Fn(&str) -> bool) -> Result<(), String> {
            match self.problems.iter().find(|(owner, _)| is_copied(owner)) {
                Some((_, problem)) => Err(problem.clone()),
                None => Ok(()),
            }
        }

        fn read(
            &self,
            select: impl Fn(&Listed) -> bool,
            copy: Option<&Path>,
            sources: &mut Sources,
        ) -> Result<(), String> {
            for listed in self.listed.iter().filter(|listed| select(listed)) {
                let bytes = read_regular(&listed.path, FILE_LIMIT)
                    .map_err(|error| format!("{}: {error}", listed.path.display()))?;
                if !listed.is_package_manifest() {
                    check_line_ends(&bytes)
                        .map_err(|error| format!("{}: {error}", listed.relative))?;
                }
                sources.bytes += bytes.len();
                sources
                    .digests
                    .insert(listed.relative.clone(), digest(&bytes));
                if sources.bytes > TOTAL_LIMIT || sources.digests.len() > COUNT_LIMIT {
                    return Err("The workspace is larger than the source limit".into());
                }
                if let Some(directory) = copy {
                    write_below(directory, &listed.relative, &bytes)?;
                }
            }
            Ok(())
        }
    }

    fn write_below(directory: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
        let target = directory.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(target, bytes).map_err(|error| error.to_string())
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

    fn release(version: &str) -> Option<String> {
        let (number, builds) = version.strip_prefix("blood ")?.split_once(" (#")?;
        let (build, vintage) = builds.strip_suffix(')')?.split_once(", store vintage #")?;
        let is_id = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_hexdigit());
        let is_number = number.split('.').count() == 3
            && number
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
        (is_number && is_id(build) && is_id(vintage))
            .then(|| format!("blood {number} (store vintage #{vintage})"))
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
            let line = String::from_utf8_lossy(&output.stdout);
            release(line.trim())
                .filter(|_| output.success)
                .ok_or_else(|| {
                    format!(
                        "Blood did not give a known version line: {} {}",
                        excerpt(&output.stdout),
                        excerpt(&output.stderr)
                    )
                })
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
        sig: String,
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
        Many {
            ok: bool,
            count: usize,
            items: Vec<Source>,
        },
        One {
            ok: bool,
            #[serde(flatten)]
            item: Source,
        },
    }

    #[derive(Deserialize)]
    struct Source {
        name: String,
        hash: String,
        text: String,
    }

    struct Found {
        file: String,
        package: Option<String>,
        kind: String,
        signature: String,
        hash: String,
        text: String,
        visibility: Option<String>,
    }

    fn without_qualifiers(signature: &str) -> String {
        signature
            .split_inclusive('.')
            .map(|part| match part.strip_suffix('.') {
                Some(before) if before.ends_with(is_word_character) => {
                    before.trim_end_matches(is_word_character)
                }
                _ => part,
            })
            .collect()
    }

    fn is_one_group(arguments: &str) -> bool {
        let mut depth = 0;
        let mut previous = ' ';
        for (index, character) in arguments.char_indices() {
            match character {
                '<' => depth += 1,
                '>' if previous != '-' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return index + 1 == arguments.len();
            }
            previous = character;
        }
        false
    }

    fn is_receiver(parameter: &str, owner: &str) -> bool {
        parameter.split_once(':').is_some_and(|(name, kind)| {
            let kind = kind.trim_start();
            let kind = kind.strip_prefix("view ").unwrap_or(kind);
            let (path, arguments) = kind.split_at(kind.find('<').unwrap_or(kind.len()));
            name.chars().all(is_word_character)
                && path
                    .chars()
                    .all(|character| character == '.' || is_word_character(character))
                && last_name(path) == owner
                && (arguments.is_empty() || is_one_group(arguments))
        })
    }

    fn lists_agree(name: &str, kind: &str, outlined: &str, mapped: &str) -> bool {
        if outlined == mapped {
            return true;
        }
        if matches!(kind, "impl" | "service") {
            return without_qualifiers(outlined) == without_qualifiers(mapped);
        }
        let Some((before, after)) = mapped.split_once(name) else {
            return false;
        };
        let short = last_name(name);
        if outlined == format!("{before}{short}{after}") {
            return true;
        }
        let Some(before) = before.strip_suffix("fn ").filter(|_| kind == "fn") else {
            return false;
        };
        let method = format!("{before}{short}{after}");
        if outlined == method {
            return true;
        }
        let owner = name.rsplit('.').nth(1).unwrap_or_default();
        word_positions(outlined, "self")
            .next()
            .is_some_and(|start| {
                method
                    .strip_prefix(&outlined[..start])
                    .and_then(|rest| rest.strip_suffix(&outlined[start + "self".len()..]))
                    .is_some_and(|parameter| is_receiver(parameter, owner))
            })
    }

    fn is_test_file(file: &str) -> bool {
        let mut parts = file.split('/').rev();
        let name = parts.next().unwrap_or(file);
        parts.any(|directory| directory == "tests")
            || name == "tests.blood"
            || name.ends_with("_tests.blood")
            || name.ends_with("_spec.blood")
    }

    fn read_definitions(
        tool: &Tool,
        files: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, Found>, String> {
        let outline: Outline = tool.json(&["map", "--outline"])?;
        if outline.skipped != 0 {
            return Err(format!("Blood skipped {} definitions", outline.skipped));
        }
        let home = tool.base.join("home");
        let is_ours = |name: &str, file: &str| {
            if files.contains_key(file) {
                Ok(true)
            } else if file.starts_with("std/") || Path::new(file).starts_with(&home) {
                Ok(false)
            } else {
                Err(format!("Blood found {name} in an unknown file: {file}"))
            }
        };
        let repeated = |name: &str, first: &str, second: &str| {
            format!(
                "Blood repeated the name {name} in {first} and {second}. CAAC cannot tell the two definitions apart"
            )
        };
        let mut outlined = BTreeMap::new();
        for item in outline.outline {
            if is_ours(&item.name, &item.file)? {
                let (name, file) = (item.name.clone(), item.file.clone());
                if let Some(other) = outlined.insert(name.clone(), item) {
                    return Err(repeated(&name, &other.file, &file));
                }
            }
        }
        let mut mapped = BTreeMap::new();
        for item in tool.json::<Vec<Mapped>>(&["map", "--all", "--in", "."])? {
            if is_ours(&item.name, &item.file)? && item.kind != "test" {
                let (name, file) = (item.name.clone(), item.file.clone());
                if let Some(other) = mapped.insert(name.clone(), item) {
                    return Err(repeated(&name, &other.file, &file));
                }
            }
        }
        for (name, item) in &outlined {
            if !mapped.get(name).is_some_and(|other| {
                other.kind == item.kind
                    && other.file == item.file
                    && lists_agree(name, &item.kind, &item.sig, &other.sig)
            }) {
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
                Shown::Many {
                    ok: true,
                    count,
                    items,
                } if count == items.len() => items,
                Shown::One { ok: true, item } => vec![item],
                _ => return Err("Blood did not show each definition".into()),
            };
            let mut shown = items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>();
            shown.sort_unstable();
            if shown != batch {
                return Err("Blood did not show each definition one time".into());
            }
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
                    file: item.file,
                    package: None,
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

    type Locks = BTreeMap<String, (Lock, Option<String>)>;

    fn locks(
        found: &BTreeMap<String, Found>,
        dependencies: &BTreeMap<String, bool>,
    ) -> Result<Locks, String> {
        let mut by_last_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for name in found.keys() {
            by_last_name.entry(last_name(name)).or_default().push(name);
        }
        let types = Types::new(found);
        let mut locks = BTreeMap::new();
        let mut queue = VecDeque::new();
        for (name, definition) in found {
            if let Some(&is_in_contract) = dependencies.get(name) {
                if is_in_contract && definition.kind == "impl" {
                    locks.insert(name.clone(), (Lock::Definition, None));
                    queue.push_back((name.as_str(), names(&definition.text), true));
                }
            } else if definition.kind != "fn" {
                if definition.visibility.is_some() || definition.kind == "impl" {
                    locks.insert(name.clone(), (Lock::Definition, None));
                    if definition.kind != "layer" {
                        queue.push_back((name.as_str(), names(&definition.text), true));
                    }
                }
            } else if definition.visibility.as_deref() == Some("pub") {
                let (_, signature) = definition
                    .signature
                    .split_once(name.as_str())
                    .ok_or_else(|| format!("Blood returned a signature without the name {name}"))?;
                if can_hide_a_line_break(signature)
                    || types.borrows_in_the_body(definition, signature)
                {
                    locks.insert(name.clone(), (Lock::Definition, None));
                    queue.push_back((name, names(&definition.text), true));
                } else {
                    locks.insert(name.clone(), (Lock::Signature, None));
                    queue.push_back((name, words(signature).collect(), false));
                    queue.push_back((name, expression_names(signature), true));
                }
            }
        }
        let mut followed_layers = BTreeSet::new();
        while let Some((user, used, follows_functions)) = queue.pop_front() {
            for name in used
                .into_iter()
                .filter_map(|name| by_last_name.get(name))
                .flatten()
            {
                let definition = &found[*name];
                let is_locked = locks
                    .get(*name)
                    .is_some_and(|(lock, _)| *lock == Lock::Definition);
                let is_new_layer = definition.kind == "layer" && followed_layers.insert(*name);
                if (definition.kind == "fn" && !follows_functions) || (is_locked && !is_new_layer) {
                    continue;
                }
                if !is_locked {
                    locks.insert(
                        (*name).to_owned(),
                        (Lock::Definition, Some(user.to_owned())),
                    );
                }
                queue.push_back((name, names(&definition.text), true));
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

    fn check_lock_after(source: &Path, lock: Option<&str>) -> Result<(), String> {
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
        Ok(())
    }

    fn run_blood(
        tool: &Tool,
        files: &BTreeMap<String, String>,
    ) -> Result<(String, BTreeMap<String, Found>), String> {
        let version = tool.version()?;
        let checked: Checked = tool.json(&["check"])?;
        if !checked.ok {
            return Err("blood check did not pass".into());
        }
        Ok((version, read_definitions(tool, files)?))
    }

    pub(super) fn read(directory: &Path, root: &Path) -> Result<Package, String> {
        check_special_names(directory)?;
        if directory.join(WORKSPACE).symlink_metadata().is_ok() {
            return Err("Select one package, not a Blood workspace".into());
        }
        if let Ok(bytes) = read_regular(&directory.join(MANIFEST), FILE_LIMIT)
            && let Ok(manifest) = std::str::from_utf8(&bytes)
            && let Some(refusal) = local_dependency(manifest)?
        {
            return read_workspace(directory, root, refusal);
        }
        let tool = Tool::new(root)?;
        let source = tool.source();
        let mut copied = Sources::default();
        read_sources(directory, Some(&source), "", &mut copied)?;
        if !copied.digests.contains_key(MANIFEST) {
            return Err(format!(
                "{} does not contain {MANIFEST}",
                directory.display()
            ));
        }
        let read_copy = |name: &str| fs::read(source.join(name)).map_err(|error| error.to_string());
        let mut files = vec![locked_file(MANIFEST, read_copy(MANIFEST)?)?];
        if copied.digests.contains_key(LOCKFILE) {
            files.push(locked_file(LOCKFILE, read_copy(LOCKFILE)?)?);
        }
        let lock = files.get(1).map(|file| file.text.as_str());
        check_dependencies(&files[0].text, lock)?;

        let (version, found) = run_blood(&tool, &copied.digests)?;
        check_lock_after(&source, lock)?;

        let mut now = Sources::default();
        check_special_names(directory)?;
        read_sources(directory, None, "", &mut now)?;
        if now.digests != copied.digests {
            return Err("The source files changed while CAAC read them".into());
        }
        let dependencies = BTreeMap::new();
        let locked = locks(&found, &dependencies)?;
        contract_package(found, locked, &dependencies, version, files)
    }

    fn package_name(manifest: &str) -> Result<Option<&str>, String> {
        let tokens = tokens(manifest)?;
        let mut depth = 0_usize;
        for (index, token) in tokens.iter().enumerate() {
            match token {
                Token::Mark('{' | '[' | '(') => depth += 1,
                Token::Mark('}' | ']' | ')') => depth = depth.saturating_sub(1),
                Token::Word("name") if depth == 1 => {
                    return Ok(match tokens.get(index + 1..index + 3) {
                        Some([Token::Mark(':'), Token::Text(name)]) => Some(name),
                        _ => None,
                    });
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn is_package_name(name: &str) -> bool {
        name.starts_with(is_word_character)
            && name
                .chars()
                .all(|character| is_word_character(character) || "-.".contains(character))
    }

    fn package_prefix(path: &str) -> Option<String> {
        let mut prefix = String::new();
        for component in Path::new(path).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    prefix.push_str(part.to_str()?);
                    prefix.push('/');
                }
                _ => return None,
            }
        }
        Some(prefix)
    }

    #[derive(Deserialize)]
    struct Info {
        ok: bool,
        name: String,
        source: InfoSource,
        #[serde(default)]
        deps: Vec<String>,
        #[serde(default)]
        test_deps: Vec<String>,
    }

    #[derive(Deserialize)]
    struct InfoSource {
        kind: String,
        path: Option<String>,
    }

    struct Members {
        deps: BTreeMap<String, Vec<String>>,
        test_deps: BTreeMap<String, Vec<String>>,
    }

    impl Members {
        fn add_to(&self, contract: &mut BTreeSet<String>, package: &str) {
            let mut queue = VecDeque::from([package]);
            while let Some(package) = queue.pop_front() {
                if let Some(deps) = self.deps.get(package)
                    && contract.insert(package.to_owned())
                {
                    queue.extend(deps.iter().map(String::as_str));
                }
            }
        }
    }

    struct Member {
        prefix: String,
        deps: Vec<String>,
        test_deps: Vec<String>,
    }

    fn members(
        tool: &Tool,
        start: &str,
        directory: &str,
        packages: &BTreeSet<String>,
    ) -> Result<Members, String> {
        let mut found: BTreeMap<String, Option<Member>> = BTreeMap::new();
        let mut queue = VecDeque::from([start.to_owned()]);
        while let Some(name) = queue.pop_front() {
            if found.contains_key(&name) {
                continue;
            }
            if !is_package_name(&name) {
                return Err(format!("Use a simple package name: {name}"));
            }
            let info: Info = tool.json(&["pkg", "info", &name])?;
            if !info.ok || info.name != name {
                return Err(format!("blood pkg info did not describe {name}"));
            }
            let member = if info.source.kind == "workspace" {
                let prefix = info
                    .source
                    .path
                    .as_deref()
                    .and_then(package_prefix)
                    .filter(|prefix| packages.contains(prefix))
                    .ok_or_else(|| {
                        format!(
                            "Blood gave a path for {name} that is not a package of the workspace"
                        )
                    })?;
                queue.extend(info.deps.iter().chain(&info.test_deps).cloned());
                Some(Member {
                    prefix,
                    deps: info.deps,
                    test_deps: info.test_deps,
                })
            } else {
                None
            };
            if name == start
                && member
                    .as_ref()
                    .is_none_or(|member| member.prefix != directory)
            {
                return Err(format!(
                    "blood pkg info {name} does not give the selected directory"
                ));
            }
            found.insert(name, member);
        }
        let prefixes = |names: &[String]| {
            names
                .iter()
                .filter_map(|name| found.get(name)?.as_ref())
                .map(|member| member.prefix.clone())
                .collect::<Vec<_>>()
        };
        let members = || found.values().flatten();
        Ok(Members {
            deps: members()
                .map(|member| (member.prefix.clone(), prefixes(&member.deps)))
                .collect(),
            test_deps: members()
                .map(|member| (member.prefix.clone(), prefixes(&member.test_deps)))
                .collect(),
        })
    }

    fn read_workspace(directory: &Path, root: &Path, refusal: &str) -> Result<Package, String> {
        let workspace = directory
            .ancestors()
            .skip(1)
            .take_while(|path| path.starts_with(root))
            .find(|path| path.join(WORKSPACE).symlink_metadata().is_ok())
            .ok_or_else(|| {
                format!("{refusal}, and no directory above the package in the checkout contains {WORKSPACE}")
            })?;
        let relative = directory
            .strip_prefix(workspace)
            .ok()
            .and_then(|path| path.to_str())
            .and_then(package_prefix)
            .ok_or_else(|| format!("Use a UTF-8 path: {}", directory.display()))?;
        if relative.split('/').any(|name| name == "tests") {
            return Err(format!(
                "{relative} is below a directory tests of the workspace. Blood omits the files there from its list of public definitions"
            ));
        }
        let tool = Tool::new(root)?;
        let source = tool.source();
        let listed = Workspace::list(workspace)?;
        if !listed.packages.contains(&relative) {
            return Err(format!(
                "{} does not contain {MANIFEST}",
                directory.display()
            ));
        }
        let mut copied = Sources::default();
        listed.read(Listed::is_manifest, Some(&source), &mut copied)?;
        let mut manifests = copied
            .digests
            .keys()
            .map(|name| {
                let bytes = fs::read(source.join(name)).map_err(|error| error.to_string())?;
                Ok((name.clone(), bytes))
            })
            .collect::<Result<BTreeMap<_, _>, String>>()?;
        let mut files = BTreeMap::new();
        for name in [WORKSPACE, LOCKFILE] {
            if let Some(bytes) = manifests.remove(name) {
                files.insert(name.to_owned(), locked_file(name, bytes)?);
            }
        }
        if !files.contains_key(WORKSPACE) {
            return Err(format!(
                "{} does not contain {WORKSPACE}",
                workspace.display()
            ));
        }
        let lock = files.get(LOCKFILE).map(|file| file.text.clone());
        let selected = format!("{relative}{MANIFEST}");
        let name = manifests
            .get(&selected)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(package_name)
            .transpose()?
            .flatten()
            .ok_or_else(|| format!("Give the package a name in {selected}"))?
            .to_owned();
        let members = members(&tool, &name, &relative, &listed.packages)?;
        let is_member = |package: &str| members.deps.contains_key(package);
        listed.check(is_member)?;
        let is_copied = |listed: &Listed| listed.is_manifest() || is_member(&listed.owner);
        listed.read(
            |listed| !listed.is_manifest() && is_copied(listed),
            Some(&source),
            &mut copied,
        )?;
        for unused in listed.listed.iter().filter(|listed| !is_copied(listed)) {
            write_below(&source, &unused.relative, PLACEHOLDER_TEXT.as_bytes())?;
        }
        let mut member_manifests = BTreeMap::new();
        let mut with_test_mark = BTreeSet::new();
        for package in members.deps.keys() {
            let name = format!("{package}{MANIFEST}");
            let bytes = manifests
                .remove(&name)
                .ok_or_else(|| format!("CAAC did not copy {name}"))?;
            check_line_ends(&bytes).map_err(|error| format!("{name}: {error}"))?;
            let manifest = locked_file(&name, bytes)?;
            if has_test_mark(&manifest.text)? {
                with_test_mark.insert(package.as_str());
            }
            check_remote_urls(&manifest.text)?;
            member_manifests.insert(package.as_str(), manifest);
        }
        if let Some(lock) = &lock {
            check_remote_urls(lock)?;
        }

        let owners = listed
            .listed
            .iter()
            .filter(|listed| is_copied(listed))
            .map(|listed| (listed.relative.clone(), listed.owner.clone()))
            .collect::<BTreeMap<_, _>>();
        let (version, mut found) = run_blood(&tool, &copied.digests)?;
        for item in found.values_mut() {
            let package = owners[&item.file].trim_end_matches('/');
            item.package = Some(if package.is_empty() { "." } else { package }.into());
        }
        check_lock_after(&source, lock.as_deref())?;

        let mut now = Sources::default();
        check_special_names(directory)?;
        let listed_again = Workspace::list(workspace)?;
        listed_again.check(is_member)?;
        listed_again.read(is_copied, None, &mut now)?;
        if now.digests != copied.digests {
            return Err("The source files changed while CAAC read them".into());
        }

        let mut contract = BTreeSet::new();
        members.add_to(&mut contract, &relative);
        let (dependencies, locked) = loop {
            let dependencies = found
                .iter()
                .map(|(name, item)| (name, &owners[&item.file]))
                .filter(|(_, owner)| **owner != relative)
                .map(|(name, owner)| (name.clone(), contract.contains(owner)))
                .collect::<BTreeMap<_, _>>();
            let locked = locks(&found, &dependencies)?;
            let size = contract.len();
            for name in locked.keys() {
                members.add_to(&mut contract, &owners[&found[name].file]);
            }
            let users_of_test_deps = locked
                .keys()
                .map(|name| &found[name].file)
                .filter(|file| is_test_file(file))
                .map(|file| owners[file].as_str())
                .chain(
                    with_test_mark
                        .iter()
                        .copied()
                        .filter(|package| contract.contains(*package)),
                )
                .collect::<BTreeSet<_>>();
            for package in users_of_test_deps {
                for dependency in members.test_deps.get(package).into_iter().flatten() {
                    members.add_to(&mut contract, dependency);
                }
            }
            if contract.len() == size {
                break (dependencies, locked);
            }
        };
        found.retain(|_, item| contract.contains(&owners[&item.file]));
        for (package, manifest) in member_manifests {
            if contract.contains(package) {
                files.insert(manifest.name.clone(), manifest);
            }
        }
        contract_package(
            found,
            locked,
            &dependencies,
            version,
            files.into_values().collect(),
        )
    }

    fn contract_package(
        found: BTreeMap<String, Found>,
        mut locks: Locks,
        dependencies: &BTreeMap<String, bool>,
        version: String,
        files: Vec<LockedFile>,
    ) -> Result<Package, String> {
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
                && !dependencies.contains_key(&name)
                && found.visibility.as_deref() == Some("pub")
                && !has_clause(&found.signature)
            {
                package.without_contract.push(name.clone());
            }
            let locked = locks.remove(&name);
            let (lock, used_by) = locked.clone().unwrap_or((Lock::Signature, None));
            let complete = lock == Lock::Definition;
            let definition = Definition {
                package: found.package,
                attributes: if is_function {
                    attributes(&found.text).map_err(|error| format!("{name}: {error}"))?
                } else {
                    None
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
            assert!(same_signature(
                "fn f(a: u64) -> u64 requires a > 0 ensures { r => ok(r, a) }",
                "fn f(a:u64)->u64 requires a>0 ensures {r=>ok( r,a )}",
            ));
        }

        #[test]
        fn spaces_that_can_have_a_meaning_change_a_signature() {
            for (left, right) in [
                (r#"requires a != "x  y""#, r#"requires a != "x y""#),
                (r#"requires a != "x""#, r#"requires a  != "x""#),
                ("requires a != '  '", "requires a != ' '"),
                ("requires a b", "requires ab"),
                ("requires a > = b", "requires a >= b"),
                ("requires a - - b", "requires a -- b"),
                ("requires a == 1 .5", "requires a == 1.5"),
            ] {
                assert!(!same_signature(left, right), "{left}");
            }
        }

        #[test]
        fn a_space_before_an_operand_can_hide_a_line_break() {
            for signature in [
                "(r: i64) -> bool ensures { r => ok(r -1) }",
                "(r: i64) -> bool ensures { r => ok(r (1)) }",
                "(r: i64) -> bool ensures { r => ok(r [1]) }",
                "(r: i64) -> bool ensures { r => ok(r .None) }",
                "(r: i64) -> bool ensures { r => ok(g(r) -1) }",
                "(r: i64) -> bool ensures { r => ok([r] -1) }",
                "(r: i64) -> bool ensures { r => ok(g<i64> (1)) }",
                "(r: i64) -> bool ensures { r => ok(r#requires (1)) }",
                "(r: i64) -> bool ensures { r => ok(\"a\" \"b\") }",
                "(r: i64) -> bool ensures { r => ok(r#is .None) }",
                "(r: i64, is: S) -> bool requires ok(r, is .None)",
                "(r: i64, is: S) -> bool requires r > 1 && is .None",
                "(r: i64) -> bool requires r is .None && ok(r -1)",
            ] {
                assert!(can_hide_a_line_break(signature), "{signature}");
            }
            for signature in [
                " (a: Vec<u64>, b: [i64] = [-1]) -> (u64, u64) requires (a > (b)) && (b - 1 > -2)",
                "(a: i64) ->i64 ensures { r => (r >= a) && [r].len() == 1 }",
                "(a: i64) -> [i64] ensures (a - 1 > 0)",
                "(a: Option<i64>) -> bool requires a is .None",
                "(a: Option<i64>) -> bool requires a is .Some(_)",
            ] {
                assert!(!can_hide_a_line_break(signature), "{signature}");
            }
        }

        fn found(name: &str, kind: &str, signature: &str, text: &str) -> (String, Found) {
            let found = Found {
                file: String::new(),
                package: None,
                kind: kind.into(),
                signature: signature.into(),
                hash: String::new(),
                text: format!("namespace p;\n{text}"),
                visibility: None,
            };
            (name.into(), found)
        }

        #[test]
        fn a_layer_of_a_dependency_is_followed_only_if_a_contract_reaches_it() {
            let layer = "pub layer Store.Fixed: Store { fn load() -> u64 { raw() } }";
            let mut definitions = BTreeMap::from([
                found("dep.Store.Fixed", "layer", "", layer),
                found("dep.raw", "fn", "", "priv fn raw() -> u64 { 10 }"),
            ]);
            let mut dependencies = definitions
                .keys()
                .map(|name| (name.clone(), true))
                .collect::<BTreeMap<_, _>>();
            assert!(locks(&definitions, &dependencies).unwrap().is_empty());

            definitions.extend([found(
                "dep.Eq_for_Row",
                "impl",
                "",
                "impl Eq for Row { fn eq() { provide { Store.Fixed } {} } }",
            )]);
            dependencies.insert("dep.Eq_for_Row".into(), true);
            let locked = locks(&definitions, &dependencies).unwrap();
            assert_eq!(
                locked.keys().collect::<Vec<_>>(),
                ["dep.Eq_for_Row", "dep.Store.Fixed", "dep.raw"]
            );
        }

        #[test]
        fn a_borrow_in_the_body_needs_a_type_that_can_keep_a_view() {
            let mut definitions = [
                "struct Owned { /// The rows, and a Reader\n pub rows: Vec<u64>, name: str = \"\" }",
                "struct Outer { owned: Owned, list: [u8; 4] }",
                "struct Tree { nodes: Vec<Tree> }",
                "enum State { Open, Paid { at: u64 }, Named(str) }",
                "struct Holder { title: view str }",
                "struct Nested { list: Vec<Holder> }",
                "struct Slice { bytes: [u8] }",
                "struct Remote { reader: std.bytes.Reader }",
                "enum Mixed { No, Text(view str) }",
                "struct Hidden { url: str = \"//\", title: // note\n view str }",
                "struct Function { call: fn(str) -> str }",
                "struct Generic<T> { value: T }",
            ]
            .map(|text| {
                let words = words(text).take(2).collect::<Vec<_>>();
                found(&format!("p.{}", words[1]), words[0], "", text)
            })
            .into_iter()
            .collect::<BTreeMap<_, _>>();
            for (name, base) in [("Count", "u64"), ("Name", "str")] {
                let signature = format!("type p.{name} = {base} where self.len() < 9");
                definitions.extend([found(&format!("p.{name}"), "refined", &signature, "")]);
            }
            let types = Types::new(&definitions);
            let (_, function) = found("p.f", "fn", "", "");
            for signature in [
                "(a: str, b: view str)",
                "(a: str) -> u64 requires a.len() > 0",
                "(a: [u8]) -> [u8; 4]",
                "(a: str) -> (Option<str>, std.Vec<bool>)",
                "(a: str) -> Outer fails { State }",
                "(a: str) -> p.Tree",
                "(a: str) -> State",
                "(a: str) -> Vec<Name>",
                "(a: str) -> Count",
                "(a: str) -> view str from { a }",
                "(a: str) -> str from {}",
                "(a: str) -> Holder from { a } needs { S }",
                "(mut a: Owned, mut b: str = \"\", mut c: Vec<Name>)",
            ] {
                assert!(
                    !types.borrows_in_the_body(&function, signature),
                    "{signature}"
                );
            }
            for signature in [
                "(a: str) -> str",
                "(a: str) -> Name",
                "(a: str) -> view str",
                "(a: str) -> view str needs { S }",
                "(a: str) -> Option<view str> fails { E }",
                "(a: str) -> (u64, view str)",
                "(a: [u8]) -> [u8]",
                "(a: [u8]) -> Vec<[u8]>",
                "(a: [u8]) -> [[u8]; 2]",
                "(a: str) -> Holder",
                "(a: str) -> Nested",
                "(a: str) -> Slice",
                "(a: str) -> Remote",
                "(a: str) -> Mixed",
                "(a: str) -> Hidden",
                "(a: str) -> Function",
                "(a: str) -> Generic<u64>",
                "(a: str) -> std.bytes.Reader",
                "<T>(move a: T, move b: T) -> T",
                "(a: str) -> r#from",
                "(a: str) -> view from",
                "(a: str, g: str -> view str from { g }) -> view str",
                "(mut a: Vec<view str>, move b: view str)",
                "(mut a: Holder, b: str) -> view str from { b }",
                "<T>(mut a: Vec<T>, move b: T)",
            ] {
                assert!(
                    types.borrows_in_the_body(&function, signature),
                    "{signature}"
                );
            }
        }

        #[test]
        fn expressions_start_at_the_first_default_value() {
            assert!(expression_names("(g: u64) -> u64").is_empty());
            for signature in [
                "(a: u64, b: u64 = g()) -> u64",
                "(a: Vec<u64>=g()) -> u64",
                "(a: O = O { n: g() }) -> u64",
                "(a: u64 = 1, c: str = \"x, )\", d: u64 = g()) -> u64",
                "(a: u64 = 1, g: u64) -> u64",
                "(a: u64) -> u64 requires g(a)",
                "(a: u64) -> u64 ensures { r => g(r) }",
            ] {
                assert!(expression_names(signature).contains("g"), "{signature}");
            }
        }

        #[test]
        fn names_come_from_the_complete_text() {
            for text in [
                "// g",
                "// a\r g()",
                "\"g\"",
                "\"${g(1)}\"",
                "r#\"a \"// g",
                "\u{e9}g",
            ] {
                assert!(names(text).contains("g"), "{text}");
            }
            assert!(
                INTERPOLATOR_CALLS
                    .iter()
                    .all(|call| names("tag\"a\"").contains(call))
            );
            assert!(!names("a").contains("begin"));
        }

        #[test]
        fn attributes_contain_the_complete_text_before_the_function() {
            for text in [
                "@inline\n// a\r@overflow(wrap)\npub ",
                "/// fn f()\n@inline\npub ",
                "/// Send to a@b\npub ",
            ] {
                let complete = format!("{text}fn f() -> u64 {{ 1 }}");
                assert_eq!(attributes(&complete).unwrap().as_deref(), Some(text));
            }
            assert_eq!(attributes("/// Text\npub fn f() {}").unwrap(), None);
            assert!(attributes("pub fnf() {}").is_err());
        }

        #[test]
        fn line_ends_that_blood_reads_differently_are_errors() {
            assert!(check_line_ends(b"a\r\nb\x0c\n").is_ok());
            for bytes in [&b"a\rb"[..], b"a\r", b"a\r\r\nb", b"a\x0bb"] {
                assert!(check_line_ends(bytes).is_err(), "{bytes:?}");
            }
        }

        #[test]
        fn local_dependencies_are_errors() {
            let lock = Some("Lock { deps: [] }");
            for manifest in [
                "Package { deps: [Dep { name: \"a\", source: .Path { path: \"a\" } }] }",
                "Package { deps: [Dep { name: \"a\" }] }",
                "Package { deps: [Dep { name: \"a\", source: .Workspace }] }",
                "Package { deps: [Dep { name: \"a\" } Dep { name: \"b\", source: .Blood }] }",
                "Package { deps: [Dep { source: .Git { url // : \"https://a\n: \"file:///a\" } }] }",
                "Package { deps: [Dep { name: \"a\", source: .Git { url: \"file:///a\" } }] }",
                "Package { deps: [Dep { name: \"a\", source: .Git { url: \"../a\" } }] }",
            ] {
                assert!(check_dependencies(manifest, lock).is_err(), "{manifest}");
            }
            let git =
                "Package { deps: [Dep { source: .Git { url: \"https://a/b\", rev: \"1\" } }] }";
            assert!(check_dependencies(git, lock).is_ok());
            let remote = "Package { deps: [Dep { name: \"a\", source: .Blood }] }";
            assert!(check_dependencies(remote, lock).is_ok());
            assert!(check_dependencies(remote, None).is_err());
            assert!(check_dependencies("Package { name: \"a\" }", None).is_ok());
        }

        #[test]
        fn only_a_local_dependency_starts_the_workspace_procedure() {
            for manifest in [
                "Package { deps: [Dep { name: \"a\", source: .Path { path: \"../a\" } }] }",
                "Package { deps: [Dep { name: \"a\" }] }",
                "Package { test_deps: [Dep { name: \"a\", source: .Workspace }] }",
            ] {
                assert!(local_dependency(manifest).unwrap().is_some(), "{manifest}");
            }
            for manifest in [
                "Package { name: \"a\" }",
                "Package { deps: [Dep { name: \"a\", source: .Blood }] }",
                "Package { deps: [Dep { name: \"a\", source: .Git { url: \"file:///a\" } }] }",
            ] {
                assert!(local_dependency(manifest).unwrap().is_none(), "{manifest}");
            }
        }

        #[test]
        fn the_package_name_is_the_top_level_name() {
            for (manifest, name) in [
                ("Package {\n    name: \"app\"\n}\n", Some("app")),
                (
                    "Package {\n    deps: [Dep { name: \"money\" }]\n    name : \"app\"\n}",
                    Some("app"),
                ),
                (
                    "// name: \"wrong\"\nPackage {\n    version: \"name: x\"\n    name: \"app\"\n}",
                    Some("app"),
                ),
                ("Package { version: \"0.1.0\" }", None),
                ("Package { name: \"a\\\"b\" }", Some("a\\\"b")),
                (
                    "Package { windows: r##\"a \"# } name: \"money\"\"##, name: r#\"app\"# }",
                    Some("app"),
                ),
                ("Package { name // the name\n : \"app\" }", Some("app")),
                ("Package { name: app }", None),
                ("name: \"app\"", None),
            ] {
                assert_eq!(package_name(manifest), Ok(name), "{manifest}");
            }
            assert!(is_package_name("money-2.core"));
            for name in ["", "-x", "a b", "a/b", ".."] {
                assert!(!is_package_name(name), "{name}");
            }
        }

        #[test]
        fn a_raw_identifier_in_a_manifest_is_the_word() {
            for manifest in ["marks: [ .r#Test ]", "marks: [r#Test]", "use: Test"] {
                assert_eq!(has_test_mark(manifest), Ok(true), "{manifest}");
            }
            assert_eq!(has_test_mark(r##"about: r#"Test"#"##), Ok(false));
            for manifest in [
                r#"deps: [r#Dep { name: "a" }]"#,
                r#"deps: [Dep { name: "a", source: r#Path("../a") }]"#,
            ] {
                assert!(local_dependency(manifest).unwrap().is_some(), "{manifest}");
            }
            assert!(check_remote_urls(r#"r#url: "file:///tmp/a""#).is_err());
            assert!(check_remote_urls(r#"r#url: "https://example.com/a""#).is_ok());
            assert_eq!(
                package_name(r#"Package { r#name: "app" }"#),
                Ok(Some("app"))
            );
        }

        #[test]
        fn a_raw_identifier_is_not_a_clause() {
            assert!(!has_clause(
                "pub fn f(r#requires: u64, r#ensures: u64) -> u64"
            ));
            assert!(has_clause(
                "pub fn f(r#requires: u64) -> u64 requires x > 0"
            ));
            assert!(has_clause("pub fn f() -> u64 ensures { r => r > 0 }"));
        }

        #[test]
        fn a_comment_and_a_string_do_not_add_a_dependency() {
            for manifest in [
                "// Dep Path Workspace url\nPackage { name: \"source\" }",
                "Package { name: \"a\", about: \"Dep { Path } url\" }",
                "Package { name: \"a\", about: r#\"\" Dep url: \"# }",
            ] {
                assert_eq!(check_dependencies(manifest, None), Ok(()), "{manifest}");
            }
            let dependency = "// Open source\nPackage { deps: [Dep { name: \"source\" }] }";
            assert!(local_dependency(dependency).unwrap().is_some());
            for manifest in [
                "Package { /* Dep */ }",
                "Package { name: \"a }",
                "Package { name: r#\"a\" }",
                "Package { name: 'a' }",
            ] {
                assert!(local_dependency(manifest).is_err(), "{manifest}");
                assert!(package_name(manifest).is_err(), "{manifest}");
            }
            assert!(has_test_mark("marks: [ .Test, .Leaf]").unwrap());
            assert!(!has_test_mark("// .Test\nmarks: [.Leaf], about: \".Test\"").unwrap());
        }

        #[test]
        fn a_package_path_stays_in_the_workspace() {
            assert_eq!(package_prefix("app").as_deref(), Some("app/"));
            assert_eq!(
                package_prefix("./pkg/money/").as_deref(),
                Some("pkg/money/")
            );
            assert_eq!(package_prefix(".").as_deref(), Some(""));
            for path in ["../app", "/app", "app/../../x"] {
                assert_eq!(package_prefix(path), None, "{path}");
            }
        }

        #[test]
        fn a_file_in_a_tests_directory_is_a_test_file() {
            for file in [
                "tests/signals.blood",
                "audio/tests/deep/signals.blood",
                "tests/app/signals.blood",
                "pages_tests.blood",
                "app/tests.blood",
                "app/check_spec.blood",
            ] {
                assert!(is_test_file(file), "{file}");
            }
            for file in [
                "signals.blood",
                "app/Tests/signals.blood",
                "app/tests_helper.blood",
            ] {
                assert!(!is_test_file(file), "{file}");
            }
        }

        #[test]
        fn only_a_known_version_line_gives_a_release() {
            assert_eq!(
                release("blood 0.0.28 (#43475fb3, store vintage #b6a0044a)").as_deref(),
                Some("blood 0.0.28 (store vintage #b6a0044a)")
            );
            for version in [
                "blood unrecognized",
                "blood 0.0.28",
                "blood 0.0.28 (store vintage #b6a0044a)",
                "blood 0.0.28 (#43475fb3)",
                "blood 0.0.28-dev (#43475fb3, store vintage #b6a0044a)",
                "blood 0.0.28 (#43475fb3-dirty, store vintage #b6a0044a)",
                "blood 0.0.28 (#43475fb3, store vintage #b6a0044a, debug)",
                "blood 0.0.28 (#43475fb3, store vintage #)",
                "blood 0.0. (#43475fb3, store vintage #b6a0044a)",
            ] {
                assert_eq!(release(version), None, "{version}");
            }
        }

        #[test]
        fn the_two_lists_agree_about_a_signature() {
            let agree = |name, kind, outlined, mapped| lists_agree(name, kind, outlined, mapped);
            for (name, kind, outlined, mapped) in [
                ("p.f", "fn", "pub fn f(a: u64)", "pub fn p.f(a: u64)"),
                (
                    "p.Q.make",
                    "fn",
                    "make(n: u64) -> Q",
                    "fn p.Q.make(n: u64) -> Q",
                ),
                (
                    "p.Q.get_self",
                    "fn",
                    "pub get_self<K, V>( move self, n: u64) -> V",
                    "pub fn p.Q.get_self<K, V>( move q: p.Q<K, Vec<V>>, n: u64) -> V",
                ),
                ("p.Q.with", "fn", "with(self)", "fn p.Q.with(q: view Q)"),
                ("p.N", "const", "const N: u64", "const p.N: u64"),
                (
                    "p.S",
                    "service",
                    "service p.S default Live",
                    "service p.S default p.S.Live",
                ),
                (
                    "p.Eq_for_Q",
                    "impl",
                    "impl std.Eq for Q",
                    "impl std.Eq for p.Q",
                ),
                ("p.S.Live", "layer", "layer Live: S", "layer p.S.Live: S"),
            ] {
                assert!(agree(name, kind, outlined, mapped), "{mapped}");
            }
            for (name, kind, outlined, mapped) in [
                ("p.f", "fn", "pub fn f(a: u64)", "fn p.f(a: u64)"),
                ("p.f", "fn", "fn f() requires a", "fn p.f()"),
                ("p.Q.get", "fn", "get(self)", "fn p.Q.get(r: R)"),
                ("p.Q.get", "fn", "get(self)", "fn p.Q.get(q: Q, n: u64)"),
                (
                    "p.Q.get",
                    "fn",
                    "get(self)",
                    "fn p.Q.get(q: Q = Q { n: 1 })",
                ),
                (
                    "p.Q.get",
                    "fn",
                    "get(self)",
                    "fn p.Q.get(q: Q<u64>, n: Vec<u64>)",
                ),
                (
                    "p.Q.get",
                    "fn",
                    "get(self, n: u64)",
                    "fn p.Q.get(q: Q, n: i64)",
                ),
                ("p.N", "const", "const N: u64", "const p.N: i64"),
                (
                    "p.Eq_for_Q",
                    "impl",
                    "impl std.Eq for Q",
                    "impl std.Eq for p.R",
                ),
            ] {
                assert!(!agree(name, kind, outlined, mapped), "{mapped}");
            }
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
