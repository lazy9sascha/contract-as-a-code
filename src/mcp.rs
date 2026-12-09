use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use caac::candidate::digest;
use caac::checker::{Diagnostic, lint_documents};
use caac::{acceptance_gate, admission, execution_evidence};
use rust_mcp_sdk::mcp_server::{McpServerOptions, ServerHandlerCore, server_runtime};
use rust_mcp_sdk::schema::{
    CallToolRequestParams, CallToolResult, Implementation, InitializeResult,
    NotificationFromClient, ProtocolVersion, RequestFromClient, Result as RpcResult,
    ResultFromServer, RpcError, ServerCapabilities, ServerCapabilitiesTools, TextContent,
};
use rust_mcp_sdk::{McpServer, StdioTransport, ToMcpServerHandlerCore, TransportOptions};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const IMPACT: &str = "caac_impact";
const LINT: &str = "caac_lint";
const EVIDENCE_CHECK: &str = "caac_evidence_check";
const GATE_CHECK: &str = "caac_gate_check";
const ADMIT_CHECK: &str = "caac_admit_check";
const MAX_DOCUMENTS: usize = 8;
const MAX_LABEL_CHARS: usize = 128;
const MAX_MARKDOWN_BYTES: usize = 256 * 1024;
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Partial,
    Complete,
    Unknown,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Document {
    #[schemars(length(min = 1, max = "MAX_LABEL_CHARS"))]
    name: String,
    #[schemars(description = "Inline Markdown with a maximum of 256 KiB when encoded as UTF-8.")]
    markdown: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LintRequest {
    #[schemars(description = "Caller-declared scope of the selected documents.")]
    scope: Scope,
    #[schemars(length(min = 1, max = "MAX_DOCUMENTS"))]
    documents: Vec<Document>,
}

#[derive(Serialize, JsonSchema)]
struct DocumentHash {
    name: String,
    #[schemars(regex(pattern = "^[0-9a-f]{64}$"))]
    sha256: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum LintVerdict {
    Passed,
    Failed,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum SemanticReview {
    Pending,
}

#[derive(Serialize, JsonSchema)]
struct LintResponse {
    scope: Scope,
    documents: Vec<DocumentHash>,
    lint: LintVerdict,
    diagnostics: Vec<Diagnostic>,
    semantic_review: SemanticReview,
}

impl LintRequest {
    fn lint(self) -> Result<LintResponse, &'static str> {
        if !(1..=MAX_DOCUMENTS).contains(&self.documents.len()) {
            return Err("Provide between one and eight documents.");
        }
        let mut names = HashSet::new();
        for document in &self.documents {
            if document.name.trim().is_empty() || document.name.chars().count() > MAX_LABEL_CHARS {
                return Err("Use nonblank document names of at most 128 Unicode characters.");
            }
            if !names.insert(document.name.as_str()) {
                return Err("Document names must be unique.");
            }
            if document.markdown.len() > MAX_MARKDOWN_BYTES {
                return Err("Each Markdown document must use at most 256 KiB in UTF-8.");
            }
        }
        let diagnostics = lint_documents(
            self.documents
                .iter()
                .map(|doc| (doc.name.as_str(), doc.markdown.as_str())),
        );
        let lint = if diagnostics.is_empty() {
            LintVerdict::Passed
        } else {
            LintVerdict::Failed
        };
        let documents = self
            .documents
            .into_iter()
            .map(|doc| DocumentHash {
                name: doc.name,
                sha256: digest(doc.markdown.as_bytes()),
            })
            .collect();
        Ok(LintResponse {
            scope: self.scope,
            documents,
            lint,
            diagnostics,
            semantic_review: SemanticReview::Pending,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImpactRequest {
    root: Option<String>,
    base: String,
    head: Option<String>,
    #[schemars(length(min = 1))]
    bindings: Vec<String>,
}

impl ImpactRequest {
    fn analyze(self) -> Result<caac::impact::Report, String> {
        caac::impact::analyze(
            path(self.root.as_deref().unwrap_or("."))?,
            &self.base,
            self.head.as_deref(),
            &self.bindings,
        )
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EvidenceRequest {
    root: Option<String>,
    binding: String,
    out: String,
}

impl EvidenceRequest {
    fn check(self) -> Result<execution_evidence::CheckReport, String> {
        path(&self.binding)?;
        execution_evidence::check(
            path(self.root.as_deref().unwrap_or("."))?,
            &self.binding,
            path(&self.out)?,
        )
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GateRequest {
    root: Option<String>,
    manifest: String,
    evidence_run: String,
}

impl GateRequest {
    fn check(self) -> Result<acceptance_gate::Report, String> {
        acceptance_gate::check(
            path(self.root.as_deref().unwrap_or("."))?,
            path(&self.manifest)?,
            path(&self.evidence_run)?,
        )
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AdmitRequest {
    root: Option<String>,
    request: String,
    manifest: String,
    evidence_run: String,
    journal: Option<String>,
}

impl AdmitRequest {
    fn check(self) -> Result<admission::Report, String> {
        admission::check(
            path(self.root.as_deref().unwrap_or("."))?,
            path(&self.request)?,
            path(&self.manifest)?,
            path(&self.evidence_run)?,
            self.journal.as_deref().map(path).transpose()?,
        )
    }
}

fn path(value: &str) -> Result<&Path, String> {
    if value.is_empty() || value.contains('\0') {
        return Err("Provide a nonempty path without NUL bytes.".into());
    }
    Ok(Path::new(value))
}

struct VerificationService {
    tool_catalog: RpcResult,
}

fn tool<Input: JsonSchema>(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema_for!(Input),
        "annotations": {"readOnlyHint": true, "openWorldHint": false},
    })
}

impl VerificationService {
    fn new() -> Self {
        let mut lint = tool::<LintRequest>(
            LINT,
            "Lint syntax and clause references in selected Markdown. Scope is caller-declared.",
        );
        lint["outputSchema"] = json!(schema_for!(LintResponse));
        let tools = vec![
            lint,
            tool::<EvidenceRequest>(
                EVIDENCE_CHECK,
                "Check a recorded execution receipt against the current checkout.",
            ),
            tool::<GateRequest>(
                GATE_CHECK,
                "Check the four independent acceptance gates for one revision.",
            ),
            tool::<AdmitRequest>(
                ADMIT_CHECK,
                "Check bounded admission and read an optional recovery journal.",
            ),
            tool::<ImpactRequest>(
                IMPACT,
                "Map changed checkout paths to bound contract cases.",
            ),
        ];
        Self {
            tool_catalog: RpcResult {
                meta: None,
                extra: Some(
                    [("tools".to_owned(), Value::Array(tools))]
                        .into_iter()
                        .collect(),
                ),
            },
        }
    }
}

#[async_trait]
impl ServerHandlerCore for VerificationService {
    async fn handle_request(
        &self,
        request: RequestFromClient,
        runtime: Arc<dyn McpServer>,
    ) -> Result<ResultFromServer, RpcError> {
        match request {
            RequestFromClient::InitializeRequest(params) => {
                let mut details = runtime.server_info().clone();
                if params.protocol_version == ProtocolVersion::V2025_06_18.to_string() {
                    details.protocol_version = params.protocol_version;
                }
                Ok(details.into())
            }
            RequestFromClient::ListToolsRequest(_) => Ok(self.tool_catalog.clone().into()),
            RequestFromClient::CallToolRequest(params) => call_tool(params).map(Into::into),
            RequestFromClient::PingRequest(_) => Ok(RpcResult {
                meta: None,
                extra: None,
            }
            .into()),
            _ => Err(RpcError::method_not_found()),
        }
    }

    async fn handle_notification(
        &self,
        _: NotificationFromClient,
        _: Arc<dyn McpServer>,
    ) -> Result<(), RpcError> {
        Ok(())
    }

    async fn handle_error(&self, _: &RpcError, _: Arc<dyn McpServer>) -> Result<(), RpcError> {
        Ok(())
    }
}

fn call_tool(params: CallToolRequestParams) -> Result<CallToolResult, RpcError> {
    let arguments = Value::Object(params.arguments.unwrap_or_default());
    match params.name.as_str() {
        LINT => run_tool(arguments, |request: LintRequest| {
            request.lint().map_err(str::to_owned)
        }),
        IMPACT => run_tool(arguments, ImpactRequest::analyze),
        EVIDENCE_CHECK => run_tool(arguments, EvidenceRequest::check),
        GATE_CHECK => run_tool(arguments, GateRequest::check),
        ADMIT_CHECK => run_tool(arguments, AdmitRequest::check),
        _ => Err(RpcError::invalid_params().with_message("Unknown tool.".to_owned())),
    }
}

fn run_tool<Input: DeserializeOwned, Report: Serialize>(
    arguments: Value,
    check: impl FnOnce(Input) -> Result<Report, String>,
) -> Result<CallToolResult, RpcError> {
    let report = serde_json::from_value(arguments)
        .map_err(|error| format!("Invalid tool arguments: {error}"))
        .and_then(check);
    let structured = match report {
        Ok(report) => match serde_json::to_value(report) {
            Ok(Value::Object(object)) => object,
            _ => {
                return Err(RpcError::internal_error()
                    .with_message("Could not encode verification result.".to_owned()));
            }
        },
        Err(message) => {
            return Ok(CallToolResult {
                content: vec![TextContent::new(message, None, None).into()],
                is_error: Some(true),
                meta: None,
                structured_content: None,
            });
        }
    };
    let text = serde_json::to_string(&structured).map_err(|_| {
        RpcError::internal_error().with_message("Could not encode verification result.".to_owned())
    })?;
    Ok(CallToolResult {
        content: vec![TextContent::new(text, None, None).into()],
        is_error: Some(false),
        meta: None,
        structured_content: Some(structured),
    })
}

pub fn serve_stdio() -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(async {
            let transport = StdioTransport::new(TransportOptions {
                max_line_length: MAX_FRAME_BYTES,
                channel_capacity: 1,
                ..Default::default()
            })
            .map_err(|error| error.to_string())?;
            let server = server_runtime::create_server(McpServerOptions {
                transport,
                handler: VerificationService::new().to_mcp_server_handler(),
                server_details: InitializeResult {
                    capabilities: ServerCapabilities {
                        tools: Some(ServerCapabilitiesTools { list_changed: None }),
                        ..Default::default()
                    },
                    instructions: None,
                    meta: None,
                    protocol_version: ProtocolVersion::V2025_11_25.into(),
                    server_info: Implementation {
                        name: "caac".to_owned(),
                        version: env!("CARGO_PKG_VERSION").to_owned(),
                        title: None,
                        description: None,
                        icons: Vec::new(),
                        website_url: None,
                    },
                },
                task_store: None,
                client_task_store: None,
                message_observer: None,
            });
            server.start().await.map_err(|error| error.to_string())
        })
}
