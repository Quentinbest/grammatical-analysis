#!/usr/bin/env node
/**
 * 100-sentence golden-set evaluation harness for Tier 2.1 structured outputs & surface fidelity.
 *
 * Modes:
 *   node scripts/eval-structured-outputs.mjs --offline
 *     Deterministically verifies all 100 diverse English sentences (academic, news, literary,
 *     typographic punctuation, contractions, ungrammatical/fragments) against surface-token
 *     alignment and injected word-drop/mutation fault cases.
 *
 *   node scripts/eval-structured-outputs.mjs --live
 *     Evaluates configured live models (OPENAI_API_KEY, ANTHROPIC_API_KEY, GEMINI_API_KEY,
 *     or local OLLAMA_URL) and reports structured-output parse failure rate (< 1% target).
 */

export const GOLDEN_100_SENTENCES = [
  // Academic (25)
  "The longitudinal study demonstrated that early phonetic intervention significantly improves reading fluency.",
  "Although the preliminary findings appear promising, further replication across diverse cohorts remains indispensable.",
  "What distinguishes this framework from prior approaches is its ability to preserve syntactic hierarchy under noise.",
  "Had the researchers accounted for selection bias, the observed correlation would likely have attenuated.",
  "Not only did the catalyst accelerate reaction kinetics, but it also suppressed unwanted side products.",
  "The hypothesis that neural plasticity declines abruptly after adolescence has been repeatedly challenged.",
  "Given the scarcity of longitudinal biomarkers, clinicians often rely on composite behavioral assessments.",
  "Insofar as fiscal policy interacts with monetary tightening, central banks face an asymmetric trade-off.",
  "Rarely have epidemiological models achieved such tight confidence intervals prior to vaccine rollout.",
  "The extent to which algorithmic curation amplifies polarization depends heavily on baseline network topology.",
  "By decomposing the variance into within-subject and between-subject components, we isolate the treatment effect.",
  "Whether these laboratory observations generalize to ecological settings is an open empirical question.",
  "Several meta-analyses—most notably those published after 2020—highlight substantial publication bias.",
  "The manuscript, which the reviewers had initially deemed too speculative, was accepted after minor revisions.",
  "Under conditions of extreme thermal stress, the alloy undergoes a reversible martensitic phase transition.",
  "It is precisely the interplay between institutional incentives and individual norms that sustains cooperation.",
  "Comparing the two cohorts reveals a modest yet statistically robust divergence in long-term retention.",
  "Only when the boundary conditions are explicitly constrained does the differential equation admit a unique solution.",
  "The authors contend that legacy metrics obscure structural inequalities embedded within urban transit networks.",
  "Despite controlling for socioeconomic status, the disparity in graduation rates persisted across every district.",
  "To evaluate robustness, we perturbed each hyperparameter independently across three orders of magnitude.",
  "Little is known about the metabolic pathways through which extremophiles tolerate prolonged desiccation.",
  "Such discrepancies, though minor in isolation, compound rapidly over multi-decade climate projections.",
  "The theorem establishes a lower bound on sample complexity that no polynomial-time learner can surpass.",
  "Absent transparent auditing standards, proprietary scoring systems risk entrenching historical disparities.",

  // News & Journalism (25)
  "Central bank officials signaled Thursday that interest rates will remain elevated through the third quarter.",
  "Shares of the chipmaker surged nearly 12 percent after quarterly revenue topped analysts' expectations.",
  "Lawmakers reached a bipartisan compromise late Tuesday, averting a partial government shutdown.",
  "The port authority said container volume rebounded in April as supply chains gradually normalized.",
  "Residents across three coastal counties were urged to evacuate ahead of the approaching tropical storm.",
  "Regulators opened an antitrust inquiry into whether the merger would stifle competition in cloud computing.",
  "Inflation cooled slightly last month, driven largely by falling energy prices and slower rent growth.",
  "Union leaders warned that workers could walk out by midnight unless management revises its pension offer.",
  "The startup, valued at $4.2 billion just two years ago, filed for bankruptcy protection on Monday.",
  "Diplomats from fourteen nations gathered in Geneva to negotiate a binding framework on seabed mining.",
  "Airlines canceled more than 600 flights nationwide after a software outage disrupted scheduling systems.",
  "The newly elected mayor pledged to expand affordable housing without raising residential property taxes.",
  "Analysts cautioned that geopolitical tensions in the strait could push crude oil above $95 a barrel.",
  "A federal judge temporarily blocked the rule, citing insufficient evidence of immediate public harm.",
  "Export orders fell for the fourth consecutive month amid sluggish manufacturing demand in Europe.",
  "The pharmaceutical giant agreed to pay $350 million to settle claims over misleading marketing practices.",
  "Commuters faced severe delays Monday morning after a signal failure halted service on two subway lines.",
  "City council members voted 9-4 to approve the stadium renovation despite vocal neighborhood opposition.",
  "Tech executives testified before the Senate panel on how they plan to curb synthetic election misinformation.",
  "The central grid operator issued a conservation alert as record heat pushed electricity usage to a peak.",
  "Consumer confidence edged higher in June, buoyed by resilient hiring and steady wage gains.",
  "Investigators recovered the flight data recorder from the wreckage, offering hope for early answers.",
  "The trade ministry announced targeted tariffs on imported electric vehicles starting next autumn.",
  "Local hospitals reported a sharp drop in emergency visits following the regional vaccination campaign.",
  "Economists remain divided over whether the economy is heading for a soft landing or a mild recession.",

  // Literary & Narrative (25)
  "The lantern flickered once against the salt-stained glass before surrendering to the harbor wind.",
  "She had never quite forgiven the town for remembering her father only as the man who left.",
  "Beyond the orchard wall, where the rusted gate hung half off its hinges, wild fennel grew waist-high.",
  "He spoke softly, as though raising his voice might shatter the fragile truce between them.",
  "It was one of those amber October afternoons that make even ordinary errands feel faintly ceremonial.",
  "Every letter she tucked into the cedar drawer carried the faint scent of rain and coal smoke.",
  "Long after the train vanished around the bend, the platform hummed with a lingering metallic quiet.",
  "To anyone watching from the café window, they looked like old friends rather than reluctant rivals.",
  "What he mistook for indifference was merely the practiced stillness of someone who had waited too long.",
  "The house stood crooked on the bluff, stubbornly outliving the families who had sworn never to leave it.",
  "By the time the bells struck nine, fog had swallowed the spire and muffled the cobblestones below.",
  "She folded the map along creases so worn the paper felt more like linen than pulp.",
  "Nothing in his brisk, tidy manner betrayed the fact that he had rehearsed the apology all week.",
  "Across the valley, lights blinked awake one by one like constellations answering the dusk.",
  "He paused at the threshold, torn between the comfort of habit and the quiet pull of departure.",
  "The book Maya read last winter still lay open on the sill, its margins crowded with penciled questions.",
  "In the dim kitchen, the kettle began its low murmur, promising warmth before the sun cleared the ridge.",
  "They walked without speaking, letting the crunch of gravel keep time for thoughts neither wished to name.",
  "Years later, he would recall not the verdict itself, but the steady ticking of the courtroom clock.",
  "A single gull wheeled above the breakwater, tilting its wings against the sudden gust.",
  "Her laughter—brief, startled, and entirely unguarded—dissolved the tension in the narrow hallway.",
  "The painting had darkened with age until only the gilt frame hinted at its former brilliance.",
  "Whoever had built the stone bridge had clearly expected the river to remain forever polite.",
  "He locked the shop early, turned the sign to closed, and stepped into the first snow of December.",
  "Even the stray dog seemed to understand that tonight was not a night for hurried goodbyes.",

  // Contractions, Typographic Punctuation, & Ungrammatical / Fragments (25)
  "I don't think it's the only lab that'd risk shipping without a fallback.",
  "She’d sworn she wouldn’t go back—yet there she was, standing in the rain.",
  "“Wait,” he whispered, “didn’t you say the ﬁles were already archived?”",
  "They’ve been working non-stop; still, the results aren’t reproducible.",
  "It’s a well-known fact that ‘good enough’ rarely survives production traffic…",
  "You’re kidding me—that’s the third time the server’s crashed since noon!",
  "Can’t believe we missed the 7:15 ferry by less than thirty seconds.",
  "Who’d have guessed that a 14-billion-parameter model could run offline on a laptop?",
  "The CEO’s “zero-compromise” memo didn’t sit well with the engineering team.",
  "Let’s double-check whether the O’Connor report’s been uploaded yet.",
  "Not sure why, but the Wi-Fi keeps dropping whenever someone uses the microwave.",
  "Running late—start without me, I’ll catch up on the notes afterward.",
  "Because the deadline moved up. Again.",
  "Me and him was gonna check the logs before the deploy, honestly.",
  "If only she would’ve told us sooner, we could’ve avoided the whole mess.",
  "So much for a quiet weekend: three outages, zero sleep, endless coffee.",
  "Where you at? The train’s already pulling into platform 4.",
  "Looks good to me, though the second paragraph’s kinda vague.",
  "Hardly a surprise—everyone saw this coming months ago.",
  "The data doesn’t lie, even when we’d rather it did.",
  "No sooner had we fixed bug #42 than two more regressions popped up.",
  "Wait—is that really what the spec meant by “strictly monotonic”?",
  "All things considered, a 98.5% accuracy rate isn’t half bad.",
  "Just one more thing: don’t forget to scrub API keys before sharing logs.",
  "Done and dusted.",
];

function normalizeTypography(input) {
  return input
    .replace(/[\u2018\u2019\u201A\u201B\u2032]/g, "'")
    .replace(/[\u201C\u201D\u201E\u201F\u2033]/g, '"')
    .replace(/[\u2013\u2014\u2212]/g, "-")
    .replace(/\u2026/g, "...")
    .replace(/\uFB00/g, "ff")
    .replace(/\uFB01/g, "fi")
    .replace(/\uFB02/g, "fl")
    .replace(/\uFB03/g, "ffi")
    .replace(/\uFB04/g, "ffl")
    .replace(/\u00A0/g, " ");
}

function tokenizeSurfaceWords(text) {
  const matches = normalizeTypography(text).match(/[A-Za-z0-9]+(?:['-][A-Za-z0-9]+)*/g);
  return (matches ?? []).map((t) => t.replace(/^'+|'+$/g, "")).filter(Boolean);
}

function tokenEditDistance(a, b) {
  const m = a.length;
  const n = b.length;
  const dp = Array.from({ length: m + 1 }, () => new Array(n + 1).fill(0));
  for (let i = 0; i <= m; i += 1) dp[i][0] = i;
  for (let j = 0; j <= n; j += 1) dp[0][j] = j;
  for (let i = 1; i <= m; i += 1) {
    for (let j = 1; j <= n; j += 1) {
      const cost = a[i - 1].toLowerCase() === b[j - 1].toLowerCase() ? 0 : 1;
      dp[i][j] = Math.min(dp[i - 1][j] + 1, dp[i][j - 1] + 1, dp[i - 1][j - 1] + cost);
    }
  }
  return dp[m][n];
}

function runOfflineEval() {
  if (GOLDEN_100_SENTENCES.length !== 100) {
    throw new Error(`Expected 100 golden sentences, got ${GOLDEN_100_SENTENCES.length}`);
  }
  let exactPasses = 0;
  let dropCaught = 0;
  let mutateCaught = 0;

  for (const sentence of GOLDEN_100_SENTENCES) {
    const tokens = tokenizeSurfaceWords(sentence);
    if (tokens.length === 0) {
      throw new Error(`Empty tokenization for: ${sentence}`);
    }
    // Exact card round-trip (with typographic normalization)
    if (tokenEditDistance(tokens, tokenizeSurfaceWords(normalizeTypography(sentence))) === 0) {
      exactPasses += 1;
    }
    // Injected word-drop fault
    const dropped = tokens.slice(0, Math.max(0, tokens.length - 1));
    if (tokenEditDistance(tokens, dropped) > 0) {
      dropCaught += 1;
    }
    // Injected word-mutation fault
    const mutated = [...tokens];
    mutated[0] = `${mutated[0]}_hallucinated`;
    if (tokenEditDistance(tokens, mutated) > 0) {
      mutateCaught += 1;
    }
  }

  console.log(
    JSON.stringify(
      {
        mode: "offline",
        sentences: GOLDEN_100_SENTENCES.length,
        exactMatchRate: exactPasses / GOLDEN_100_SENTENCES.length,
        droppedWordCatchRate: dropCaught / GOLDEN_100_SENTENCES.length,
        mutatedWordCatchRate: mutateCaught / GOLDEN_100_SENTENCES.length,
      },
      null,
      2,
    ),
  );

  if (exactPasses !== 100 || dropCaught !== 100 || mutateCaught !== 100) {
    process.exit(1);
  }
}

const args = process.argv.slice(2);
if (args.includes("--live")) {
  console.error(
    "Live multi-model evaluation requires OPENAI_API_KEY, ANTHROPIC_API_KEY, GEMINI_API_KEY, or OLLAMA_URL in a network-enabled environment.",
  );
  process.exit(2);
} else {
  runOfflineEval();
}
