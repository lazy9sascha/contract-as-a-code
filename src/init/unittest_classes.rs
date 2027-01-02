use std::{collections::HashMap, ops::Range};
use tree_sitter::{Node, Parser};

const TEST_CASE_NAMES: [&str; 2] = ["TestCase", "IsolatedAsyncioTestCase"];

#[derive(Clone, PartialEq)]
enum Lineage {
    TestCase,
    Unknown(String),
    NotTestCase,
}

struct Class {
    name: String,
    bytes: Range<usize>,
    lineage: Lineage,
    conditional: bool,
    disabled: bool,
}

pub(super) struct ModuleClass {
    pub name: String,
    pub bytes: Range<usize>,
    pub test_case: Result<bool, String>,
}

#[derive(PartialEq)]
enum Binding {
    Module(String),
    Imported { module: String, name: String },
    Class { start: usize, lineage: Lineage },
    Value,
    Deleted,
    Conditional,
}

struct Reader<'a> {
    source: &'a str,
    bindings: HashMap<String, Binding>,
    star_import: Option<String>,
    classes: Vec<Class>,
}

pub(super) fn module_classes(source: &[u8]) -> Result<Vec<ModuleClass>, String> {
    let source = std::str::from_utf8(source).map_err(|e| e.to_string())?;
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or("Cannot parse the selected test file")?;
    let mut reader = Reader {
        source,
        bindings: HashMap::new(),
        star_import: None,
        classes: Vec::new(),
    };
    reader.visit(tree.root_node(), false);
    Ok(reader
        .classes
        .iter()
        .map(|class| ModuleClass {
            name: class.name.clone(),
            bytes: class.bytes.clone(),
            test_case: reader.test_case(class),
        })
        .collect())
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

impl Reader<'_> {
    fn text(&self, node: Node<'_>) -> &str {
        &self.source[node.byte_range()]
    }

    fn test_case(&self, class: &Class) -> Result<bool, String> {
        match &class.lineage {
            Lineage::NotTestCase => Ok(false),
            Lineage::Unknown(reason) => Err(reason.clone()),
            Lineage::TestCase if class.conditional => {
                Err("the class is in conditional code".into())
            }
            Lineage::TestCase if class.disabled => Err("the class sets `__test__ = False`".into()),
            Lineage::TestCase => match self.bindings.get(&class.name) {
                Some(Binding::Class { start, .. }) if *start == class.bytes.start => Ok(true),
                _ => Err("the file deletes or replaces the class name later".into()),
            },
        }
    }

    fn bind(&mut self, name: String, binding: Binding, conditional: bool) {
        let binding = if conditional && self.bindings.get(&name) != Some(&binding) {
            Binding::Conditional
        } else {
            binding
        };
        self.bindings.insert(name, binding);
    }

    fn names(&self, target: Node<'_>) -> Vec<String> {
        match target.kind() {
            "identifier" => vec![self.text(target).to_owned()],
            "attribute" | "subscript" => Vec::new(),
            _ => children(target)
                .into_iter()
                .flat_map(|child| self.names(child))
                .collect(),
        }
    }

    fn disabled(&self, class: Node<'_>) -> bool {
        class
            .child_by_field_name("body")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter(|statement| statement.kind() == "expression_statement")
            .flat_map(children)
            .filter(|expression| {
                expression
                    .child_by_field_name("left")
                    .is_some_and(|left| self.text(left) == "__test__")
            })
            .filter_map(|expression| expression.child_by_field_name("right"))
            .next_back()
            .is_some_and(|value| value.kind() == "false")
    }

    fn visit(&mut self, node: Node<'_>, conditional: bool) {
        match node.kind() {
            "import_statement" => self.import(node, conditional),
            "import_from_statement" => self.import_from(node, conditional),
            "class_definition" => self.class(node, conditional),
            "function_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.bind(self.text(name).to_owned(), Binding::Value, conditional);
                }
            }
            "decorated_definition" => {
                if let Some(definition) = node.child_by_field_name("definition") {
                    self.visit(definition, conditional);
                }
            }
            "assignment" => {
                if let (Some(left), Some(right)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ) {
                    self.visit(right, conditional);
                    for name in self.names(left) {
                        self.bind(name, Binding::Value, conditional);
                    }
                }
            }
            "delete_statement" => {
                for name in self.names(node) {
                    self.bind(name, Binding::Deleted, conditional);
                }
            }
            kind => {
                let conditional = conditional || !matches!(kind, "module" | "expression_statement");
                for child in children(node) {
                    self.visit(child, conditional);
                }
            }
        }
    }

    fn imported_name(&self, node: Node<'_>) -> (String, Option<String>) {
        match (
            node.child_by_field_name("name"),
            node.child_by_field_name("alias"),
        ) {
            (Some(name), Some(alias)) => (
                self.text(name).to_owned(),
                Some(self.text(alias).to_owned()),
            ),
            _ => (self.text(node).to_owned(), None),
        }
    }

    fn import(&mut self, node: Node<'_>, conditional: bool) {
        for item in node.children_by_field_name("name", &mut node.walk()) {
            let (module, alias) = self.imported_name(item);
            match alias {
                Some(alias) => self.bind(alias, Binding::Module(module), conditional),
                None => {
                    let package = module.split('.').next().unwrap_or_default().to_owned();
                    self.bind(package.clone(), Binding::Module(package), conditional);
                }
            }
        }
    }

    fn import_from(&mut self, node: Node<'_>, conditional: bool) {
        let Some(module) = node.child_by_field_name("module_name") else {
            return;
        };
        let module = self.text(module).to_owned();
        if children(node)
            .iter()
            .any(|child| child.kind() == "wildcard_import")
        {
            if module == "unittest" {
                for name in TEST_CASE_NAMES {
                    let binding = Binding::Imported {
                        module: module.clone(),
                        name: name.to_owned(),
                    };
                    self.bind(name.to_owned(), binding, conditional);
                }
            } else {
                self.star_import = Some(module);
            }
            return;
        }
        for item in node.children_by_field_name("name", &mut node.walk()) {
            let (name, alias) = self.imported_name(item);
            let local = alias.unwrap_or_else(|| name.clone());
            let binding = Binding::Imported {
                module: module.clone(),
                name,
            };
            self.bind(local, binding, conditional);
        }
    }

    fn class(&mut self, node: Node<'_>, conditional: bool) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let name = self.text(name).to_owned();
        let bases: Vec<_> = node
            .child_by_field_name("superclasses")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter(|base| !matches!(base.kind(), "keyword_argument" | "comment"))
            .map(|base| self.base(base))
            .collect();
        let lineage = if bases.contains(&Lineage::TestCase) {
            Lineage::TestCase
        } else {
            bases
                .into_iter()
                .find(|base| matches!(base, Lineage::Unknown(_)))
                .unwrap_or(Lineage::NotTestCase)
        };
        let binding = Binding::Class {
            start: node.start_byte(),
            lineage: lineage.clone(),
        };
        self.bind(name.clone(), binding, conditional);
        self.classes.push(Class {
            name,
            bytes: node.byte_range(),
            lineage,
            conditional,
            disabled: self.disabled(node),
        });
    }

    fn base(&self, node: Node<'_>) -> Lineage {
        let text = self.text(node);
        if !matches!(node.kind(), "identifier" | "attribute") {
            return Lineage::Unknown(format!("the base `{text}` is not a class name"));
        }
        let (head, member) = match text.split_once('.') {
            Some((head, member)) => (head, Some(member)),
            None => (text, None),
        };
        let from_module = |module: &str, class: &str| {
            if module == "unittest" && TEST_CASE_NAMES.contains(&class) {
                Lineage::TestCase
            } else {
                Lineage::Unknown(format!("the base `{text}` comes from module `{module}`"))
            }
        };
        let qualified = |module: String| {
            let full = format!("{module}.{}", member.unwrap_or_default());
            let (module, class) = full.rsplit_once('.').unwrap_or_default();
            from_module(module, class)
        };
        match (self.bindings.get(head), member) {
            (Some(Binding::Class { lineage, .. }), None) => lineage.clone(),
            (Some(Binding::Imported { module, name }), None) => from_module(module, name),
            (Some(Binding::Imported { module, name }), Some(_)) => {
                qualified(format!("{module}.{name}"))
            }
            (Some(Binding::Module(module)), Some(_)) => qualified(module.clone()),
            (Some(Binding::Conditional), _) => {
                Lineage::Unknown(format!("conditional code binds the name `{head}`"))
            }
            (Some(Binding::Deleted), _) => {
                Lineage::Unknown(format!("the file deletes the name `{head}`"))
            }
            (Some(_), _) => Lineage::Unknown(format!(
                "the base `{text}` is not a class that this file declares or imports"
            )),
            (None, _) => match (&self.star_import, member) {
                (Some(module), _) => Lineage::Unknown(format!(
                    "the base `{text}` can come from `from {module} import *`"
                )),
                (None, Some(_)) if head == "unittest" => qualified(head.to_owned()),
                (None, None) if TEST_CASE_NAMES.contains(&text) => Lineage::TestCase,
                (None, _) => Lineage::NotTestCase,
            },
        }
    }
}
