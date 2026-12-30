use serde_json::{Value, json};

const DRAFT: &str = include_str!("../docs/design/controlled-english.json");
const GUIDE: &str = include_str!("../docs/design/controlled-english.md");
const ROADMAP: &str = include_str!("../docs/ROADMAP.json");
const ROADMAP_GUIDE: &str = include_str!("../docs/ROADMAP.md");

const TABLE_HEADER: [&str; 2] = [
    "| Gate | Question | Proposal | Affects | Revision | Status | Decided by | Date |",
    "| --- | --- | --- | --- | --- | --- | --- | --- |",
];

#[derive(Clone)]
struct Documents {
    draft: Value,
    guide: String,
    roadmap: Value,
    roadmap_guide: String,
}

fn documents() -> Documents {
    Documents {
        draft: serde_json::from_str(DRAFT).unwrap(),
        guide: GUIDE.to_owned(),
        roadmap: serde_json::from_str(ROADMAP).unwrap(),
        roadmap_guide: ROADMAP_GUIDE.to_owned(),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("missing {key}"))
}

fn is_date(date: &str) -> bool {
    let parts: Vec<&str> = date.split('-').collect();
    let [year, month, day] = parts[..] else {
        return false;
    };
    if [year.len(), month.len(), day.len()] != [4, 2, 2] {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<u32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => return false,
    };
    (1..=last).contains(&day)
}

fn gate_status<'a>(name: &str, gate: &'a Value) -> Result<&'a str, String> {
    let status = text(gate, "status").map_err(|error| format!("{name}: {error}"))?;
    match status {
        "pending" => {
            if gate.get("decided_by").is_some() || gate.get("decided_on").is_some() {
                return Err(format!("{name}: pending gate has a decision record"));
            }
        }
        "accepted" | "rejected" => {
            if gate["decided_by"] != "owner" {
                return Err(format!("{name}: decided_by must be the owner role"));
            }
            if !gate["decided_on"].as_str().is_some_and(is_date) {
                return Err(format!("{name}: decided_on must be a YYYY-MM-DD date"));
            }
        }
        _ => return Err(format!("{name}: unknown status {status}")),
    }
    Ok(status)
}

fn gate_table(draft: &Value) -> String {
    let cell = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let status = |gate: &Value| format!("`{}`", cell(&gate["status"]));
    let owner = &draft["owner_acceptance"];
    let mut rows = vec![[
        "Owner acceptance".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        cell(&owner["revision"]),
        status(owner),
        cell(&owner["decided_by"]),
        cell(&owner["decided_on"]),
    ]];
    for decision in draft["decisions"].as_array().into_iter().flatten() {
        let affects: Vec<String> = decision["affects"]
            .as_array()
            .into_iter()
            .flatten()
            .map(cell)
            .collect();
        rows.push([
            cell(&decision["id"]),
            cell(&decision["question"]),
            cell(&decision["proposal"]),
            affects.join(", "),
            String::new(),
            status(decision),
            cell(&decision["decided_by"]),
            cell(&decision["decided_on"]),
        ]);
    }
    TABLE_HEADER
        .map(str::to_owned)
        .into_iter()
        .chain(rows.iter().map(|row| format!("| {} |", row.join(" | "))))
        .collect::<Vec<_>>()
        .join("\n")
}

fn guide_table(guide: &str) -> Result<String, String> {
    let (_, rest) = guide
        .split_once("\n## Decision gates\n")
        .ok_or("missing Decision gates section")?;
    let section = rest
        .split_once("\n## ")
        .map_or(rest, |(section, _)| section);
    Ok(section
        .lines()
        .filter(|line| line.starts_with('|'))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn validate(documents: &Documents) -> Result<(), String> {
    let Documents {
        draft,
        guide,
        roadmap,
        roadmap_guide,
    } = documents;
    let revision = text(&draft["ir"], "revision")?;
    let owner = &draft["owner_acceptance"];
    let owner_status = gate_status("owner acceptance", owner)?;
    if text(owner, "revision")? != revision {
        return Err("owner acceptance revision differs from the draft revision".to_owned());
    }

    let decisions = draft["decisions"].as_array().ok_or("missing decisions")?;
    let mut ids = Vec::new();
    for decision in decisions {
        let id = text(decision, "id")?;
        if ids.contains(&id) {
            return Err(format!("{id}: duplicate decision"));
        }
        ids.push(id);
        let status = gate_status(id, decision)?;
        text(decision, "question")?;
        text(decision, "proposal")?;
        let affects = decision["affects"].as_array().filter(|a| !a.is_empty());
        for path in affects.ok_or_else(|| format!("{id}: missing affects"))? {
            let pointer = path.as_str().map(|p| format!("/{}", p.replace('.', "/")));
            if pointer.and_then(|p| draft.pointer(&p)).is_none() {
                return Err(format!("{id}: affects unknown field {path}"));
            }
        }
        if owner_status == "accepted" && status != "accepted" {
            return Err(format!("owner acceptance requires accepted {id}"));
        }
    }
    if !ids.contains(&"INC-002") {
        return Err("missing decision INC-002".to_owned());
    }

    let summary = text(draft, "status")?;
    let example = text(draft, "example_markdown")?;
    if !summary.contains(&format!("Owner acceptance is {owner_status}."))
        || !example.contains(&format!("Owner acceptance: {owner_status}."))
    {
        return Err("prose disagrees with owner acceptance status".to_owned());
    }
    for field in [summary, example, text(draft, "gate_rule")?] {
        if !guide.contains(field) {
            return Err("Markdown prose differs from JSON".to_owned());
        }
    }
    if guide_table(guide)? != gate_table(draft) {
        return Err("Markdown decision table differs from JSON".to_owned());
    }

    if owner_status != "accepted" {
        let milestone = text(&roadmap["milestones"]["0.17.0"], "status")?;
        let row = roadmap_guide
            .lines()
            .find(|line| line.starts_with("| [0.17.0 "))
            .ok_or("missing roadmap row 0.17.0")?;
        let cell = row.trim_end_matches(['|', ' ']).rsplit('|').next();
        if !["planned", "in progress"].contains(&milestone)
            || !cell.is_some_and(|cell| cell.trim().eq_ignore_ascii_case(milestone))
        {
            return Err("roadmap 0.17.0 advanced while a gate is open".to_owned());
        }
    }
    Ok(())
}

fn mirror(documents: &mut Documents) {
    let table = guide_table(&documents.guide).unwrap();
    documents.guide = documents
        .guide
        .replace(&table, &gate_table(&documents.draft));
}

fn resolve(documents: &mut Documents, owner: &str, decision: &str) {
    for (pointer, status) in [("/owner_acceptance", owner), ("/decisions/0", decision)] {
        let gate = documents.draft.pointer_mut(pointer).unwrap();
        gate["status"] = json!(status);
        if status != "pending" {
            gate["decided_by"] = json!("owner");
            gate["decided_on"] = json!("2000-02-29");
        }
    }
    for (key, before, after) in [
        ("status", "Owner acceptance is ", "."),
        ("example_markdown", "Owner acceptance: ", "."),
    ] {
        let old = documents.draft[key].as_str().unwrap().to_owned();
        let new = old.replace(
            &format!("{before}pending{after}"),
            &format!("{before}{owner}{after}"),
        );
        documents.guide = documents.guide.replace(&old, &new);
        documents.draft[key] = json!(new);
    }
    mirror(documents);
}

#[track_caller]
fn rejects(documents: &Documents, expected: &str) {
    let error = validate(documents).expect_err(expected);
    assert!(error.contains(expected), "{error:?} lacks {expected:?}");
}

#[test]
fn repository_gates_are_consistent() {
    validate(&documents()).unwrap();
}

#[test]
fn missing_or_unknown_status_fails() {
    for pointer in ["/owner_acceptance", "/decisions/0"] {
        let mut missing = documents();
        let gate = missing.draft.pointer_mut(pointer).unwrap();
        gate.as_object_mut().unwrap().remove("status");
        rejects(&missing, "missing status");

        let mut unknown = documents();
        unknown.draft.pointer_mut(pointer).unwrap()["status"] = json!("approved");
        mirror(&mut unknown);
        rejects(&unknown, "unknown status approved");
    }
}

#[test]
fn markdown_and_json_disagreement_fails() {
    let mut table = documents();
    table.guide = table.guide.replacen("`pending`", "`rejected`", 1);
    rejects(&table, "decision table differs");

    let mut question = documents();
    question.draft["decisions"][0]["question"] = json!("Another question?");
    rejects(&question, "decision table differs");

    let mut prose = documents();
    prose.draft["gate_rule"] = json!("Any role can decide.");
    rejects(&prose, "prose differs");

    let mut summary = documents();
    summary.draft["status"] = json!("Owner acceptance is complete.");
    rejects(&summary, "prose disagrees");
}

#[test]
fn incomplete_decisions_fail() {
    let mut removed = documents();
    removed.draft["decisions"] = json!([]);
    mirror(&mut removed);
    rejects(&removed, "missing decision INC-002");

    let mut duplicate = documents();
    let decision = duplicate.draft["decisions"][0].clone();
    duplicate.draft["decisions"] = json!([decision, decision]);
    mirror(&mut duplicate);
    rejects(&duplicate, "duplicate decision");

    let mut dangling = documents();
    dangling.draft["decisions"][0]["affects"] = json!(["ir.missing"]);
    mirror(&mut dangling);
    rejects(&dangling, "affects unknown field");
}

#[test]
fn owner_acceptance_requires_every_accepted_decision() {
    for decision in ["pending", "rejected"] {
        let mut documents = documents();
        resolve(&mut documents, "accepted", decision);
        rejects(&documents, "requires accepted INC-002");
    }
}

#[test]
fn resolved_gates_require_a_role_and_date() {
    for pointer in ["/owner_acceptance", "/decisions/0"] {
        for status in ["accepted", "rejected"] {
            for (key, value, expected) in [
                ("decided_by", None, "owner role"),
                ("decided_by", Some("A. Person"), "owner role"),
                ("decided_on", None, "YYYY-MM-DD"),
                ("decided_on", Some("2001-02-29"), "YYYY-MM-DD"),
                ("decided_on", Some("today"), "YYYY-MM-DD"),
            ] {
                let mut documents = documents();
                resolve(&mut documents, status, status);
                let gate = documents.draft.pointer_mut(pointer).unwrap();
                match value {
                    Some(value) => gate[key] = json!(value),
                    None => {
                        gate.as_object_mut().unwrap().remove(key);
                    }
                }
                mirror(&mut documents);
                rejects(&documents, expected);
            }
        }
    }

    let mut early = documents();
    early.draft["decisions"][0]["decided_by"] = json!("owner");
    mirror(&mut early);
    rejects(&early, "pending gate has a decision record");
}

#[test]
fn acceptance_of_another_revision_fails() {
    let mut documents = documents();
    resolve(&mut documents, "accepted", "accepted");
    documents.draft["ir"]["revision"] = json!("draft-2");
    rejects(&documents, "differs from the draft revision");
}

#[test]
fn release_requires_owner_acceptance() {
    for (owner, decision) in [
        ("pending", "pending"),
        ("pending", "accepted"),
        ("rejected", "accepted"),
    ] {
        let mut open = documents();
        resolve(&mut open, owner, decision);
        validate(&open).unwrap();

        let mut json_only = open.clone();
        json_only.roadmap["milestones"]["0.17.0"]["status"] = json!("released");
        rejects(&json_only, "advanced while a gate is open");

        let mut markdown_only = open.clone();
        markdown_only.roadmap_guide = markdown_only.roadmap_guide.replace(
            "supported clause. | Planned |",
            "supported clause. | Released |",
        );
        rejects(&markdown_only, "advanced while a gate is open");
    }

    let mut accepted = documents();
    resolve(&mut accepted, "accepted", "accepted");
    accepted.roadmap["milestones"]["0.17.0"]["status"] = json!("released");
    validate(&accepted).unwrap();
}
