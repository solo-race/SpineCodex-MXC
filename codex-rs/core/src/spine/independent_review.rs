//! Fork-owned entry point for a fresh-context native V2 review.

use crate::function_tool::FunctionCallError;
use crate::tools::context::ToolInvocation;
use crate::tools::context::ToolPayload;
use crate::tools::handlers::multi_agents_spec::SpawnAgentToolOptions;
use crate::tools::handlers::multi_agents_v2::SpawnAgentHandler;
use crate::tools::handlers::parse_arguments;
use crate::tools::registry::CoreToolRuntime;
use crate::tools::registry::ToolExecutor;
use codex_tools::ToolName;
use codex_tools::ToolSpec;
use serde::Deserialize;
use serde_json::json;

pub(crate) const NAME: &str = "independent_review";

pub(crate) struct IndependentReviewHandler {
    spawn: SpawnAgentHandler,
}

impl IndependentReviewHandler {
    pub(crate) fn new(hide_agent_metadata: bool) -> Self {
        Self {
            spawn: SpawnAgentHandler::new(
                SpawnAgentToolOptions {
                    expose_agent_type: false,
                    hide_agent_type_model_reasoning: hide_agent_metadata,
                    ..Default::default()
                },
                /*description_override*/ None,
            ),
        }
    }
}

impl ToolExecutor<ToolInvocation> for IndependentReviewHandler {
    fn tool_name(&self) -> ToolName {
        ToolName::plain(NAME)
    }

    fn spec(&self) -> ToolSpec {
        let ToolSpec::Function(mut tool) = self.spawn.spec() else {
            unreachable!("native V2 spawn has a function spec");
        };
        tool.name = NAME.to_string();
        tool.description = "Start a native V2 reviewer without inheriting any parent chat history. Supply a self-contained, read-only review brief: the base and head revisions (or exact diff), scope, and acceptance criteria. Do not include the implementer's conclusions. Returns the reviewer's task_name for existing V2 tools.".to_string();
        if let Some(properties) = tool.parameters.properties.as_mut() {
            properties.retain(|name, _| matches!(name.as_str(), "task_name" | "message"));
        }
        ToolSpec::Function(tool)
    }

    fn handle(&self, mut invocation: ToolInvocation) -> codex_tools::ToolExecutorFuture<'_> {
        Box::pin(async move {
            let ToolPayload::Function { arguments } = &mut invocation.payload else {
                return Err(FunctionCallError::RespondToModel(
                    "independent_review requires function arguments".to_string(),
                ));
            };
            *arguments = spawn_arguments(arguments)?;
            self.spawn.handle(invocation).await
        })
    }
}

impl CoreToolRuntime for IndependentReviewHandler {
    fn matches_kind(&self, payload: &ToolPayload) -> bool {
        matches!(payload, ToolPayload::Function { .. })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewArgs {
    task_name: String,
    message: String,
}

fn spawn_arguments(arguments: &str) -> Result<String, FunctionCallError> {
    let args: ReviewArgs = parse_arguments(arguments)?;
    // Keep the brief opaque: the native handler owns plaintext/ciphertext handling.
    Ok(json!({
        "task_name": args.task_name,
        "message": args.message,
        "fork_turns": "none",
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_schema_exposes_only_the_brief_and_task_name() {
        let ToolSpec::Function(tool) = IndependentReviewHandler::new(false).spec() else {
            panic!("review should be a function tool");
        };
        let fields = tool.parameters.properties.expect("function fields");
        assert_eq!(
            fields.keys().map(String::as_str).collect::<Vec<_>>(),
            ["message", "task_name"]
        );
        assert_eq!(fields["message"].encrypted, Some(true));
    }

    #[test]
    fn review_forces_a_fresh_fork_without_rewriting_the_brief() {
        let input = json!({"message": "review from base to head", "task_name": "review"});
        let args = spawn_arguments(&input.to_string()).expect("review args");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&args).expect("JSON"),
            json!({"message": "review from base to head", "task_name": "review", "fork_turns": "none"})
        );
    }

    #[test]
    fn review_rejects_a_fork_override() {
        assert!(
            spawn_arguments(
                &json!({"message": "review", "task_name": "review", "fork_turns": "all"})
                    .to_string()
            )
            .is_err()
        );
    }
}
