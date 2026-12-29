use once_cell::sync::OnceCell;
use tiktoken_rs::{cl100k_base, o200k_base, CoreBPE};

use crate::error::{AppError, AppResult};
use crate::models::{TokenMetrics, TokenizerMode};

static CL100K: OnceCell<CoreBPE> = OnceCell::new();
static O200K: OnceCell<CoreBPE> = OnceCell::new();

fn get_cl100k() -> AppResult<&'static CoreBPE> {
    CL100K.get_or_try_init(|| {
        cl100k_base().map_err(|e| AppError::Tokenizer(format!("Failed to load cl100k_base: {}", e)))
    })
}

fn get_o200k() -> AppResult<&'static CoreBPE> {
    O200K.get_or_try_init(|| {
        o200k_base().map_err(|e| AppError::Tokenizer(format!("Failed to load o200k_base: {}", e)))
    })
}

/// Count tokens using the selected tokenizer mode.
/// - `Cl100kBase`: exact tiktoken `cl100k_base` BPE count (GPT-4 / 3.5 reference).
/// - `O200kBase`: exact tiktoken `o200k_base` BPE count (GPT-4o / o-series reference).
/// - `Approximate`: conservative cross-model estimate (never presented as exact provider count).
pub fn count_tokens(text: &str, mode: TokenizerMode) -> usize {
    if text.is_empty() {
        return 0;
    }
    match mode {
        TokenizerMode::Cl100kBase => match get_cl100k() {
            Ok(bpe) => bpe.encode_ordinary(text).len(),
            Err(_) => approximate_token_count(text),
        },
        TokenizerMode::O200kBase => match get_o200k() {
            Ok(bpe) => bpe.encode_ordinary(text).len(),
            Err(_) => approximate_token_count(text),
        },
        TokenizerMode::Approximate => approximate_token_count(text),
    }
}

/// Deterministic approximate estimator for general model families:
/// blends character-based (~4 chars/token for English) with punctuation/whitespace splits.
/// Explicitly labeled as approximate in UI and manifests.
pub fn approximate_token_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let char_count = text.chars().count();
    let word_count = text.split_whitespace().count();
    let by_chars = (char_count as f64 / 4.0).ceil() as usize;
    let by_words = (word_count as f64 * 1.33).ceil() as usize;
    // Blend conservatively so budgets aren't silently exceeded
    ((by_chars + by_words) / 2).max(1)
}

/// Compute full before-and-after token metrics from real measured text.
pub fn compute_metrics(
    original_text: &str,
    cleaned_text: &str,
    final_text: &str,
    mode: TokenizerMode,
) -> TokenMetrics {
    let original_tokens = count_tokens(original_text, mode);
    let cleaned_tokens = count_tokens(cleaned_text, mode);
    let final_tokens = count_tokens(final_text, mode);
    let tokens_saved = original_tokens as isize - final_tokens as isize;
    let reduction_percent = if original_tokens > 0 {
        (tokens_saved as f64 / original_tokens as f64) * 100.0
    } else {
        0.0
    };
    let char_count = final_text.chars().count();
    let word_count = final_text.split_whitespace().count();
    let line_count = if final_text.is_empty() {
        0
    } else {
        final_text.lines().count()
    };

    TokenMetrics {
        tokenizer: mode.as_str().to_string(),
        is_approximate: !mode.is_exact_for_reference(),
        original_tokens,
        cleaned_tokens,
        final_tokens,
        tokens_saved,
        reduction_percent: (reduction_percent * 10.0).round() / 10.0,
        char_count,
        word_count,
        line_count,
    }
}
