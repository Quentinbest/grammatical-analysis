# PopClip integration for Grammatical Analysis

Install the extension in either of two ways.

## Option 1: Install the `.popclipext` bundle

Double-click `GrammaticalAnalysis.popclipext` in Finder. PopClip prompts you to install two actions, **Analyze Sentence** and **Lookup Word**.

## Option 2: Select the snippet below

Select the entire YAML block below in any macOS app while PopClip is running and click **Install Extension**.

```yaml
#popclip
name: Grammatical Analysis
identifier: com.grammatical-analysis.popclip
description: Analyze English sentence grammar or look up a word in Grammatical Analysis.
popclip version: 4225
actions:
  - title: Analyze Sentence
    icon: symbol:text.magnifyingglass
    requirements: [text]
    after: hide
    url: grammatical-analysis://analyze?text={popclip text}&sourceApp=PopClip
  - title: Lookup Word
    icon: symbol:book
    requirements: [text]
    regex: ^\s*\S+(?:\s+\S+){0,2}\s*$
    after: hide
    url: grammatical-analysis://lookup?text={popclip text}&sourceApp=PopClip
```

## Notes

- **Lookup Word** appears only when the selection contains 1 to 3 words.
- **Analyze Sentence** appears for any text selection.
- PopClip URL-encodes `{popclip text}` automatically before opening `grammatical-analysis://`.
