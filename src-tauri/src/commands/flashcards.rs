use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::storage::{
    CreateFlashcardInput, FlashcardEntry, FlashcardQueueSummary, FlashcardReviewItem,
    FlashcardSettings, FlashcardStatus, FsrsRating, ReviewReceipt, SubmitFlashcardReviewResult,
};

use super::flashcard_import::{
    bulk_create_flashcards_inner, quick_create_flashcard_inner, BulkCreateFlashcardsResult,
    QuickCreateFlashcardInput, QuickCreateFlashcardResult,
};
use super::state::AppState;

pub const FLASHCARD_REVIEW_WINDOW_LABEL: &str = "flashcard-review";
pub const FLASHCARDS_UPDATED_EVENT: &str = "flashcards://updated";

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn emit_flashcards_updated(app: &AppHandle, action: &str, card_id: Option<&str>) {
    let _ = app.emit(
        FLASHCARDS_UPDATED_EVENT,
        serde_json::json!({
            "action": action,
            "cardId": card_id,
        }),
    );
}

#[tauri::command]
pub fn create_flashcard(
    input: CreateFlashcardInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<FlashcardEntry, String> {
    let entry = state
        .storage
        .create_flashcard(&input)
        .map_err(|e| e.to_string())?;
    emit_flashcards_updated(&app, "created", Some(&entry.id));
    Ok(entry)
}

#[tauri::command]
pub async fn quick_create_flashcard(
    input: QuickCreateFlashcardInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<QuickCreateFlashcardResult, String> {
    let result = quick_create_flashcard_inner(input, &state).await?;
    emit_flashcards_updated(&app, "created", Some(&result.card.id));
    Ok(result)
}

#[tauri::command]
pub async fn bulk_create_flashcards(
    items: Vec<QuickCreateFlashcardInput>,
    generate_missing_examples: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BulkCreateFlashcardsResult, String> {
    let result = bulk_create_flashcards_inner(
        items,
        generate_missing_examples.unwrap_or(true),
        &state,
    )
    .await?;
    if result.created_count > 0 {
        emit_flashcards_updated(&app, "bulk_created", None);
    }
    Ok(result)
}

#[tauri::command]
pub fn update_flashcard_content(
    id: String,
    sense_meaning: String,
    source_sentence: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<FlashcardEntry, String> {
    let entry = state
        .storage
        .update_flashcard_content(&id, &sense_meaning, source_sentence.as_deref())
        .map_err(|e| e.to_string())?;
    emit_flashcards_updated(&app, "updated", Some(&entry.id));
    Ok(entry)
}

#[tauri::command]
pub fn set_flashcard_status(
    id: String,
    status: FlashcardStatus,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let changed = state
        .storage
        .set_flashcard_status(&id, status)
        .map_err(|e| e.to_string())?;
    if changed {
        emit_flashcards_updated(&app, "status", Some(&id));
    }
    Ok(changed)
}

#[tauri::command]
pub fn delete_flashcard(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let deleted = state
        .storage
        .delete_flashcard(&id)
        .map_err(|e| e.to_string())?;
    if deleted {
        emit_flashcards_updated(&app, "deleted", Some(&id));
    }
    Ok(deleted)
}

#[tauri::command]
pub fn list_flashcards_for_word(
    word: String,
    state: State<'_, AppState>,
) -> Result<Vec<FlashcardEntry>, String> {
    state
        .storage
        .list_flashcards_for_word(&word)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_all_flashcards(
    status: Option<FlashcardStatus>,
    limit: Option<u32>,
    offset: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Vec<FlashcardEntry>, String> {
    state
        .storage
        .list_all_flashcards(status, limit.unwrap_or(0), offset.unwrap_or(0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_flashcard_queue_summary(
    now_ms: Option<i64>,
    state: State<'_, AppState>,
) -> Result<FlashcardQueueSummary, String> {
    let now = now_ms.unwrap_or_else(current_unix_ms);
    state
        .storage
        .get_flashcard_queue_summary(now)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_due_flashcard_queue(
    now_ms: Option<i64>,
    limit: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Vec<FlashcardReviewItem>, String> {
    let now = now_ms.unwrap_or_else(current_unix_ms);
    state
        .storage
        .list_due_flashcard_queue(now, limit.unwrap_or(0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn submit_flashcard_review(
    id: String,
    rating: u8,
    now_ms: Option<i64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SubmitFlashcardReviewResult, String> {
    let parsed_rating = FsrsRating::from_u8(rating)
        .ok_or_else(|| format!("invalid FSRS rating {rating}: expected 1..=4"))?;
    let now = now_ms.unwrap_or_else(current_unix_ms);
    let result = state
        .storage
        .submit_flashcard_review(&id, parsed_rating, now)
        .map_err(|e| e.to_string())?;
    emit_flashcards_updated(&app, "reviewed", Some(&id));
    Ok(result)
}

#[tauri::command]
pub fn undo_flashcard_review(
    receipt: ReviewReceipt,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let card_id = receipt.card_id.clone();
    state
        .storage
        .undo_flashcard_review(&receipt)
        .map_err(|e| e.to_string())?;
    emit_flashcards_updated(&app, "undone", Some(&card_id));
    Ok(())
}

#[tauri::command]
pub fn get_flashcard_settings(state: State<'_, AppState>) -> Result<FlashcardSettings, String> {
    state
        .storage
        .get_flashcard_settings()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_flashcard_settings(
    settings: FlashcardSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<FlashcardSettings, String> {
    let saved = state
        .storage
        .set_flashcard_settings(&settings)
        .map_err(|e| e.to_string())?;
    emit_flashcards_updated(&app, "settings", None);
    Ok(saved)
}

#[tauri::command]
pub fn open_flashcard_review_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(FLASHCARD_REVIEW_WINDOW_LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn close_flashcard_review_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(FLASHCARD_REVIEW_WINDOW_LABEL) {
        let _ = win.hide();
    }
    Ok(())
}
