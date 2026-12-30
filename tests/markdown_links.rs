#[path = "support/fixture_command.rs"]
mod fixture;

use comrak::{Arena, Options, nodes::NodeValue, parse_document};
use fixture::fixture_command;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
};

// AGENTS.md must inherit the workspace instructions, which live above this repository.
const OUTSIDE_LINKS: &[(&str, &str)] = &[("AGENTS.md", "../AGENTS.md")];

#[derive(Default)]
struct Document {
    links: Vec<(usize, String)>,
    anchors: BTreeSet<String>,
}

fn document(markdown: &str) -> Document {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.footnotes = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.front_matter_delimiter = Some("---".into());
    let arena = Arena::new();
    let mut found = Document::default();
    let mut slugs = HashMap::new();
    for node in parse_document(&arena, markdown, &options).descendants() {
        let data = node.data();
        match &data.value {
            NodeValue::Link(link) | NodeValue::Image(link) => {
                found
                    .links
                    .push((data.sourcepos.start.line, link.url.clone()));
            }
            NodeValue::Heading(_) => {
                let mut title = String::new();
                for part in node.descendants() {
                    if part
                        .ancestors()
                        .any(|parent| matches!(parent.data().value, NodeValue::Image(_)))
                    {
                        continue;
                    }
                    match &part.data().value {
                        NodeValue::Text(text) => title.push_str(text),
                        NodeValue::Code(code) => title.push_str(&code.literal),
                        NodeValue::SoftBreak | NodeValue::LineBreak => title.push(' '),
                        _ => {}
                    }
                }
                found.anchors.insert(unique_slug(&title, &mut slugs));
            }
            NodeValue::HtmlBlock(html) => explicit_ids(&html.literal, &mut found.anchors),
            NodeValue::HtmlInline(html) => explicit_ids(html, &mut found.anchors),
            _ => {}
        }
    }
    found
}

fn unique_slug(title: &str, seen: &mut HashMap<String, usize>) -> String {
    let base: String = title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect();
    let mut slug = base.clone();
    while seen.contains_key(&slug) {
        let count = seen.entry(base.clone()).or_default();
        *count += 1;
        slug = format!("{base}-{count}");
    }
    seen.insert(slug.clone(), 0);
    slug
}

fn explicit_ids(mut html: &str, anchors: &mut BTreeSet<String>) {
    let mut visible = String::new();
    while let Some((before, comment)) = html.split_once("<!--") {
        visible.push_str(before);
        html = comment.split_once("-->").map_or("", |(_, after)| after);
    }
    visible.push_str(html);
    for tag in visible.split('<') {
        let tag = tag.split('>').next().unwrap_or_default();
        let mut words = tag.split_ascii_whitespace();
        let element = words.next().unwrap_or_default();
        for word in words {
            let Some((attribute, value)) = word.split_once('=') else {
                continue;
            };
            if attribute == "id" || (attribute == "name" && element == "a") {
                anchors.insert(value.trim_matches(['"', '\'', '/']).to_owned());
            }
        }
    }
}

fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(escaped.unwrap_or(byte));
        rest = &tail[if escaped.is_some() { 2 } else { 0 }..];
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn is_external(url: &str) -> bool {
    url.starts_with("//")
        || url.split_once(':').is_some_and(|(scheme, _)| {
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        })
}

fn resolve(source: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        parts.extend(source.split('/'));
        parts.pop();
    }
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn walk(root: &Path, directory: &str, files: &mut BTreeSet<String>) {
    for entry in fs::read_dir(root.join(directory)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().expect("UTF-8 file name");
        if name == ".git" || (directory.is_empty() && name == "target") {
            continue;
        }
        let path = if directory.is_empty() {
            name
        } else {
            format!("{directory}/{name}")
        };
        if entry.file_type().unwrap().is_dir() {
            walk(root, &path, files);
        } else {
            files.insert(path);
        }
    }
}

fn repository_files(root: &Path) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    if !root.join(".git").exists() {
        walk(root, "", &mut files);
        return files;
    }
    let output = fixture_command("git")
        .current_dir(root)
        .args(["ls-files", "-z"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .expect("UTF-8 file names")
        .split_terminator('\0')
        .filter(|path| root.join(path).exists())
        .map(str::to_owned)
        .collect()
}

fn broken_links(root: &Path) -> Vec<String> {
    let files = repository_files(root);
    let mut directories = BTreeSet::from([""]);
    for file in &files {
        directories.extend(file.match_indices('/').map(|(end, _)| &file[..end]));
    }
    let documents: HashMap<&str, Document> = files
        .iter()
        .filter(|path| path.ends_with(".md"))
        .map(|path| {
            let text = fs::read_to_string(root.join(path)).unwrap();
            (path.as_str(), document(&text))
        })
        .collect();

    let mut problems = Vec::new();
    for (&source, found) in &documents {
        for (line, url) in &found.links {
            if is_external(url) || OUTSIDE_LINKS.contains(&(source, url.as_str())) {
                continue;
            }
            let (path, fragment) = url.split_once('#').unwrap_or((url, ""));
            let path = percent_decode(path.split('?').next().unwrap_or_default());
            let target = if path.is_empty() {
                Some(source.to_owned())
            } else {
                resolve(source, &path)
            };
            let problem = match target {
                None => Some("leaves the repository"),
                Some(target)
                    if !files.contains(&target) && !directories.contains(target.as_str()) =>
                {
                    Some("has no tracked target")
                }
                Some(target) => documents
                    .get(target.as_str())
                    .filter(|_| !fragment.is_empty())
                    .filter(|to| !to.anchors.contains(&percent_decode(fragment)))
                    .map(|_| "has no matching anchor"),
            };
            if let Some(problem) = problem {
                problems.push(format!("{source}:{line}: {url} {problem}"));
            }
        }
    }
    problems.sort();
    problems
}

fn repository(files: &[(&str, &str)]) -> tempfile::TempDir {
    let temporary = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = temporary.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    temporary
}

#[test]
fn repository_markdown_links_resolve() {
    let problems = broken_links(Path::new(env!("CARGO_MANIFEST_DIR")));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn valid_targets_and_anchors_are_accepted() {
    let root = repository(&[
        (
            "docs/a.md",
            "# A `b_c`: d, e!\n## Same\n## Same\n## 한글 제목\n<a id=\"explicit\"></a>\n\n\
             [1](#a-b_c-d-e) [2](#same-1) [3](#explicit) [4](#%ED%95%9C%EA%B8%80-%EC%A0%9C%EB%AA%A9)\n\
             [5](../src) [6](<with space.txt>) [7][ref] ![8](../src/lib.rs#L1)\n\
             [9](https://example.invalid/missing) [10](mailto:a@example.invalid)\n\n\
             [ref]: /src/lib.rs\n",
        ),
        ("docs/with space.txt", ""),
        ("src/lib.rs", ""),
    ]);
    assert_eq!(broken_links(root.path()), Vec::<String>::new());
}

#[test]
fn missing_files_anchors_and_outside_targets_are_reported() {
    let root = repository(&[(
        "a.md",
        "# Title\n[file](missing.md)\n![image](missing.png)\n[anchor](#missing)\n\
         [duplicate](a.md#title-1)\n[outside](../a.md)\n[reference][ref]\n\n[ref]: gone.md\n",
    )]);
    assert_eq!(
        broken_links(root.path()),
        [
            "a.md:2: missing.md has no tracked target",
            "a.md:3: missing.png has no tracked target",
            "a.md:4: #missing has no matching anchor",
            "a.md:5: a.md#title-1 has no matching anchor",
            "a.md:6: ../a.md leaves the repository",
            "a.md:7: gone.md has no tracked target",
        ]
    );
}

#[test]
fn ids_in_html_comments_are_not_anchors() {
    let root = repository(&[(
        "a.md",
        "<!-- <a id=\"block\"></a> --> <a id=\"beside-block\"></a>\n\n\
         <!--\n<a id=\"lines\"></a>\n-->\n\n\
         text <!-- <a id=\"inline\"></a> --> <a id=\"beside-inline\"></a>\n\n\
         [1](#block)\n[2](#lines)\n[3](#inline)\n[4](#beside-block)\n[5](#beside-inline)\n",
    )]);
    assert_eq!(
        broken_links(root.path()),
        [
            "a.md:10: #lines has no matching anchor",
            "a.md:11: #inline has no matching anchor",
            "a.md:9: #block has no matching anchor",
        ]
    );
}

#[test]
fn links_in_code_are_ignored() {
    let root = repository(&[(
        "a.md",
        "```md\n[fenced](missing.md)\n```\n\n    [indented](missing.md)\n\n`[inline](missing.md)`\n",
    )]);
    assert_eq!(broken_links(root.path()), Vec::<String>::new());
}

#[test]
fn an_untracked_target_is_missing_in_a_checkout() {
    let root = repository(&[("a.md", "[draft](draft/b.md)\n"), ("draft/b.md", "")]);
    for args in [&["init", "-q", "--template="][..], &["add", "a.md"]] {
        let output = fixture_command("git")
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    assert_eq!(
        broken_links(root.path()),
        ["a.md:1: draft/b.md has no tracked target"]
    );
}
