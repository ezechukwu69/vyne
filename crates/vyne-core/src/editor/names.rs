//! The names of settings, faces, commands, modes and hooks, offered in Vyne's own
//! Scheme where a call is being given one. No language server is needed.

use super::Editor;
use crate::modes::{HOOKS, exit_hook, mode_hook};

/// The major mode whose buffers hold Vyne's Scheme.
pub(super) const SCHEME: &str = "scheme-mode";

/// What a call is being given the name of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Setting,
    Face,
    Command,
    Mode,
    Hook,
}

/// What the argument written at the end of `code` names, going by the call it is in
/// and how many arguments of that come before it.
fn named(code: &str) -> Option<Named> {
    let call = unclosed(code)?;
    let (head, before) = call.split_first()?;
    Some(match (*head, before) {
        ("set-setting!" | "setting" | "setting-documentation" | "document-setting!", [])
        | ("buffer-setting" | "set-setting-for!" | "unset-setting-for!", [_]) => Named::Setting,
        ("set-face!", []) | ("font-lock!", [_, _, _]) => Named::Face,
        ("bind-key" | "run-command!", [_]) | ("bind-key-in", [_, _]) => Named::Command,
        ("add-hook!" | "remove-hook!", []) | ("run-hooks!", [_]) => Named::Hook,
        ("set-major-mode!" | "set-minor-mode!" | "toggle-minor-mode!" | "file-mode!", [_])
        | ("documentation-source!", [])
        | ("list", ["'mode" | "\"mode\""])
        | ("mode", []) => Named::Mode,
        _ => return None,
    })
}

/// The words of the innermost call left open at the end of `code`, those wholly
/// written before its end. A call within it counts as one word.
///
/// shortcut: block comments and `#;` are read as code, and so is what follows a
/// string that begins before `code` does.
fn unclosed(code: &str) -> Option<Vec<&str>> {
    // Each open list: where it begins, and its words so far.
    let mut open: Vec<(usize, Vec<&str>)> = Vec::new();
    let mut chars = code.char_indices().peekable();
    // Where the word being read begins.
    let mut word = None;
    while let Some((at, c)) = chars.next() {
        let ends = c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '"' | ';');
        // The character of `#\(` is part of a word.
        if c == '\\' && word.is_some() {
            chars.next();
            continue;
        }
        if !ends {
            word.get_or_insert(at);
            continue;
        }
        // A quote before a list or a string is part of it.
        let quotes = |word: &str| word.chars().all(|c| matches!(c, '\'' | '`' | ',' | '#'));
        if let (Some(from), Some((_, words))) = (word.take(), open.last_mut())
            && !(matches!(c, '(' | '[' | '"') && quotes(&code[from..at]))
        {
            words.push(&code[from..at]);
        }
        match c {
            '(' | '[' => open.push((at, Vec::new())),
            ')' | ']' => {
                if let Some((from, _)) = open.pop()
                    && let Some((_, words)) = open.last_mut()
                {
                    words.push(&code[from..=at]);
                }
            }
            '"' => {
                let mut escaped = false;
                let closes = chars.find(|&(_, c)| {
                    let closes = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    closes
                });
                // One left open is what is being written.
                if let Some((end, _)) = closes
                    && let Some((_, words)) = open.last_mut()
                {
                    words.push(&code[at..=end]);
                }
            }
            ';' => while chars.next_if(|&(_, c)| c != '\n').is_some() {},
            _ => {}
        }
    }
    open.pop().map(|(_, words)| words)
}

impl Editor {
    /// The names that can be written after `code`, which is Scheme, each with what it
    /// is a name of.
    pub(super) fn names(&self, code: &str) -> Vec<(String, &'static str)> {
        let Some(named) = named(code) else {
            return Vec::new();
        };
        let all = |names: Vec<String>, what| names.into_iter().map(|one| (one, what)).collect();
        match named {
            Named::Setting => {
                let names = self.style.settings().map(|(name, _)| name.to_owned());
                all(names.collect(), "setting")
            }
            Named::Face => all(self.style.face_names(), "face"),
            Named::Command => {
                let names = self.registry.iter().map(|command| command.name.clone());
                let names = names.filter(|name| !name.starts_with('%'));
                all(names.collect(), "command")
            }
            Named::Mode => {
                let names = self.modes.iter().map(|mode| mode.name.clone());
                all(names.collect(), "mode")
            }
            Named::Hook => {
                let of_modes = self.modes.iter().flat_map(|mode| {
                    let name = &mode.name;
                    [mode_hook(name), exit_hook(name)]
                });
                let names = HOOKS.iter().map(|hook| (*hook).to_owned());
                all(names.chain(of_modes).collect(), "hook")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_says_what_the_argument_being_written_names() {
        let is = |code, what| assert_eq!(named(code), what, "{code}");
        is("(set-setting! 'font", Some(Named::Setting));
        is("(set-setting! 'font-size ", None);
        is("(foo \")\") ; (bar\n(setting \"the", Some(Named::Setting));
        is("(set-setting-for! (list 'mode 'ru", Some(Named::Mode));
        is(
            "(set-setting-for! (list 'mode 'rust-mode) 'wr",
            Some(Named::Setting),
        );
        is("(bind-key \"C-c \\\" (\" 'sav", Some(Named::Command));
        is("(bind-key \"C-c", None);
        is("(when (char=? c #\\() (set-face! 'cur", Some(Named::Face));
        is("(add-hook! 'ru", Some(Named::Hook));
        is("(list 'other 'x", None);
        is("(set-setting! 'a 1) set", None);
        is(
            "(set-setting-for! '(mode rust-mode) 'wr",
            Some(Named::Setting),
        );
        is("(set-setting-for! '(mode ru", Some(Named::Mode));
    }
}
