# URL scheme, PopClip, and Raycast integrations

Grammatical Analysis registers the `grammatical-analysis://` URL scheme on macOS so launcher tools can send text straight to the grammar analyzer or word popover.

## URL scheme reference

| Action | Format | Length limit |
| --- | --- | --- |
| Analyze sentence | `grammatical-analysis://analyze?text=<encoded>&sourceApp=<name>` | `text` <= 4,000 chars |
| Lookup word | `grammatical-analysis://lookup?text=<encoded>&contextSentence=<encoded>&sourceApp=<name>` | `text` <= 128 chars, `contextSentence` <= 2,000 chars |

### Encoding rules

- Percent-encode spaces as `%20`, literal `+` as `%2B`, and `&` as `%26`.
- Unencoded `+` decodes as a space under `application/x-www-form-urlencoded`.
- Duplicate `text`, `contextSentence`, or `sourceApp` query keys are rejected.
- Total URL length is capped at 32 KiB.
- Control characters and Unicode bidirectional override characters are stripped before display, while `<`, `>`, and `&` stay intact for surface fidelity and are escaped at the LLM prompt boundary.

## PopClip

Install the declarative extension from `integrations/popclip/GrammaticalAnalysis.popclipext` or select the `#popclip` YAML snippet in `integrations/popclip/README.md`.

## Raycast

Choose one of two installation paths.

1. **Extension (`integrations/raycast/`):** Import the directory into Raycast via **Import Extension** (`Analyze Sentence` and `Lookup Word`). Both commands read an optional argument or fall back to the active selection.
2. **Zero-build Script Commands (`integrations/raycast/scripts/`):** Point Raycast **Script Directories** at `integrations/raycast/scripts/`. Both scripts percent-encode input with `python3` `urllib.parse.quote`.

## Smoke test from Terminal

Verify the packaged macOS `.app` bundle after installing it.

```bash
open -a "Grammatical Analysis" "grammatical-analysis://analyze?text=I%20saw%20the%20man%20with%20the%20telescope.&sourceApp=CLI"
open -a "Grammatical Analysis" "grammatical-analysis://lookup?text=sanction&sourceApp=CLI"
```
