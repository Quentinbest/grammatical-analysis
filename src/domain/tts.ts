import { invoke } from "@tauri-apps/api/core";

export type TtsAccent = "us" | "uk";

const TTS_ACCENT_STORAGE_KEY = "ga_tts_accent";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function readStoredTtsAccent(): TtsAccent {
  try {
    if (typeof window !== "undefined" && "localStorage" in window) {
      const raw = window.localStorage.getItem(TTS_ACCENT_STORAGE_KEY);
      if (raw === "uk") {
        return "uk";
      }
    }
  } catch {
    // Ignore restricted storage in tests/non-browser environments.
  }
  return "us";
}

export function storeTtsAccent(accent: TtsAccent): void {
  try {
    if (typeof window !== "undefined" && "localStorage" in window) {
      window.localStorage.setItem(TTS_ACCENT_STORAGE_KEY, accent);
    }
  } catch {
    // Ignore restricted storage.
  }
}

export function speakOffline(text: string, accent?: TtsAccent): void {
  const trimmed = text.trim();
  if (!trimmed) {
    return;
  }
  const resolvedAccent = accent ?? readStoredTtsAccent();
  if (isTauriRuntime()) {
    void invoke("speak_text", { text: trimmed, accent: resolvedAccent, rate: null }).catch(() => {
      // Fallback silently if native TTS unavailable.
    });
    return;
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(trimmed);
    utterance.lang = resolvedAccent === "uk" ? "en-GB" : "en-US";
    window.speechSynthesis.speak(utterance);
  }
}

export function stopOfflineSpeech(): void {
  if (isTauriRuntime()) {
    void invoke("stop_speaking").catch(() => {});
    return;
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    window.speechSynthesis.cancel();
  }
}
