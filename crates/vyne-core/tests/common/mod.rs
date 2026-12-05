//! What the editor's tests share.

// Each test program uses a different part of this.
#![allow(dead_code)]

use std::path::PathBuf;

use vyne_core::*;

pub const A: SessionId = SessionId(1);
pub const B: SessionId = SessionId(2);

/// The keys the tests press. Vyne's own are bound in Scheme, which the core does not
/// have; `vyne-script` tests those.
const KEYS: [(&str, &str); 31] = [
    ("RET", "newline"),
    ("DEL", "delete-backward-char"),
    ("C-d", "delete-char"),
    ("<delete>", "delete-char"),
    ("C-/", "undo"),
    ("C-_", "undo"),
    ("C-x u", "undo"),
    ("C-M-_", "undo-redo"),
    ("C-f", "forward-char"),
    ("<right>", "forward-char"),
    ("C-b", "backward-char"),
    ("<left>", "backward-char"),
    ("C-n", "next-line"),
    ("<down>", "next-line"),
    ("C-p", "previous-line"),
    ("<up>", "previous-line"),
    ("C-a", "move-beginning-of-line"),
    ("<home>", "move-beginning-of-line"),
    ("C-e", "move-end-of-line"),
    ("<end>", "move-end-of-line"),
    ("M-<", "beginning-of-buffer"),
    ("M->", "end-of-buffer"),
    ("M-f", "forward-word"),
    ("M-b", "backward-word"),
    ("C-v", "scroll-up-command"),
    ("M-v", "scroll-down-command"),
    ("TAB", "insert-tab"),
    ("C-x C-s", "save-buffer"),
    ("C-x M-s", "save-buffer-anyway"),
    ("C-g", "keyboard-quit"),
    ("C-x C-c", "save-buffers-kill-client"),
];

/// The keys of a prompt.
const PROMPT_KEYS: [(&str, &str); 7] = [
    ("RET", "minibuffer-accept"),
    ("M-RET", "minibuffer-accept-input"),
    ("C-n", "minibuffer-next-candidate"),
    ("<down>", "minibuffer-next-candidate"),
    ("C-p", "minibuffer-previous-candidate"),
    ("<up>", "minibuffer-previous-candidate"),
    ("TAB", "minibuffer-insert-candidate"),
];

/// An editor with every command the core can run itself, under Emacs keys.
pub fn fresh() -> Editor {
    let mut editor = Editor::new();
    let definitions = helper_names()
        .map(|name| Definition {
            name: name.to_owned(),
            description: "A command of the tests.".to_owned(),
            category: "test".to_owned(),
            example: "C-g".to_owned(),
            interactive: name != SELF_INSERT,
            runs: Runs::Helper(name.to_owned()),
        })
        .collect();
    let global = KEYS.iter().map(|&bound| (None, bound));
    let prompt = PROMPT_KEYS.iter().map(|&bound| (Some(MINIBUFFER), bound));
    let bindings = global
        .chain(prompt)
        .map(|(keymap, (keys, command))| Binding {
            keymap: keymap.map(str::to_owned),
            keys: keys.to_owned(),
            command: command.to_owned(),
        })
        .collect();
    assert!(editor.handle(Event::Define { definitions }).is_empty());
    assert!(editor.handle(Event::Bind { bindings }).is_empty());
    editor
}

/// An editor with one session per given user, numbered from one.
pub fn editor(users: &[u64]) -> Editor {
    let mut editor = fresh();
    for (index, &user) in users.iter().enumerate() {
        let session = SessionId(index as u64 + 1);
        let effects = editor.handle(Event::SessionStarted { session, user });
        assert!(effects.is_empty());
    }
    editor
}

/// Presses a sequence such as `C-x C-s`.
pub fn press(editor: &mut Editor, session: SessionId, keys: &str) -> Vec<Effect> {
    Key::sequence(keys)
        .unwrap()
        .into_iter()
        .flat_map(|key| editor.handle(Event::Key { session, key }))
        .collect()
}

/// Types text one key at a time.
pub fn typed(editor: &mut Editor, session: SessionId, text: &str) {
    for c in text.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            c => KeyCode::Char(c),
        };
        let key = Key::new(code);
        editor.handle(Event::Key { session, key });
    }
}

pub fn buffer_of(editor: &Editor, session: SessionId) -> &OpenBuffer {
    let id = editor.session(session).unwrap().window().buffer;
    editor.buffer(id).unwrap()
}

pub fn text(editor: &Editor, session: SessionId) -> String {
    buffer_of(editor, session).buffer().text().to_string()
}

pub fn selection(editor: &Editor, session: SessionId) -> Selection {
    let view = editor.session(session).unwrap().window().view;
    buffer_of(editor, session)
        .buffer()
        .selection(view)
        .unwrap()
        .clone()
}

pub fn cursor(editor: &Editor, session: SessionId) -> usize {
    selection(editor, session).primary().head
}

/// Gives the session's window these selections, as a client would.
pub fn select(editor: &mut Editor, session: SessionId, ranges: &[(usize, usize)]) {
    let window = editor.session(session).unwrap().window();
    let (view, buffer) = (window.view, window.buffer);
    let ranges = ranges
        .iter()
        .map(|&(anchor, head)| SelectionRange::new(anchor, head))
        .collect();
    let version = editor.buffer(buffer).unwrap().buffer().version();
    let transaction = Transaction {
        view: Some(view),
        selection: Some(Selection::new(ranges, 0).unwrap()),
        ..Transaction::new(version, ChangeSet::default(), Origin::user(0))
    };
    let effects = editor.handle(Event::Edit {
        buffer,
        transaction,
    });
    assert!(effects.is_empty(), "{effects:?}");
}

pub fn messages(effects: &[Effect]) -> Vec<(SessionId, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Message { session, text } => Some((*session, text.clone())),
            _ => None,
        })
        .collect()
}

pub fn said(effects: &[Effect], session: SessionId, text: &str) -> bool {
    messages(effects).contains(&(session, text.to_owned()))
}

/// Opens a file for a session and answers the read with `contents`.
pub fn open(editor: &mut Editor, session: SessionId, path: &str, contents: &str) {
    let effects = editor.handle(Event::OpenFile {
        session,
        path: path.into(),
    });
    match effects[..] {
        // It is already open.
        [] => {}
        [Effect::ReadFile { request, .. }] => {
            editor.handle(read(request, path, contents));
        }
        _ => panic!("{effects:?}"),
    }
}

/// The answer to a read of `path` that found these contents.
pub fn read(request: RequestId, path: impl Into<PathBuf>, contents: &str) -> Event {
    let (text, format) = decode(contents.as_bytes()).unwrap();
    let file = LoadedFile {
        text,
        format,
        stamp: FileStamp::of(contents.as_bytes()),
    };
    let result = Ok(Loaded {
        new_format: Default::default(),
        settings: Default::default(),
        path: path.into(),
        file: Some(file),
        recovery: None,
    });
    Event::FileRead { request, result }
}

/// The answer to a read of a path where there is no file.
pub fn missing(request: RequestId, path: impl Into<PathBuf>) -> Event {
    let result = Ok(Loaded {
        new_format: Default::default(),
        settings: Default::default(),
        path: path.into(),
        file: None,
        recovery: None,
    });
    Event::FileRead { request, result }
}

/// The one write among the effects, as its request and the text to be written.
pub fn write_of(effects: &[Effect]) -> (RequestId, String) {
    let writes: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile {
                request, snapshot, ..
            } => Some((*request, snapshot.text.to_string())),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1, "{effects:?}");
    writes[0].clone()
}

pub fn written(editor: &mut Editor, request: RequestId) -> Vec<Effect> {
    editor.handle(Event::FileWritten {
        request,
        result: Ok(FileStamp::of(b"written")),
    })
}

/// A small xorshift generator, so that failures can be repeated from their seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}
