use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TtsAccent {
    Us,
    Uk,
}

impl Default for TtsAccent {
    fn default() -> Self {
        Self::Us
    }
}

impl TtsAccent {
    pub fn locale(self) -> &'static str {
        match self {
            Self::Us => "en-US",
            Self::Uk => "en-GB",
        }
    }

    pub fn parse(raw: Option<&str>) -> Self {
        match raw
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("uk" | "en-gb" | "gb") => Self::Uk,
            _ => Self::Us,
        }
    }
}

#[cfg(target_os = "macos")]
extern "C" {
    fn ga_tts_speak(
        text_utf8: *const std::ffi::c_char,
        locale_utf8: *const std::ffi::c_char,
        rate: f32,
    ) -> std::ffi::c_int;
    fn ga_tts_stop() -> std::ffi::c_int;
}

pub fn speak_offline(text: &str, accent: TtsAccent, rate: Option<f32>) -> Result<(), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("TTS text cannot be empty".into());
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        let c_text =
            CString::new(trimmed).map_err(|_| "TTS text contains NUL byte".to_string())?;
        let c_locale = CString::new(accent.locale()).expect("static locale valid");
        let resolved_rate = rate.unwrap_or(0.0).clamp(0.0, 1.0);
        let rc = unsafe { ga_tts_speak(c_text.as_ptr(), c_locale.as_ptr(), resolved_rate) };
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("AVSpeechSynthesizer returned error code {rc}"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (accent, rate);
        Err("Offline AVSpeechSynthesizer TTS is only available on macOS".into())
    }
}

pub fn stop_speaking() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = unsafe { ga_tts_stop() };
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_defaults_to_us_and_parses_uk_variants() {
        assert_eq!(TtsAccent::parse(None), TtsAccent::Us);
        assert_eq!(TtsAccent::parse(Some("us")), TtsAccent::Us);
        assert_eq!(TtsAccent::parse(Some("en-US")), TtsAccent::Us);
        assert_eq!(TtsAccent::parse(Some("uk")), TtsAccent::Uk);
        assert_eq!(TtsAccent::parse(Some("en-GB")), TtsAccent::Uk);
        assert_eq!(TtsAccent::Us.locale(), "en-US");
        assert_eq!(TtsAccent::Uk.locale(), "en-GB");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rapid_retrigger_switch_accent_and_stop_do_not_hang_or_fail() {
        assert!(speak_offline("   ", TtsAccent::Us, None).is_err());
        speak_offline("sanction", TtsAccent::Us, None).unwrap();
        speak_offline("sanction", TtsAccent::Uk, None).unwrap();
        speak_offline("The longitudinal study demonstrated clear gains.", TtsAccent::Us, None)
            .unwrap();
        stop_speaking().unwrap();
    }
}
