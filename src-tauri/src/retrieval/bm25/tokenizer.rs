pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii_buf = String::new();
    let mut cjk_run: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, tokens: &mut Vec<String>| {
        if buf.len() >= 2 {
            tokens.push(std::mem::take(buf));
        } else {
            buf.clear();
        }
    };

    let flush_cjk = |run: &mut Vec<char>, tokens: &mut Vec<String>| {
        if run.is_empty() {
            return;
        }
        for &ch in run.iter() {
            tokens.push(ch.to_string());
        }
        for win in run.windows(2) {
            let mut bigram = String::with_capacity(6);
            bigram.push(win[0]);
            bigram.push(win[1]);
            tokens.push(bigram);
        }
        run.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk_run, &mut tokens);
            ascii_buf.push(ch.to_ascii_lowercase());
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_run.push(normalize_cjk_char(ch));
        } else if ch == '\'' && !ascii_buf.is_empty() {
            // Keep contractions contiguous (e.g. shouldn't -> shouldnt).
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens);
            flush_cjk(&mut cjk_run, &mut tokens);
        }
    }

    flush_ascii(&mut ascii_buf, &mut tokens);
    flush_cjk(&mut cjk_run, &mut tokens);
    tokens
}

pub(super) fn is_english_stopword(token: &str) -> bool {
    matches!(
        token,
        "the" | "an" | "is" | "are" | "was" | "were" | "be" | "been" | "being"
            | "it" | "its" | "this" | "these" | "those" | "he" | "she" | "they"
            | "we" | "you" | "his" | "her" | "their" | "our" | "my" | "your"
            | "of" | "to" | "in" | "on" | "at" | "for" | "with" | "by" | "from"
            | "and" | "or" | "but" | "as" | "not" | "no"
    )
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF
    )
}

fn normalize_cjk_char(ch: char) -> char {
    match ch {
        '詞' => '词',
        '語' => '语',
        '動' => '动',
        '從' => '从',
        '關' => '关',
        '係' => '系',
        '簡' => '简',
        '減' => '减',
        '時' => '时',
        '態' => '态',
        '補' => '补',
        '飾' => '饰',
        '複' => '复',
        '數' => '数',
        '單' => '单',
        '問' => '问',
        '裝' => '装',
        '條' => '条',
        '設' => '设',
        '氣' => '气',
        '發' => '发',
        '現' => '现',
        '過' => '过',
        '來' => '来',
        '與' => '与',
        '為' => '为',
        '對' => '对',
        '經' => '经',
        '應' => '应',
        '當' => '当',
        '會' => '会',
        '這' => '这',
        '個' => '个',
        '們' => '们',
        '點' => '点',
        '節' => '节',
        '類' => '类',
        '種' => '种',
        '體' => '体',
        '義' => '义',
        '實' => '实',
        '際' => '际',
        '構' => '构',
        '組' => '组',
        '連' => '连',
        '轉' => '转',
        '變' => '变',
        '換' => '换',
        '選' => '选',
        '擇' => '择',
        '區' => '区',
        '別' => '别',
        '較' => '较',
        '強' => '强',
        '調' => '调',
        '處' => '处',
        '開' => '开',
        '無' => '无',
        '須' => '须',
        '雖' => '虽',
        '讓' => '让',
        '說' => '说',
        '話' => '话',
        '讀' => '读',
        '寫' => '写',
        '學' => '学',
        '習' => '习',
        '練' => '练',
        '題' => '题',
        '錯' => '错',
        '誤' => '误',
        _ => ch,
    }
}
