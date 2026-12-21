#[derive(Debug, Clone, Copy)]
pub(super) struct GrammarTrigger {
    pub term: &'static str,
    pub weight: f32,
    pub chapter_hint: Option<&'static str>,
    pub topic_hint: Option<&'static str>,
    pub chapter_boost: f32,
}

impl GrammarTrigger {
    const fn new(
        term: &'static str,
        weight: f32,
        chapter_hint: Option<&'static str>,
        topic_hint: Option<&'static str>,
        chapter_boost: f32,
    ) -> Self {
        Self {
            term,
            weight,
            chapter_hint,
            topic_hint,
            chapter_boost,
        }
    }
}

pub(super) fn extract_grammar_triggers(source_text: &str) -> Vec<GrammarTrigger> {
    let mut triggers = Vec::new();
    let lower = source_text.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let raw_words: Vec<&str> = source_text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();

    if words.is_empty() {
        return triggers;
    }

    let has_comma = source_text.contains(',');

    // 1. Reduced adverbial clause / dangling modifier
    let mut matched_reduced_adv = false;
    for i in 0..words.len() {
        let w = words[i];
        if matches!(
            w,
            "while" | "when" | "although" | "though" | "after" | "before" | "if" | "unless" | "once"
        ) {
            if let Some(&next) = words.get(i + 1) {
                let next2 = words.get(i + 2).copied();
                let is_participle_after = is_ving(next)
                    || is_past_participle(next)
                    || (next.ends_with("ly")
                        && next2.is_some_and(|n2| is_ving(n2) || is_past_participle(n2)))
                    || (next == "not"
                        && next2.is_some_and(|n2| is_ving(n2) || is_past_participle(n2)));

                if is_participle_after {
                    matched_reduced_adv = true;
                    triggers.push(GrammarTrigger::new(
                        "副词子句减化 分词构句 dangling modifier 悬垂 主词相同",
                        2.8,
                        Some("ch25"),
                        Some("reduced-adverbial"),
                        8.0,
                    ));
                    if is_ving(next) || next2.is_some_and(is_ving) {
                        triggers.push(GrammarTrigger::new(
                            "现在分词构句 ving while walking",
                            2.2,
                            Some("ch25"),
                            Some("reduced-adverbial"),
                            4.0,
                        ));
                    } else {
                        triggers.push(GrammarTrigger::new(
                            "过去分词构句 ven",
                            2.2,
                            Some("ch25"),
                            Some("reduced-adverbial"),
                            4.0,
                        ));
                    }
                }
            }
        }
    }

    // Sentence-initial participle clause with comma: "Walking home, ..." / "Having finished ..., ..."
    if !matched_reduced_adv
        && has_comma
        && (is_ving(words[0])
            || words[0] == "having"
            || words[0] == "being"
            || (words[0] == "not" && words.get(1).copied().is_some_and(is_ving)))
    {
        triggers.push(GrammarTrigger::new(
            "副词子句减化 分词构句 现在分词构句 句首 dangling modifier",
            2.4,
            Some("ch25"),
            Some("reduced-adverbial"),
            6.5,
        ));
    }

    // Reduced adverbial infinitive
    if lower.contains("in order to")
        || lower.contains("so as to")
        || lower.contains("only to ")
        || (words.contains(&"too") && words.contains(&"to"))
        || (words.contains(&"enough") && words.contains(&"to"))
    {
        triggers.push(GrammarTrigger::new(
            "副词子句减化 简化为 to in order to so as to",
            2.0,
            Some("ch25"),
            Some("reduced-adverbial"),
            4.5,
        ));
    }

    // 2. Relative clause: explicit wh-/that or zero object relative
    let has_explicit_rel = words.iter().enumerate().any(|(i, &w)| {
        i > 0 && matches!(w, "who" | "whom" | "whose" | "which")
    });
    if has_explicit_rel {
        triggers.push(GrammarTrigger::new(
            "关系子句 关系代名词 先行词 who which that",
            2.4,
            Some("ch19"),
            Some("relative-clause"),
            6.5,
        ));
        if lower.contains(", which") {
            triggers.push(GrammarTrigger::new(
                "主要子句为先行词 关系子句 which",
                2.5,
                Some("ch19"),
                Some("relative-clause"),
                5.0,
            ));
        }
    }

    if detect_zero_relative_clause(&words, &raw_words) {
        triggers.push(GrammarTrigger::new(
            "关系子句 关系代名词 受词位置 省略 先行词 which that",
            3.0,
            Some("ch19"),
            Some("relative-clause"),
            9.0,
        ));
    }

    // 3. Reduced relative clause: Det + Noun + Ving / Ven + prep
    if detect_reduced_relative_clause(&words) {
        triggers.push(GrammarTrigger::new(
            "关系从句减化 简化为分词 现在分词 过去分词 后置分词",
            2.6,
            Some("ch23"),
            Some("reduced-relative"),
            7.5,
        ));
    }

    // 4. Gerund vs Infinitive
    if lower.contains("used to") {
        let is_be_used_to = lower.contains("am used to")
            || lower.contains("is used to")
            || lower.contains("are used to")
            || lower.contains("was used to")
            || lower.contains("were used to")
            || lower.contains("be used to")
            || lower.contains("get used to")
            || lower.contains("got used to");
        if is_be_used_to {
            triggers.push(GrammarTrigger::new(
                "表示不定词的 to 与介系词 to 的区别 动名词 介系词的受词",
                2.8,
                Some("ch14"),
                Some("gerund-infinitive"),
                7.5,
            ));
            triggers.push(GrammarTrigger::new(
                "动名词 介系词的受词",
                1.8,
                Some("ch13"),
                Some("gerund-infinitive"),
                4.0,
            ));
        } else {
            triggers.push(GrammarTrigger::new(
                "不定词片语 语气助动词 used to",
                2.2,
                Some("ch14"),
                Some("gerund-infinitive"),
                5.0,
            ));
        }
    }

    for i in 0..words.len().saturating_sub(1) {
        let w = words[i];
        let next = words[i + 1];
        if is_gerund_or_inf_verb(w) {
            if is_ving(next) {
                triggers.push(GrammarTrigger::new(
                    "动名词 动名词与不定词片语的选择 stop doing remember doing",
                    2.6,
                    Some("ch13"),
                    Some("gerund-infinitive"),
                    7.0,
                ));
                triggers.push(GrammarTrigger::new(
                    "不定词与动名词皆可 但意思不同",
                    2.0,
                    Some("ch14"),
                    Some("gerund-infinitive"),
                    4.5,
                ));
            } else if next == "to" && words.get(i + 2).is_some() {
                triggers.push(GrammarTrigger::new(
                    "不定词片语 不定词与动名词的比较 stop to do 只能用不定词",
                    2.6,
                    Some("ch14"),
                    Some("gerund-infinitive"),
                    7.0,
                ));
            }
        }
    }

    // 5. Passive voice
    if detect_passive_voice(&words) {
        triggers.push(GrammarTrigger::new(
            "语态 被动态 被动 passive 基本句型的被动态",
            2.6,
            Some("ch10"),
            Some("passive-voice"),
            7.5,
        ));
    }

    // 6. Tense & Aspect
    if detect_progressive(&words) {
        triggers.push(GrammarTrigger::new(
            "动词时态 进行 简单式 现在时间 tense aspect",
            2.0,
            Some("ch09"),
            Some("tense-aspect"),
            5.0,
        ));
    }
    if detect_perfect(&words) {
        triggers.push(GrammarTrigger::new(
            "动词时态 完成式 过去时间 现在时间 tense aspect",
            2.2,
            Some("ch09"),
            Some("tense-aspect"),
            5.5,
        ));
    }

    // 7. Modal auxiliaries
    let has_modal = words.iter().any(|&w| {
        matches!(
            w,
            "must" | "may" | "might" | "should" | "ought" | "could" | "would" | "can" | "shall"
        )
    });
    if has_modal {
        let modal_perfect = words.windows(2).any(|win| {
            matches!(
                win[0],
                "must" | "may" | "might" | "should" | "could" | "would" | "can"
            ) && win[1] == "have"
        });
        if modal_perfect {
            triggers.push(GrammarTrigger::new(
                "语气助动词 猜测用法 一般用法的过去拼法配合完成式 must could may might",
                2.8,
                Some("ch11"),
                Some("modals"),
                8.0,
            ));
        } else {
            triggers.push(GrammarTrigger::new(
                "语气助动词 情态 一般用法 猜测用法",
                1.6,
                Some("ch11"),
                Some("modals"),
                3.5,
            ));
        }
    }

    // 8. Subjunctive / Conditional mood
    let has_subjunctive = (words.contains(&"if")
        && (words.contains(&"were")
            || words.contains(&"would")
            || words.contains(&"could")
            || words.contains(&"might")
            || words.contains(&"had")))
        || (words.contains(&"wish")
            && (words.contains(&"were") || words.contains(&"had") || words.contains(&"would")));
    if has_subjunctive {
        triggers.push(GrammarTrigger::new(
            "语气 假设语气 条件语气 subjunctive 现在时间 过去时间",
            2.8,
            Some("ch12"),
            Some("subjunctive"),
            8.0,
        ));
    }

    // 9. Noun clause in subject position
    if matches!(
        words[0],
        "what" | "whether" | "that" | "whoever" | "whatever" | "how" | "why"
    ) && words.len() >= 4
        && !source_text.trim_end().ends_with('?')
    {
        triggers.push(GrammarTrigger::new(
            "名词子句 主词位置 wh 子句 that 子句",
            2.8,
            Some("ch17"),
            Some("noun-clause"),
            8.0,
        ));
    }

    // 10. Full adverbial clause
    if !matched_reduced_adv
        && words.iter().any(|&w| {
            matches!(
                w,
                "because" | "although" | "though" | "unless" | "whereas" | "until" | "since"
            )
        })
    {
        triggers.push(GrammarTrigger::new(
            "副词子句 常用的副词子句连接词 because although if while",
            2.2,
            Some("ch18"),
            Some("adverbial-clause"),
            5.5,
        ));
    }

    // 11. Subject-verb agreement
    if lower.contains("neither ") && lower.contains(" nor ")
        || lower.contains("either ") && lower.contains(" or ")
        || lower.contains("the number of")
        || lower.contains("a number of")
        || lower.contains("as well as")
        || lower.contains("none of")
        || lower.contains("not only") && lower.contains("but also")
    {
        triggers.push(GrammarTrigger::new(
            "主词动词一致性 主谓一致 单复数 neither nor the number of a number of",
            2.8,
            Some("ch20"),
            Some("subject-verb-agreement"),
            8.0,
        ));
    }

    // 12. Inversion
    let starts_negative_inversion = matches!(
        words[0],
        "never" | "seldom" | "rarely" | "hardly" | "scarcely" | "barely" | "little" | "nowhere"
    ) && words.get(1).copied().is_some_and(is_auxiliary);
    let starts_so_neither_inv = matches!(words[0], "so" | "neither" | "nor")
        && words.get(1).copied().is_some_and(is_auxiliary);
    let starts_only_not_only_inv = (lower.starts_with("not only ")
        || lower.starts_with("only when ")
        || lower.starts_with("only after ")
        || lower.starts_with("only by ")
        || lower.starts_with("no sooner "))
        && words.iter().skip(2).take(5).any(|&w| is_auxiliary(w));

    if starts_negative_inversion || starts_so_neither_inv || starts_only_not_only_inv {
        triggers.push(GrammarTrigger::new(
            "倒装句 倒装 inversion 助动词或 be 前移 so do i",
            3.0,
            Some("ch21"),
            Some("inversion"),
            9.0,
        ));
    }

    // 13. Comparison
    if words.contains(&"than") || (words.iter().filter(|&&w| w == "as").count() >= 2) {
        triggers.push(GrammarTrigger::new(
            "比较句法 比较级 大于 小于 等于 than as 平行对称",
            2.5,
            Some("ch06"),
            Some("comparison"),
            7.0,
        ));
    }

    // 14. Phrasal verbs / prepositions
    if detect_phrasal_verb(&words) {
        triggers.push(GrammarTrigger::new(
            "介系词 片语动词 介副词 片语动词的种类 及物动词 可以拆开",
            2.6,
            Some("ch07"),
            Some("phrasal-verbs"),
            7.0,
        ));
    }

    // 15. Manner / frequency / focusing adverbs
    if words.iter().any(|&w| {
        matches!(
            w,
            "diligently" | "carefully" | "quickly" | "slowly" | "frequently" | "only" | "seldom"
        )
    }) {
        triggers.push(GrammarTrigger::new(
            "副词 方法状态的副词 频率副词 强调范围的副词",
            1.8,
            Some("ch05"),
            Some("adverbs"),
            4.0,
        ));
    }

    triggers
}

fn detect_zero_relative_clause(words: &[&str], raw_words: &[&str]) -> bool {
    if words.len() < 5 {
        return false;
    }
    for i in 0..words.len().saturating_sub(3) {
        if !is_determiner(words[i]) {
            continue;
        }
        // Noun at i+1 (skip optional adjective if noun is at i+2)
        for noun_offset in [1usize, 2usize] {
            let subj_idx = i + noun_offset + 1;
            let verb_idx = subj_idx + 1;
            if verb_idx >= words.len() {
                continue;
            }
            let noun = words[i + noun_offset];
            if is_determiner(noun) || is_auxiliary(noun) || is_subject_pronoun(noun) {
                continue;
            }
            let subj_lower = words[subj_idx];
            let subj_raw = raw_words[subj_idx];
            let is_embedded_subj = is_subject_pronoun(subj_lower)
                || (subj_idx > 0
                    && subj_raw
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase()));
            if !is_embedded_subj {
                continue;
            }
            let embedded_verb = words[verb_idx];
            if is_likely_finite_verb(embedded_verb) {
                let has_later_verb = words[verb_idx + 1..]
                    .iter()
                    .any(|&w| is_likely_finite_verb(w) || is_auxiliary(w));
                if has_later_verb || words.len() <= verb_idx + 2 {
                    return true;
                }
            }
        }
    }
    false
}

fn detect_reduced_relative_clause(words: &[&str]) -> bool {
    if words.len() < 5 {
        return false;
    }
    for i in 0..words.len().saturating_sub(3) {
        if !is_determiner(words[i]) {
            continue;
        }
        let noun = words[i + 1];
        let part = words[i + 2];
        if is_auxiliary(noun) || is_subject_pronoun(noun) {
            continue;
        }
        let has_later_verb = words[i + 3..]
            .iter()
            .any(|&w| is_auxiliary(w) || is_likely_finite_verb(w));
        if is_ving(part) && has_later_verb {
            return true;
        }
        if is_past_participle(part)
            && words
                .get(i + 3)
                .copied()
                .is_some_and(|p| matches!(p, "by" | "in" | "on" | "at" | "from" | "with"))
            && has_later_verb
        {
            return true;
        }
    }
    false
}

fn detect_passive_voice(words: &[&str]) -> bool {
    for i in 0..words.len().saturating_sub(1) {
        if matches!(
            words[i],
            "am" | "is" | "are" | "was" | "were" | "be" | "been" | "being"
        ) {
            let next = words[i + 1];
            let candidate = if next.ends_with("ly") || next == "not" {
                words.get(i + 2).copied()
            } else {
                Some(next)
            };
            if let Some(part) = candidate {
                if is_past_participle(part) && part != "used" {
                    return true;
                }
            }
        }
    }
    false
}

fn detect_progressive(words: &[&str]) -> bool {
    words.windows(2).any(|win| {
        matches!(win[0], "am" | "is" | "are" | "was" | "were" | "been") && is_ving(win[1])
    })
}

fn detect_perfect(words: &[&str]) -> bool {
    words.windows(2).any(|win| {
        matches!(win[0], "have" | "has" | "had") && is_past_participle(win[1])
    })
}

fn detect_phrasal_verb(words: &[&str]) -> bool {
    let verb_roots = [
        "turn", "turned", "turns", "turning", "put", "puts", "putting", "look", "looked", "looks",
        "looking", "call", "called", "calls", "bring", "brought", "brings", "get", "got", "gets",
        "make", "made", "makes", "take", "took", "takes", "give", "gave", "gives", "pick",
        "picked", "picks", "catch", "caught", "drop", "dropped",
    ];
    let particles = ["off", "down", "up", "after", "into", "over", "out", "away"];
    for i in 0..words.len() {
        if verb_roots.contains(&words[i]) {
            for &ahead in words.iter().skip(i + 1).take(3) {
                if particles.contains(&ahead) {
                    return true;
                }
            }
        }
    }
    false
}

fn is_determiner(w: &str) -> bool {
    matches!(
        w,
        "the" | "a" | "an" | "this" | "that" | "these" | "those" | "my" | "your" | "his" | "her"
            | "our" | "their" | "every" | "any" | "some"
    )
}

fn is_subject_pronoun(w: &str) -> bool {
    matches!(w, "i" | "you" | "he" | "she" | "it" | "we" | "they")
}

fn is_auxiliary(w: &str) -> bool {
    matches!(
        w,
        "am" | "is" | "are" | "was" | "were" | "do" | "does" | "did" | "have" | "has" | "had"
            | "can" | "could" | "will" | "would" | "shall" | "should" | "may" | "might" | "must"
    )
}

fn is_ving(w: &str) -> bool {
    w.len() >= 5
        && w.ends_with("ing")
        && !matches!(
            w,
            "thing" | "nothing" | "something" | "everything" | "morning" | "evening" | "during"
                | "bring" | "spring" | "string" | "king" | "ring" | "wing"
        )
}

fn is_past_participle(w: &str) -> bool {
    (w.len() >= 4
        && w.ends_with("ed")
        && !matches!(w, "need" | "seed" | "feed" | "speed" | "bed" | "red"))
        || matches!(
            w,
            "written" | "built" | "made" | "done" | "taken" | "given" | "seen" | "known" | "shown"
                | "told" | "sent" | "found" | "bought" | "caught" | "taught" | "kept" | "left"
                | "held" | "brought" | "spoken" | "broken" | "chosen" | "driven" | "eaten"
                | "fallen" | "forgotten" | "grown" | "hidden" | "paid" | "put" | "read" | "run"
                | "said" | "sold" | "set" | "spent" | "understood" | "won" | "been" | "gone"
                | "heard" | "met" | "lost" | "begun" | "drawn" | "felt" | "meant" | "stood"
        )
}

fn is_likely_finite_verb(w: &str) -> bool {
    is_past_participle(w)
        || matches!(
            w,
            "won" | "saw" | "wrote" | "gave" | "took" | "came" | "went" | "knew" | "began"
                | "spoke" | "broke" | "chose" | "drove" | "ate" | "fell" | "grew" | "ran" | "sang"
                | "looks" | "look" | "seems" | "seem" | "becomes" | "become" | "became" | "remains"
                | "remain" | "feels" | "feel" | "tastes" | "taste" | "smells" | "smell" | "sounds"
                | "sound" | "appears" | "appear" | "works" | "work" | "makes" | "make" | "takes"
                | "take" | "gives" | "give" | "likes" | "wants" | "needs" | "knows" | "thinks"
                | "says" | "love" | "like" | "want" | "need" | "know" | "think" | "recommend"
                | "buy" | "send" | "write" | "read" | "meet"
        )
}

fn is_gerund_or_inf_verb(w: &str) -> bool {
    matches!(
        w,
        "stop" | "stopped" | "stops" | "remember" | "remembered" | "remembers" | "forget"
            | "forgot" | "forgets" | "try" | "tried" | "tries" | "regret" | "regretted" | "avoid"
            | "avoided" | "avoids" | "enjoy" | "enjoyed" | "enjoys" | "finish" | "finished"
            | "mind" | "keep" | "kept" | "consider" | "considered" | "suggest" | "suggested"
            | "admit" | "admitted" | "deny" | "denied" | "want" | "wanted" | "decide" | "decided"
            | "plan" | "planned" | "hope" | "hoped" | "refuse" | "refused" | "promise"
            | "promised" | "manage" | "managed" | "fail" | "failed"
    )
}
