use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::State;

use crate::domain::types::{AnalysisStreamEvent, CustomAction, RenderMode, RetrievalHit};
use crate::llm::{
    create_provider_with_client, AnalysisPromptRequest, CancellationToken, LlmProvider,
};

use super::state::{resolve_api_key, AppState, InFlightGuard};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAnalysisInput {
    pub request_id: String,
    pub source_text: String,
    pub provider_id: String,
    pub action_id: String,
}

fn build_prompt_request(
    state: &AppState,
    action: &CustomAction,
    source_text: &str,
    hits: &[RetrievalHit],
    cancel: CancellationToken,
) -> AnalysisPromptRequest {
    let (system_prompt, user_prompt) = match action.render_mode {
        RenderMode::Unified3Layer => {
            if let Some(builder) = state.prompt_builder() {
                let assembled = builder.build(source_text, hits);
                let custom = action.system_prompt.trim();
                let sys = if custom.is_empty() {
                    assembled.system_prompt
                } else {
                    format!("{custom}\n\n{}", assembled.system_prompt)
                };
                (sys, assembled.user_prompt)
            } else {
                (
                    action.system_prompt.clone(),
                    format!("Analyze the following English text and return ONLY valid JSON:\n\n{source_text}"),
                )
            }
        }
        RenderMode::CustomHtml => {
            let mut sys = action.system_prompt.clone();
            if !hits.is_empty() {
                sys.push_str("\n\n## Textbook Reference Excerpts");
                for hit in hits {
                    sys.push_str(&format!(
                        "\n- [{} | {}] {}",
                        hit.chapter, hit.section, hit.excerpt
                    ));
                }
            }
            (sys, source_text.trim().to_string())
        }
    };

    let mut req = AnalysisPromptRequest::new(system_prompt, user_prompt);
    req.cancel = cancel;
    req
}

#[tauri::command]
pub async fn run_analysis(
    request: RunAnalysisInput,
    channel: Channel<AnalysisStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let source_text = request.source_text.trim();
    if source_text.is_empty() {
        let msg = "sourceText cannot be empty".to_string();
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "invalid-input".into(),
            message: msg.clone(),
        });
        return Err(msg);
    }

    let cancel = CancellationToken::new();
    state.register_in_flight(&request.request_id, cancel.clone());
    let _guard = InFlightGuard {
        registry: &state.in_flight,
        request_id: request.request_id.clone(),
    };

    if cancel.is_cancelled() {
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "cancelled".into(),
            message: "analysis request cancelled".into(),
        });
        return Ok(());
    }

    let provider = state
        .storage
        .get_provider(&request.provider_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("provider not found: {}", request.provider_id))?;

    let action = state
        .storage
        .get_action(&request.action_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("action not found: {}", request.action_id))?;

    let api_key = resolve_api_key(state.secrets.as_ref(), &provider)?;
    let hits = state.retrieve_context(source_text, 4);
    if cancel.is_cancelled() {
        let _ = channel.send(AnalysisStreamEvent::Failed {
            code: "cancelled".into(),
            message: "analysis request cancelled".into(),
        });
        return Ok(());
    }
    let _ = channel.send(AnalysisStreamEvent::RetrievalReady { hits: hits.clone() });

    let prompt_req = build_prompt_request(&state, &action, source_text, &hits, cancel);
    let http_client = state.http_client().map_err(|err| {
        let _ = channel.send(err.to_failed_event());
        err.to_string()
    })?;
    let client = create_provider_with_client(http_client, &provider, api_key).map_err(|err| {
        let _ = channel.send(err.to_failed_event());
        err.to_string()
    })?;

    client
        .stream_analysis(prompt_req, |event| {
            let _ = channel.send(event);
        })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_analysis(request_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.cancel_in_flight(&request_id);
    Ok(())
}
