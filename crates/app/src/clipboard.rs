//! Where copied tables go. Word and Excel paste them as tables, which takes more
//! than the plain text that egui can copy.

use mimamsa_report::Copied;

pub enum Clipboard {
    /// Only remembered here, so that tests leave the computer's own alone.
    Kept(Option<Copied>),
    /// The computer's. It is held on to, since on Linux what was copied is
    /// gone as soon as nobody does.
    Computers(Option<arboard::Clipboard>),
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::Kept(None)
    }
}

impl Clipboard {
    pub fn computers() -> Self {
        Self::Computers(None)
    }

    pub(crate) fn put(&mut self, copied: Copied) -> Result<(), String> {
        let held = match self {
            Self::Kept(kept) => {
                *kept = Some(copied);
                return Ok(());
            }
            Self::Computers(held) => held,
        };
        let problem = |e: arboard::Error| format!("The table couldn't be copied: {e}");
        let clipboard = match held {
            Some(clipboard) => clipboard,
            none => none.insert(arboard::Clipboard::new().map_err(problem)?),
        };
        clipboard.set_html(copied.html, Some(copied.text)).map_err(problem)
    }

    /// The text on the computer's.
    #[cfg(target_os = "macos")]
    pub(crate) fn text(&mut self) -> Option<String> {
        let Self::Computers(held) = self else { return None };
        if held.is_none() {
            *held = arboard::Clipboard::new().ok();
        }
        held.as_mut()?.get_text().ok()
    }

    /// What was copied last, in a test.
    pub fn kept(&self) -> Option<&Copied> {
        if let Self::Kept(kept) = self { kept.as_ref() } else { None }
    }
}
