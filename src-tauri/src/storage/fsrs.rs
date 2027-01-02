use serde::{Deserialize, Serialize};

pub const WORD_CARD_PREFIX: &str = "word:";
pub const SENSE_CARD_PREFIX: &str = "sense:";
pub const MS_PER_MINUTE: i64 = 60_000;
pub const MS_PER_DAY: i64 = 86_400_000;

const LEARNING_STEP_0_MS: i64 = MS_PER_MINUTE;
const LEARNING_HARD_STEP_0_MS: i64 = 5 * MS_PER_MINUTE;
const LEARNING_STEP_1_MS: i64 = 10 * MS_PER_MINUTE;

pub const DEFAULT_DESIRED_RETENTION: f64 = 0.90;
pub const MIN_DESIRED_RETENTION: f64 = 0.80;
pub const MAX_DESIRED_RETENTION: f64 = 0.95;

const DEFAULT_WEIGHTS: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];

const MIN_DIFFICULTY: f64 = 1.0;
const MAX_DIFFICULTY: f64 = 10.0;
const MIN_STABILITY: f64 = 0.1;
const MAX_INTERVAL_DAYS: f64 = 36_500.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum FsrsRating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl FsrsRating {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Again),
            2 => Some(Self::Hard),
            3 => Some(Self::Good),
            4 => Some(Self::Easy),
            _ => None,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FsrsCardState {
    pub card_id: String,
    pub stability: f64,
    pub difficulty: f64,
    pub due_at: i64,
    pub reps: u64,
    pub lapses: u64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleOutcome {
    pub next_state: FsrsCardState,
    pub elapsed_days: f64,
    pub scheduled_days: f64,
    pub desired_retention: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashcardScheduleOutcome {
    pub next_state: FsrsCardState,
    pub next_learning_step: Option<u8>,
    pub elapsed_days: f64,
    pub scheduled_days: f64,
    pub requeue_in_session: bool,
    pub desired_retention: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntervalPreview {
    pub rating: u8,
    pub due_in_ms: i64,
    pub requeue_in_session: bool,
}

pub fn word_card_id(word_lower: &str) -> String {
    format!("{WORD_CARD_PREFIX}{}", word_lower.trim().to_ascii_lowercase())
}

pub fn sense_card_id(flashcard_id: &str) -> String {
    let trimmed = flashcard_id.trim();
    if trimmed.starts_with(SENSE_CARD_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{SENSE_CARD_PREFIX}{trimmed}")
    }
}

pub fn clamp_desired_retention(value: f64) -> f64 {
    if !value.is_finite() {
        return DEFAULT_DESIRED_RETENTION;
    }
    value.clamp(MIN_DESIRED_RETENTION, MAX_DESIRED_RETENTION)
}

fn decay() -> f64 {
    -DEFAULT_WEIGHTS[20]
}

fn factor() -> f64 {
    0.9_f64.powf(1.0 / decay()) - 1.0
}

fn initial_stability(rating: FsrsRating) -> f64 {
    DEFAULT_WEIGHTS[(rating.as_u8() - 1) as usize].max(MIN_STABILITY)
}

fn initial_difficulty(rating: FsrsRating) -> f64 {
    let r = f64::from(rating.as_u8());
    (DEFAULT_WEIGHTS[4] - (DEFAULT_WEIGHTS[5] * (r - 1.0)).exp() + 1.0)
        .clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
}

fn forgetting_curve(elapsed_days: f64, stability: f64) -> f64 {
    let s = stability.max(MIN_STABILITY);
    (1.0 + factor() * elapsed_days.max(0.0) / s).powf(decay())
}

fn next_interval_days(stability: f64, desired_retention: f64) -> f64 {
    let r = clamp_desired_retention(desired_retention);
    let raw = (stability.max(MIN_STABILITY) / factor()) * (r.powf(1.0 / decay()) - 1.0);
    raw.clamp(1.0, MAX_INTERVAL_DAYS)
}

fn next_difficulty(prev_difficulty: f64, rating: FsrsRating) -> f64 {
    let r = f64::from(rating.as_u8());
    let delta = -DEFAULT_WEIGHTS[6] * (r - 3.0);
    let damped = prev_difficulty + delta * (10.0 - prev_difficulty) / 9.0;
    let d0_easy = initial_difficulty(FsrsRating::Easy);
    let mean_reverted = DEFAULT_WEIGHTS[7] * d0_easy + (1.0 - DEFAULT_WEIGHTS[7]) * damped;
    mean_reverted.clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
}

fn next_short_term_stability(stability: f64, rating: FsrsRating) -> f64 {
    let s = stability.max(MIN_STABILITY);
    let r = f64::from(rating.as_u8());
    let mut sinc = (DEFAULT_WEIGHTS[17] * (r - 3.0 + DEFAULT_WEIGHTS[18])).exp()
        * s.powf(-DEFAULT_WEIGHTS[19]);
    if matches!(rating, FsrsRating::Good | FsrsRating::Easy) {
        sinc = sinc.max(1.0);
    }
    (s * sinc).clamp(MIN_STABILITY, MAX_INTERVAL_DAYS)
}

fn next_recall_stability(
    difficulty: f64,
    stability: f64,
    retrievability: f64,
    rating: FsrsRating,
) -> f64 {
    let hard_penalty = if rating == FsrsRating::Hard {
        DEFAULT_WEIGHTS[15]
    } else {
        1.0
    };
    let easy_bonus = if rating == FsrsRating::Easy {
        DEFAULT_WEIGHTS[16]
    } else {
        1.0
    };
    let s = stability.max(MIN_STABILITY);
    let growth = 1.0
        + DEFAULT_WEIGHTS[8].exp()
            * (11.0 - difficulty)
            * s.powf(-DEFAULT_WEIGHTS[9])
            * ((DEFAULT_WEIGHTS[10] * (1.0 - retrievability)).exp() - 1.0)
            * hard_penalty
            * easy_bonus;
    (s * growth).clamp(MIN_STABILITY, MAX_INTERVAL_DAYS)
}

fn next_forget_stability(difficulty: f64, stability: f64, retrievability: f64) -> f64 {
    let s = stability.max(MIN_STABILITY);
    let raw = DEFAULT_WEIGHTS[11]
        * difficulty.powf(-DEFAULT_WEIGHTS[12])
        * ((s + 1.0).powf(DEFAULT_WEIGHTS[13]) - 1.0)
        * (DEFAULT_WEIGHTS[14] * (1.0 - retrievability)).exp();
    raw.clamp(MIN_STABILITY, s)
}

pub fn schedule_review_with_retention(
    card_id: &str,
    previous: Option<&FsrsCardState>,
    rating: FsrsRating,
    now_ms: i64,
    desired_retention: f64,
) -> ScheduleOutcome {
    let retention = clamp_desired_retention(desired_retention);
    let is_new = match previous {
        None => true,
        Some(prev) => prev.reps == 0 || prev.stability <= 0.0,
    };

    if is_new {
        let stability = initial_stability(rating);
        let difficulty = initial_difficulty(rating);
        let scheduled_days = match rating {
            FsrsRating::Again => stability.min(0.5).max(0.05),
            FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy => {
                next_interval_days(stability, retention)
            }
        };
        let due_at = now_ms.saturating_add((scheduled_days * MS_PER_DAY as f64).round() as i64);
        return ScheduleOutcome {
            next_state: FsrsCardState {
                card_id: card_id.to_string(),
                stability,
                difficulty,
                due_at,
                reps: 1,
                lapses: if rating == FsrsRating::Again { 1 } else { 0 },
                updated_at: now_ms,
            },
            elapsed_days: 0.0,
            scheduled_days,
            desired_retention: retention,
        };
    }

    let prev = previous.expect("checked non-new state");
    let prev_stability = if prev.stability.is_finite() {
        prev.stability.max(MIN_STABILITY)
    } else {
        initial_stability(rating)
    };
    let prev_difficulty = if prev.difficulty.is_finite() {
        prev.difficulty.clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
    } else {
        initial_difficulty(rating)
    };
    let elapsed_days = (now_ms.saturating_sub(prev.updated_at).max(0) as f64) / (MS_PER_DAY as f64);
    let difficulty = next_difficulty(prev_difficulty, rating);

    let (stability, lapses, scheduled_days) = if elapsed_days < 1.0 {
        let next_s = next_short_term_stability(prev_stability, rating);
        match rating {
            FsrsRating::Again => {
                let interval = next_s.min(0.5).max(0.05);
                (next_s, prev.lapses.saturating_add(1), interval)
            }
            FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy => {
                let interval = next_interval_days(next_s, retention);
                (next_s, prev.lapses, interval)
            }
        }
    } else {
        let retrievability = forgetting_curve(elapsed_days, prev_stability);
        match rating {
            FsrsRating::Again => {
                let next_s = next_forget_stability(difficulty, prev_stability, retrievability);
                let interval = next_s.min(0.5).max(0.05);
                (next_s, prev.lapses.saturating_add(1), interval)
            }
            FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy => {
                let next_s =
                    next_recall_stability(difficulty, prev_stability, retrievability, rating);
                let interval = next_interval_days(next_s, retention);
                (next_s, prev.lapses, interval)
            }
        }
    };

    let due_at = now_ms.saturating_add((scheduled_days * MS_PER_DAY as f64).round() as i64);
    ScheduleOutcome {
        next_state: FsrsCardState {
            card_id: card_id.to_string(),
            stability,
            difficulty,
            due_at,
            reps: prev.reps.saturating_add(1),
            lapses,
            updated_at: now_ms,
        },
        elapsed_days,
        scheduled_days,
        desired_retention: retention,
    }
}

pub fn schedule_review(
    card_id: &str,
    previous: Option<&FsrsCardState>,
    rating: FsrsRating,
    now_ms: i64,
) -> FsrsCardState {
    schedule_review_with_retention(card_id, previous, rating, now_ms, DEFAULT_DESIRED_RETENTION)
        .next_state
}

pub fn schedule_flashcard_review(
    card_id: &str,
    previous: Option<&FsrsCardState>,
    current_learning_step: Option<u8>,
    rating: FsrsRating,
    now_ms: i64,
    desired_retention: f64,
    use_learning_steps: bool,
) -> FlashcardScheduleOutcome {
    let base = schedule_review_with_retention(card_id, previous, rating, now_ms, desired_retention);
    if !use_learning_steps {
        return FlashcardScheduleOutcome {
            next_state: base.next_state,
            next_learning_step: None,
            elapsed_days: base.elapsed_days,
            scheduled_days: base.scheduled_days,
            requeue_in_session: false,
            desired_retention: base.desired_retention,
        };
    }

    let is_new = match previous {
        None => true,
        Some(prev) => prev.reps == 0 || prev.stability <= 0.0,
    };

    let step_override: Option<(u8, i64)> = match (is_new, current_learning_step, rating) {
        (true, _, FsrsRating::Again) | (false, Some(0), FsrsRating::Again) => {
            Some((0, LEARNING_STEP_0_MS))
        }
        (true, _, FsrsRating::Hard) | (false, Some(0), FsrsRating::Hard) => {
            Some((0, LEARNING_HARD_STEP_0_MS))
        }
        (true, _, FsrsRating::Good) | (false, Some(0), FsrsRating::Good) => {
            Some((1, LEARNING_STEP_1_MS))
        }
        (true, _, FsrsRating::Easy) | (false, Some(0), FsrsRating::Easy) => None,
        (false, Some(1), FsrsRating::Again) => Some((0, LEARNING_STEP_0_MS)),
        (false, Some(1), FsrsRating::Hard) => Some((1, LEARNING_STEP_1_MS)),
        (false, Some(1), FsrsRating::Good) | (false, Some(1), FsrsRating::Easy) => None,
        (false, None, FsrsRating::Again) => Some((0, LEARNING_STEP_0_MS)),
        (false, None, FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy) => None,
        (false, Some(_), FsrsRating::Again) => Some((0, LEARNING_STEP_0_MS)),
        (false, Some(_), FsrsRating::Hard) => Some((1, LEARNING_STEP_1_MS)),
        (false, Some(_), FsrsRating::Good | FsrsRating::Easy) => None,
    };

    match step_override {
        Some((next_step, due_in_ms)) => {
            let mut next_state = base.next_state;
            next_state.due_at = now_ms.saturating_add(due_in_ms);
            FlashcardScheduleOutcome {
                next_state,
                next_learning_step: Some(next_step),
                elapsed_days: base.elapsed_days,
                scheduled_days: (due_in_ms as f64) / (MS_PER_DAY as f64),
                requeue_in_session: true,
                desired_retention: base.desired_retention,
            }
        }
        None => FlashcardScheduleOutcome {
            next_state: base.next_state,
            next_learning_step: None,
            elapsed_days: base.elapsed_days,
            scheduled_days: base.scheduled_days,
            requeue_in_session: false,
            desired_retention: base.desired_retention,
        },
    }
}

pub fn preview_flashcard_intervals(
    card_id: &str,
    previous: Option<&FsrsCardState>,
    current_learning_step: Option<u8>,
    now_ms: i64,
    desired_retention: f64,
    use_learning_steps: bool,
) -> [IntervalPreview; 4] {
    let ratings = [
        FsrsRating::Again,
        FsrsRating::Hard,
        FsrsRating::Good,
        FsrsRating::Easy,
    ];
    ratings.map(|rating| {
        let out = schedule_flashcard_review(
            card_id,
            previous,
            current_learning_step,
            rating,
            now_ms,
            desired_retention,
            use_learning_steps,
        );
        IntervalPreview {
            rating: rating.as_u8(),
            due_in_ms: out.next_state.due_at.saturating_sub(now_ms).max(0),
            requeue_in_session: out.requeue_in_session,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_from_u8_validates_bounds() {
        assert_eq!(FsrsRating::from_u8(0), None);
        assert_eq!(FsrsRating::from_u8(1), Some(FsrsRating::Again));
        assert_eq!(FsrsRating::from_u8(2), Some(FsrsRating::Hard));
        assert_eq!(FsrsRating::from_u8(3), Some(FsrsRating::Good));
        assert_eq!(FsrsRating::from_u8(4), Some(FsrsRating::Easy));
        assert_eq!(FsrsRating::from_u8(5), None);
        assert_eq!(word_card_id("  Sanction "), "word:sanction");
    }

    #[test]
    fn initial_ratings_order_intervals_monotonically() {
        let now = 1_700_000_000_000i64;
        let s_again = schedule_review("word:test", None, FsrsRating::Again, now);
        let s_hard = schedule_review("word:test", None, FsrsRating::Hard, now);
        let s_good = schedule_review("word:test", None, FsrsRating::Good, now);
        let s_easy = schedule_review("word:test", None, FsrsRating::Easy, now);

        assert!(s_again.due_at < s_hard.due_at);
        assert!(s_hard.due_at < s_good.due_at);
        assert!(s_good.due_at < s_easy.due_at);
        assert_eq!(s_again.lapses, 1);
        assert_eq!(s_good.lapses, 0);
        assert!(s_again.difficulty > s_hard.difficulty);
        assert!(s_hard.difficulty > s_good.difficulty);
        assert!(s_good.difficulty > s_easy.difficulty);
    }

    #[test]
    fn same_day_short_term_review_handles_all_ratings_smoothly() {
        let t0 = 1_700_000_000_000i64;
        let first = schedule_review_with_retention(
            "word:ephemeral",
            None,
            FsrsRating::Good,
            t0,
            DEFAULT_DESIRED_RETENTION,
        );
        let t_same_day = t0 + 3_600_000;

        let good = schedule_review_with_retention(
            "word:ephemeral",
            Some(&first.next_state),
            FsrsRating::Good,
            t_same_day,
            DEFAULT_DESIRED_RETENTION,
        );
        let easy = schedule_review_with_retention(
            "word:ephemeral",
            Some(&first.next_state),
            FsrsRating::Easy,
            t_same_day,
            DEFAULT_DESIRED_RETENTION,
        );
        let again = schedule_review_with_retention(
            "word:ephemeral",
            Some(&first.next_state),
            FsrsRating::Again,
            t_same_day,
            DEFAULT_DESIRED_RETENTION,
        );

        assert!(good.elapsed_days < 1.0);
        assert!(good.next_state.stability >= first.next_state.stability);
        assert!(easy.next_state.stability > good.next_state.stability);
        assert!(again.next_state.stability < first.next_state.stability);
        assert_eq!(again.next_state.lapses, 1);
    }

    #[test]
    fn mastered_words_expand_intervals_and_lapsed_words_shorten_and_harden() {
        let t0 = 1_700_000_000_000i64;
        let r1 = schedule_review("word:ephemeral", None, FsrsRating::Good, t0);
        let interval1 = r1.due_at - r1.updated_at;

        let t1 = r1.due_at;
        let r2 = schedule_review("word:ephemeral", Some(&r1), FsrsRating::Good, t1);
        let interval2 = r2.due_at - r2.updated_at;
        assert!(r2.stability > r1.stability, "stability must grow on Good");
        assert!(interval2 > interval1, "interval must expand on Good");
        assert_eq!(r2.reps, 2);
        assert_eq!(r2.lapses, 0);

        let t2 = r2.due_at;
        let lapsed = schedule_review("word:ephemeral", Some(&r2), FsrsRating::Again, t2);
        let lapsed_interval = lapsed.due_at - lapsed.updated_at;
        assert!(lapsed.stability < r2.stability, "stability must shrink on Again");
        assert!(lapsed_interval < interval2, "interval must shorten on Again");
        assert!(lapsed.difficulty > r2.difficulty, "difficulty must increase on Again");
        assert_eq!(lapsed.lapses, 1);
        assert_eq!(lapsed.reps, 3);
    }

    #[test]
    fn desired_retention_scales_intervals_monotonically() {
        let t0 = 1_700_000_000_000i64;
        let r1 = schedule_review("word:retention", None, FsrsRating::Good, t0);
        let t1 = r1.due_at;
        let r2 = schedule_review("word:retention", Some(&r1), FsrsRating::Good, t1);
        let t2 = r2.due_at;

        let out_80 =
            schedule_review_with_retention("word:retention", Some(&r2), FsrsRating::Good, t2, 0.80);
        let out_90 =
            schedule_review_with_retention("word:retention", Some(&r2), FsrsRating::Good, t2, 0.90);
        let out_95 =
            schedule_review_with_retention("word:retention", Some(&r2), FsrsRating::Good, t2, 0.95);

        assert!(
            out_80.scheduled_days > out_90.scheduled_days,
            "0.80 retention ({}) must schedule longer than 0.90 ({})",
            out_80.scheduled_days,
            out_90.scheduled_days
        );
        assert!(
            out_90.scheduled_days > out_95.scheduled_days,
            "0.90 retention ({}) must schedule longer than 0.95 ({})",
            out_90.scheduled_days,
            out_95.scheduled_days
        );
        assert_eq!(clamp_desired_retention(0.50), MIN_DESIRED_RETENTION);
        assert_eq!(clamp_desired_retention(0.99), MAX_DESIRED_RETENTION);
        assert_eq!(clamp_desired_retention(f64::NAN), DEFAULT_DESIRED_RETENTION);
    }

    #[test]
    fn fsrs6_10000_review_steps_complete_under_50ms() {
        let ratings = [
            FsrsRating::Good,
            FsrsRating::Good,
            FsrsRating::Easy,
            FsrsRating::Hard,
            FsrsRating::Again,
        ];
        let mut state: Option<FsrsCardState> = None;
        let mut now = 1_700_000_000_000i64;

        let started = std::time::Instant::now();
        for i in 0..10_000usize {
            let rating = ratings[i % ratings.len()];
            let outcome = schedule_review_with_retention(
                "word:bench",
                state.as_ref(),
                rating,
                now,
                DEFAULT_DESIRED_RETENTION,
            );
            now = outcome.next_state.due_at;
            state = Some(outcome.next_state);
        }
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        eprintln!("[bench fsrs6] 10,000 review steps took {elapsed_ms:.3}ms");
        assert!(
            elapsed_ms < 50.0,
            "10,000 FSRS-6 review steps took {elapsed_ms:.3}ms (budget: < 50ms)"
        );
    }

    #[test]
    fn sanitizes_non_finite_state_and_handles_timestamp_underflow_without_panic() {
        let corrupted = FsrsCardState {
            card_id: "word:nan".to_string(),
            stability: f64::NAN,
            difficulty: f64::NAN,
            due_at: 0,
            reps: 2,
            lapses: 0,
            updated_at: i64::MAX,
        };
        let out = schedule_review_with_retention(
            "word:nan",
            Some(&corrupted),
            FsrsRating::Good,
            i64::MIN / 2,
            DEFAULT_DESIRED_RETENTION,
        );
        assert!(out.next_state.stability.is_finite());
        assert!(out.next_state.difficulty.is_finite());
        assert!(out.elapsed_days >= 0.0);
    }

    #[test]
    fn sense_card_id_prefixes_without_duplication() {
        assert_eq!(sense_card_id("fc_123_000001"), "sense:fc_123_000001");
        assert_eq!(sense_card_id("  sense:fc_123  "), "sense:fc_123");
    }

    #[test]
    fn learning_steps_progress_1m_10m_and_graduate_on_good_or_easy() {
        let t0 = 1_700_000_000_000i64;
        let card_id = sense_card_id("fc_step_test");

        let previews =
            preview_flashcard_intervals(&card_id, None, None, t0, DEFAULT_DESIRED_RETENTION, true);
        assert_eq!(previews[0].due_in_ms, 60_000);
        assert!(previews[0].requeue_in_session);
        assert_eq!(previews[1].due_in_ms, 300_000);
        assert!(previews[1].requeue_in_session);
        assert_eq!(previews[2].due_in_ms, 600_000);
        assert!(previews[2].requeue_in_session);
        assert!(previews[3].due_in_ms >= MS_PER_DAY);
        assert!(!previews[3].requeue_in_session);

        let step1 = schedule_flashcard_review(
            &card_id,
            None,
            None,
            FsrsRating::Good,
            t0,
            DEFAULT_DESIRED_RETENTION,
            true,
        );
        assert_eq!(step1.next_learning_step, Some(1));
        assert!(step1.requeue_in_session);
        assert_eq!(step1.next_state.due_at, t0 + 600_000);

        let grad = schedule_flashcard_review(
            &card_id,
            Some(&step1.next_state),
            step1.next_learning_step,
            FsrsRating::Good,
            t0 + 600_000,
            DEFAULT_DESIRED_RETENTION,
            true,
        );
        assert_eq!(grad.next_learning_step, None);
        assert!(!grad.requeue_in_session);
        assert!(grad.next_state.due_at >= t0 + 600_000 + MS_PER_DAY);

        let lapsed = schedule_flashcard_review(
            &card_id,
            Some(&grad.next_state),
            None,
            FsrsRating::Again,
            grad.next_state.due_at,
            DEFAULT_DESIRED_RETENTION,
            true,
        );
        assert_eq!(lapsed.next_learning_step, Some(0));
        assert!(lapsed.requeue_in_session);
        assert_eq!(lapsed.next_state.due_at, grad.next_state.due_at + 60_000);
    }

    #[test]
    fn pure_fsrs_mode_bypasses_learning_steps() {
        let t0 = 1_700_000_000_000i64;
        let card_id = sense_card_id("fc_pure_fsrs");
        let outcome = schedule_flashcard_review(
            &card_id,
            None,
            None,
            FsrsRating::Good,
            t0,
            DEFAULT_DESIRED_RETENTION,
            false,
        );
        let base = schedule_review_with_retention(
            &card_id,
            None,
            FsrsRating::Good,
            t0,
            DEFAULT_DESIRED_RETENTION,
        );
        assert_eq!(outcome.next_learning_step, None);
        assert!(!outcome.requeue_in_session);
        assert_eq!(outcome.next_state, base.next_state);
    }
}
