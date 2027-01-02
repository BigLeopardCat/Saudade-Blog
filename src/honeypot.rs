//! Lightweight form-field honeypot detection for automated spam bots.
//!
//! Legitimate browsers keep the visually-hidden `website_url` field empty; bots
//! that blindly populate every input trigger a shadow-drop (no DB write, no AI
//! review spend, structured warning log) so scripts do not immediately adapt.

pub fn triggered(field: Option<&str>) -> bool {
    field.is_some_and(|raw| !raw.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::triggered;

    #[test]
    fn empty_or_whitespace_does_not_trigger() {
        assert!(!triggered(None));
        assert!(!triggered(Some("")));
        assert!(!triggered(Some("   \t\n ")));
    }

    #[test]
    fn populated_decoy_triggers() {
        assert!(triggered(Some("https://spam.example")));
        assert!(triggered(Some("x")));
    }
}
