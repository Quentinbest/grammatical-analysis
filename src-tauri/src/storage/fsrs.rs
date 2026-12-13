use serde::{Deserialize, Serialize};

pub const WORD_CARD_PREFIX: &str = "word:";
pub const MS_PER_DAY: i64 = 86_400_000;

const DEFAULT_WEIGHTS: [f64; 17] = [
    0.4872, 1.4003, 3.7145, 13.8206, 5.1618, 1.2298, 0.8975, 0.031, 1.6474, 0.1367, 1.0461,
    2.1072, 0.0793, 0.3246, 1.587, 0.2272, 2.8755,
];
const DECAY: f64 = -0.5;
const FACTOR: f64 = 19.0 / 81.0;
const REQUEST_RETENTION: f64 = 0.9;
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

pub fn word_card_id(word_lower: &str) -> String {
    format!("{WORD_CARD_PREFIX}{}", word_lower.trim().to_ascii_lowercase())
}

fn initial_stability(rating: FsrsRating) -> f64 {
    DEFAULT_WEIGHTS[(rating.as_u8() - 1) as usize].max(MIN_STABILITY)
}

fn initial_difficulty(rating: FsrsRating) -> f64 {
    let r = f64::from(rating.as_u8());
    (DEFAULT_WEIGHTS[4] - (r - 3.0) * DEFAULT_WEIGHTS[5]).clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
}

fn forgetting_curve(elapsed_days: f64, stability: f64) -> f64 {
    let s = stability.max(MIN_STABILITY);
    (1.0 + FACTOR * elapsed_days.max(0.0) / s).powf(DECAY)
}

fn next_interval_days(stability: f64) -> f64 {
    let raw = (stability / FACTOR) * (REQUEST_RETENTION.powf(1.0 / DECAY) - 1.0);
    raw.clamp(1.0, MAX_INTERVAL_DAYS)
}

fn next_difficulty(prev_difficulty: f64, rating: FsrsRating) -> f64 {
    let r = f64::from(rating.as_u8());
    let delta = -DEFAULT_WEIGHTS[6] * (r - 3.0);
    let d0_good = initial_difficulty(FsrsRating::Good);
    let mean_reverted = DEFAULT_WEIGHTS[7] * d0_good + (1.0 - DEFAULT_WEIGHTS[7]) * (prev_difficulty + delta);
    mean_reverted.clamp(MIN_DIFFICULTY, MAX_DIFFICULTY)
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
    let growth = 1.0
        + DEFAULT_WEIGHTS[8].exp()
            * (11.0 - difficulty)
            * stability.max(MIN_STABILITY).powf(-DEFAULT_WEIGHTS[9])
            * ((DEFAULT_WEIGHTS[10] * (1.0 - retrievability)).exp() - 1.0)
            * hard_penalty
            * easy_bonus;

    let min_growth = match rating {
        FsrsRating::Hard => 1.15,
        FsrsRating::Good => 1.4,
        FsrsRating::Easy => 1.8,
        FsrsRating::Again => 1.0,
    };

    (stability.max(MIN_STABILITY) * growth.max(min_growth)).min(MAX_INTERVAL_DAYS)
}

fn next_forget_stability(difficulty: f64, stability: f64, retrievability: f64) -> f64 {
    let s = stability.max(MIN_STABILITY);
    let raw = DEFAULT_WEIGHTS[11]
        * difficulty.powf(-DEFAULT_WEIGHTS[12])
        * ((s + 1.0).powf(DEFAULT_WEIGHTS[13]) - 1.0)
        * (DEFAULT_WEIGHTS[14] * (1.0 - retrievability)).exp();
    let cap = (s * 0.6).max(MIN_STABILITY);
    raw.clamp(MIN_STABILITY, cap)
}

pub fn schedule_review(
    card_id: &str,
    previous: Option<&FsrsCardState>,
    rating: FsrsRating,
    now_ms: i64,
) -> FsrsCardState {
    let is_new = match previous {
        None => true,
        Some(prev) => prev.reps == 0 || prev.stability <= 0.0,
    };

    if is_new {
        let stability = initial_stability(rating);
        let difficulty = initial_difficulty(rating);
        let interval_days = match rating {
            FsrsRating::Again => stability.min(0.5).max(0.05),
            FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy => next_interval_days(stability),
        };
        let due_at = now_ms.saturating_add((interval_days * MS_PER_DAY as f64).round() as i64);
        return FsrsCardState {
            card_id: card_id.to_string(),
            stability,
            difficulty,
            due_at,
            reps: 1,
            lapses: if rating == FsrsRating::Again { 1 } else { 0 },
            updated_at: now_ms,
        };
    }

    let prev = previous.expect("checked non-new state");
    let elapsed_days = ((now_ms - prev.updated_at).max(0) as f64) / (MS_PER_DAY as f64);
    let retrievability = forgetting_curve(elapsed_days, prev.stability);
    let difficulty = next_difficulty(prev.difficulty, rating);

    let (stability, lapses, interval_days) = match rating {
        FsrsRating::Again => {
            let next_s = next_forget_stability(difficulty, prev.stability, retrievability);
            let interval = next_s.min(0.5).max(0.05);
            (next_s, prev.lapses.saturating_add(1), interval)
        }
        FsrsRating::Hard | FsrsRating::Good | FsrsRating::Easy => {
            let next_s = next_recall_stability(difficulty, prev.stability, retrievability, rating);
            let interval = next_interval_days(next_s);
            (next_s, prev.lapses, interval)
        }
    };

    let due_at = now_ms.saturating_add((interval_days * MS_PER_DAY as f64).round() as i64);
    FsrsCardState {
        card_id: card_id.to_string(),
        stability,
        difficulty,
        due_at,
        reps: prev.reps.saturating_add(1),
        lapses,
        updated_at: now_ms,
    }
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
        assert!(s_again.difficulty > s_good.difficulty);
        assert!(s_good.difficulty > s_easy.difficulty);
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

        let r2_same_day = schedule_review("word:ephemeral", Some(&r2), FsrsRating::Good, t1 + 60_000);
        assert!(
            r2_same_day.stability > r2.stability,
            "same-day Good review must still expand stability"
        );

        let t2 = r2.due_at;
        let lapsed = schedule_review("word:ephemeral", Some(&r2), FsrsRating::Again, t2);
        let lapsed_interval = lapsed.due_at - lapsed.updated_at;
        assert!(lapsed.stability < r2.stability, "stability must shrink on Again");
        assert!(lapsed_interval < interval2, "interval must shorten on Again");
        assert!(lapsed.difficulty > r2.difficulty, "difficulty must increase on Again");
        assert_eq!(lapsed.lapses, 1);
        assert_eq!(lapsed.reps, 3);
    }
}
