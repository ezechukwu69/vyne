//! Vyne's own commands and keys, as `commands.scm` declares them.

use crate::common;

use common::*;
use vyne_core::*;
use vyne_script::steel::steel_vm::register_fn::RegisterFn;

/// The commands that must not wait for Scheme: those of keys pressed while writing.
const KEY_PRESS: [&str; 51] = [
    "self-insert-command",
    "newline",
    "delete-backward-char",
    "delete-char",
    "forward-char",
    "backward-char",
    "next-line",
    "previous-line",
    "move-beginning-of-line",
    "move-end-of-line",
    "beginning-of-buffer",
    "end-of-buffer",
    "minibuffer-accept",
    "minibuffer-accept-input",
    "minibuffer-next-candidate",
    "minibuffer-previous-candidate",
    "minibuffer-insert-candidate",
    "minibuffer-backward-delete",
    "forward-word",
    "backward-word",
    "scroll-up-command",
    "scroll-down-command",
    "insert-tab",
    "isearch-forward",
    "isearch-backward",
    "isearch-forward-regexp",
    "isearch-backward-regexp",
    "isearch-delete-char",
    "isearch-exit",
    "isearch-toggle-regexp",
    "isearch-toggle-case-fold",
    "isearch-ring-retreat",
    "isearch-ring-advance",
    "universal-argument",
    "digit-argument",
    "negative-argument",
    "newline-and-indent",
    "indent-for-tab",
    "complete",
    "completion-next",
    "completion-previous",
    "completion-accept",
    "completion-accept-chosen",
    "completion-close",
    "snippet-next-place",
    "snippet-previous-place",
    "apply-server-changes",
    "discard-server-changes",
    "add-cursor-below",
    "add-cursor-above",
    "add-cursor-on-each-line",
];

#[test]
fn every_command_is_documented_and_every_key_runs_one() {
    let s = Server::new();
    let registry = s.editor.registry();
    for command in registry.iter() {
        assert!(command.description.ends_with('.'), "{}", command.name);
        // Typing, and the keys of a prompt, a search, an argument or the list of
        // completions, are no use picked from a list.
        let kept = ["prompts", "isearch", "arguments", "completion-list"];
        let kept = kept.contains(&command.category.as_str());
        let offered = command.name != SELF_INSERT && !kept;
        assert_eq!(command.interactive, offered, "{}", command.name);
        let rust = matches!(command.run, Run::Rust(_));
        assert_eq!(
            rust,
            KEY_PRESS.contains(&command.name.as_str()),
            "{}",
            command.name
        );
    }
    // Every helper the core has is declared, or replaced by Scheme.
    for helper in helper_names() {
        assert!(registry.get(helper).is_some(), "{helper}");
    }
    for (_, keys, command) in bindings(&s.editor) {
        // A build without the board keeps its modes' keys and has none of its commands.
        let off = !cfg!(feature = "board") && command.contains("board-");
        assert!(
            off || registry.get(command).is_some(),
            "{keys:?} runs {command}"
        );
    }
}

/// Every binding, with the name of its keymap unless it is the global one.
fn bindings(editor: &Editor) -> Vec<(Option<&str>, &[Key], &str)> {
    let global = editor
        .keymap()
        .bindings()
        .map(|(keys, to)| (None, keys, to));
    let named = editor
        .keymaps()
        .flat_map(|(name, map)| map.bindings().map(move |(keys, to)| (Some(name), keys, to)));
    global.chain(named).collect()
}

/// The user page lists every command with its keys.
#[test]
fn the_documented_keys_are_the_bound_ones() {
    let page = include_str!("../../../docs/site/keys.md");
    let s = Server::new();
    let mut lacking = Vec::new();
    for command in s.editor.registry().iter() {
        let mut keys: Vec<String> = bindings(&s.editor)
            .into_iter()
            .filter(|&(_, _, bound)| bound == command.name)
            .map(|(_, keys, _)| {
                let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
                // A bar would end the table's cell.
                format!("`{}`", keys.join(" ").replace('|', "\\|"))
            })
            .collect();
        keys.sort();
        // A key bound both everywhere and in a keymap is listed once.
        keys.dedup();
        let row = format!(
            "| `{}` | {} | {} |",
            command.name,
            keys.join(", "),
            command.description
        );
        if !page.contains(&row) {
            lacking.push(row);
        }
    }
    assert!(
        lacking.is_empty(),
        "docs/site/keys.md lacks:\n{}",
        lacking.join("\n")
    );
}

/// The example in help is a key sequence that shows the command doing something.
#[test]
fn every_built_in_example_runs_its_command_without_complaint() {
    let commands: Vec<Command> = Server::new().editor.registry().iter().cloned().collect();
    // VYNE_EXAMPLES=search runs the examples of one category only, for a quick check.
    let only = std::env::var("VYNE_EXAMPLES").ok();
    let commands: Vec<Command> = commands
        .into_iter()
        .filter(|command| only.as_ref().is_none_or(|only| command.category == *only))
        // The % commands are for other commands to run; M-x does not offer them.
        .filter(|command| !command.name.starts_with('%'))
        .collect();
    // VYNE_EXAMPLES_SHARD=2/4 runs the second quarter, so CI can split them across jobs.
    let shard = std::env::var("VYNE_EXAMPLES_SHARD")
        .ok()
        .filter(|shard| !shard.is_empty());
    let shard = shard.map(|shard| {
        let (one, of) = shard
            .split_once('/')
            .expect("VYNE_EXAMPLES_SHARD is like 2/4");
        let number = |text: &str| {
            text.parse::<usize>()
                .expect("VYNE_EXAMPLES_SHARD is numbers")
        };
        (number(one) - 1, number(of))
    });
    let commands: Vec<Command> = commands
        .into_iter()
        .enumerate()
        .filter(|(at, _)| shard.is_none_or(|(one, of)| at % of == one))
        .map(|(_, command)| command)
        .collect();
    // Each example starts its own engine, so they run on every core at once.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    // Every failure is listed, not only the first of each thread.
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(command) =
                    commands.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let ran = std::panic::catch_unwind(|| run_example(command));
                    if ran.is_err() {
                        failed.lock().unwrap().push(command.name.clone());
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{failed:?}");
}

fn run_example(command: &Command) {
    {
        let mut s = Server::new();
        // The commands about recovered text need there to be some.
        let kept = command.name.contains("recover").then_some("kept");
        s.open_with(A, "/example", "", kept);
        // A window this small gives the examples that scroll somewhere to go. One
        // to be split above another needs room for both.
        let rows = match command.name.as_str() {
            "split-window-below" => 5,
            "evil-window-down"
            | "evil-window-up"
            | "evil-window-taller"
            | "evil-window-shorter" => 9,
            "enlarge-window" | "popup-window" | "dock-popup" => 9,
            name if name.starts_with("popup-to-") => 9,
            _ => 2,
        };
        let viewport = Event::Viewport { session: A, rows };
        assert!(s.editor.handle(viewport).is_empty());
        // Evil's keys are there once it is on.
        if command.category == "evil" && command.name != "evil-mode" {
            for key in Key::sequence("M-x e v i l - m o d e RET").unwrap() {
                s.send(Event::Key { session: A, key });
                s.settle();
            }
        }
        // Project search needs a project, and the known ones are read from the state
        // directory, so a test of its own is given one rather than the machine's.
        let project = (command.category == "search").then(|| {
            let root = std::env::temp_dir().join(format!(
                "vyne-built-ins-{}-{}",
                std::process::id(),
                command.name
            ));
            std::fs::create_dir_all(root.join("state")).unwrap();
            std::fs::write(root.join("notes.txt"), "an example line\n").unwrap();
            let (state, root) = (root.join("state"), root);
            s.eval(&format!(
                "(begin (set-setting! 'project-state-directory \"{}\") (remember-project! \"{}\"))",
                state.display(),
                root.display()
            ))
            .unwrap();
            root
        });
        // Opening it may be remarked on.
        s.heard();
        let keys = Key::sequence(&command.example).unwrap();
        let bound = bindings(&s.editor).into_iter().any(|(_, bound, name)| {
            name == command.name && keys.windows(bound.len()).any(|part| part == bound)
        });
        // A command without keys is run by its name.
        let letters: Vec<String> = command.name.chars().map(String::from).collect();
        let named = command.example == format!("M-x {} RET", letters.join(" "));
        let runs_it = bound || named;
        assert!(
            runs_it || command.name == SELF_INSERT,
            "{}: {}",
            command.name,
            command.example
        );
        for key in keys {
            s.send(Event::Key { session: A, key });
            s.settle();
        }
        // Some commands say what they did.
        let done = [
            "Quit",
            "Evil on",
            "Recording @",
            "Recorded @",
            "Recovered.",
            // Which state of the text going through the undo history came to.
            "State ",
            "Discarded ",
            "Text s",
            // What toggle-relative-line-numbers says it did.
            "Line numbers ",
            // The commands of a directory listing, run where there is none.
            "Not a directory listing",
            "No names are being edited here",
            // The review commands run in a buffer that is not one.
            "Not a review",
            // Reloading, with no views to reload.
            "Nothing to reload",
            // A key on a line of the explorer that names no file.
            "No file on this line",
            "Filter",
            "Nothing to paste",
            "The kill ring is empty",
            // Filling, removing repeats and reindenting, run in an empty buffer.
            "No text to fill here",
            "Removed ",
            "Nothing was yanked to reindent",
            // http-environment-file, run in a buffer whose folder cannot be written.
            "/http-client.env.json was not written",
            // The examples run where none may have been set.
            "No bookmarks",
            // The Jujutsu commands, run in a buffer that is not its status, or with nothing chosen.
            "Not a Jujutsu buffer",
            // The diff editor's keys, run in a buffer that is not one.
            "Put the cursor on a file, item, hunk or line of the change",
            "No more here",
            "No bookmark chosen",
            "No bookmark created",
            "End of buffer",
            "That is a Git action and this is a Jujutsu repository",
            "Nothing pushed",
            "Nothing squashed",
            "Nothing rebased",
            "Nothing spun off",
            "Nothing locked",
            "Nothing moved",
            "Choose one of: its descendants (- s) or its whole branch (- b)",
            "Choose one of: after (- A) or before (- B) the destination",
            "No workspace added",
            // The agent commands, run where no agent panel or session is open.
            "No agent panel is open",
            "No session is chosen",
            "This agent offers no choice of model",
            // The key question of a login, asked where none is waiting.
            "No login is waiting for a key file",
            // The browse-url prompt's answer, run where nothing was asked.
            "Not a web address",
            // A list of bookmarks run where there are none.
            "No bookmark on this line",
            "No bookmarks are flagged",
            // The examples run in one window.
            "No window beside this one",
            // Evil, with nothing to have done again or to find.
            "No command line has been run",
            "No file name at the cursor",
            "The character is number",
            // The examples run in the root of the file system.
            "Already at the top",
            "In the top folder",
            // The importer, in a buffer that is empty.
            "This buffer is not a theme file",
            // The examples run in a buffer without a grammar or a way to write comments.
            "This buffer has no syntax",
            // An empty buffer has no lines indented under another.
            "Nothing to fold here",
            "Nothing to take back",
            "This buffer has no comment syntax",
            // The buffer the examples run in is in no project.
            "No project is known yet",
            // The examples run in the only window, with its only tab.
            "This is the window's only tab",
            "There is no other window to move the tab to",
            // And in the only workspace.
            "This is the only workspace",
            // The session commands, where no earlier run left one.
            "There is no earlier session to restore",
            "No earlier session to forget",
            "Session saved",
            // Nothing has been compiled, and the buffer is not the output of it.
            "Nothing has been compiled yet",
            "No process is running in *compilation*",
            "No more errors",
            "No errors before this one",
            "This is for the output in *compilation*",
            // And no snippet being filled in.
            "No snippet is being filled in",
            // And has no language server.
            "No diagnostics in this buffer",
            "No language server serves this buffer",
            "Nowhere to go back to",
            "Inline diagnostics off",
            "Inline diagnostics under the lines",
            "No code lens on this line",
            "Code lenses off",
            "Inlay hints on",
            "Tab line off",
            "Workspace bar off",
            "No language server has logged anything",
            "No changes of yours wait to be made",
            "No differences in this buffer",
            "No heading of a diff here",
            // Evil's, in a buffer with nothing compiled, wrong or typed before.
            "No more errors",
            "No diagnostics on this line",
            "At the newest change",
            "Nothing has been typed yet",
            "The argument list is empty",
            "This buffer has no syntax",
            // Evil's refresh, in a buffer that is no listing.
            "Nothing to read again here",
            "No language server is asking anything",
            "Indent guides every 4 columns",
            // What markdown-live-toggle says it did.
            "Markdown drawn as it is written",
            "This buffer is read-only",
            // The examples run in a buffer that is in no repository.
            "Git says nothing of this buffer",
            "No change at the cursor",
            // The examples run in a server that keeps no packages.
            "Nothing to fetch",
            // No agent runs where the examples run.
            "The agent has made no plan to edit",
            "No earlier agent session to resume",
            "No agent has been started in a terminal",
            "The agent has written nothing to undo",
            "No package waits for another",
            "No package has an address to update from",
            "packages.lock names no package",
            "Every package is ",
            "There is nothing to roll back",
            // The examples run in a buffer that is no compilation.
            "This is for the output of a compilation",
            // Nothing is being debugged where the examples run.
            "No debug session in this project",
            "No debug configuration or adapter for this buffer",
            "Nothing was debugged here yet",
            "No Flutter app is being debugged here",
            "Following the output",
            "Not following the output",
            "No window of code to go back to",
            // Nothing is declared in a server that has no plugins.
            "no context menu entries here",
            "no status item can be clicked",
            // The project search runs in the background and may not have ended.
            "Wait for the search to end",
            "That search is gone",
            "Not a results buffer",
            "Not on a match",
            "No more matches",
            "No project to search",
            "Nothing to undo from here",
            "No match selected",
            "No match chosen",
            // The project commands, run where there is no project.
            "/ is in no project",
            // The start screen's RET, run where it is not open.
            "Nothing here to do",
            // Its numbers, where no project or board is known.
            "No such project here",
            // The version control commands, run in a buffer that is no repository's,
            // with nothing asked, written or waiting.
            "Not in a repository",
            "No commit given",
            "No range given",
            "No file given",
            "No branch given",
            "Nothing reset",
            "Nothing was done",
            "Check out, cherry-pick, revert or reset from a commit",
            "Not a file of a repository",
            "No commit is waiting",
            "No push is waiting",
            "No commit is being written",
            "Nothing is being written",
            "Nothing committed",
            "A pull request is given by its number",
            // Branches and worktrees, run in no repository's buffer with nothing chosen.
            "Branches and worktrees are of a repository",
            "No branch is chosen",
            "No worktree is chosen",
            "No branch chosen",
            "No branch made",
            "No worktree made",
            "No worktree chosen",
            "No upstream chosen",
            "Nothing renamed",
            "Nothing done",
            // Fetch, pull, push, merge, rebase and the process buffer, with nothing chosen.
            "No remote chosen",
            "Nothing was waiting for that",
            // Bisect and blame, with nothing typed or in front of them.
            "No command to run",
            "Not on a run",
            "Not a process buffer",
            "Not on a rejected push",
            "Not in a repository",
            "That run is over",
            "Nothing is going on to continue",
            // The interactive rebase's todo and the stashes, with nothing chosen.
            "Not in a rebase todo",
            "No rebase is waiting",
            "No commit chosen",
            "Not on a commit line",
            "Not on a stash",
            "No more stashes",
            "No stash chosen",
            // Evil's location list and tag stack, with nothing in them.
            "No location list",
            "No tag has been looked up",
            "This is for C-]",
            "Give a tag's name",
            "At bottom of tag stack",
            "This is for the location list",
            // The file history, run in a buffer of no file.
            "The history is of a file",
            // The merge editor's commands, run outside a merge.
            "Choose in the Result of a merge",
            "Not in a merge",
            "Nothing is selected",
            "C-c C-c is undefined",
            "M-n is undefined",
            "M-p is undefined",
            "No further undo information",
            "Nothing stashed",
            // The conflicts buffer's commands and the reword's, run outside them.
            "Not on a file in conflict",
            "Not in a conflicts buffer",
            "No commit is being reworded",
            // The reload commands, in a buffer of a file with no changes.
            "Reloaded ",
            "Nothing to reload",
            // A link, run on a line with none.
            "no web address on this line",
            // Query replace says how many it replaced.
            "Replaced ",
            "Query replacing ",
            // Registers ask for their name, and say what was kept; so do macros.
            "Copy to register: ",
            "Copied to register ",
            "Insert register: ",
            "Point to register: ",
            "Place kept in register ",
            "Jump to register: ",
            "Recording a macro",
            "Macro recorded",
            // Sorting, with no region.
            "The mark is not set, so there is no region",
            "(define-kbd-macro! ",
            // Formatting, linting and their list, in a buffer of no mode with tools.
            "No diagnostic is chosen",
            // The agenda's, with no agenda to take an item from.
            "No item is chosen",
            "No heading here",
            "No formatter for this mode",
            "No linter ",
            "Tools may ",
            // Evil's location lists and tags, with none.
            "At bottom of tag stack",
            "Give a tag's name",
            "No location list",
            "No tag has been looked up",
            "This is for ",
            // Spelling, in a buffer that is not checked, and turned on in one.
            "Spelling is off in this buffer",
            "Spelling on in this buffer",
            // No program was granted anything, nor has edited.
            "No program has ",
        ];
        // Evaluating says the value the example comes to, and nothing else may be said.
        let value = match command.name.as_str() {
            "eval-expression" | "eval-region" => Some("7"),
            "eval-buffer" => Some("Evaluated"),
            // It says that it is waiting for the key.
            "describe-key" => Some("Describe key: "),
            // It says which way it has come to.
            "minibuffer-cycle-matching" => Some("Matching: prefix"),
            "minibuffer-toggle-history-order" => Some("Order: recently used first"),
            "history-order-mode" => Some("Prompts list recently used choices first"),
            "forget-history" => Some("History forgotten"),
            // Nothing has been popped up.
            "toggle-popup" | "next-popup" => Some("There is no popup to show"),
            "project-find-file"
            | "project-find-regexp"
            | "project-find-dir"
            | "project-switch-buffer"
            | "project-dired"
            | "workspace-for-project"
            | "project-kill-buffers"
            | "project-reload-settings" => Some("/ is in no project"),
            // Outside their views, M-n and M-p select the next match of a word.
            "vc-mg-next" | "vc-mg-previous" | "vc-jj-next" | "vc-jj-previous" => {
                Some("There is no word here")
            }
            // The example runs in no file of requests.
            "http-send" | "http-copy-as-curl" => Some("No request here"),
            "http-send-all" => Some("No request in this buffer"),
            "http-environment" => Some(
                "No http-client.env.json or .env.NAME file beside this file: C-c C-n makes one",
            ),
            "http-response-copy-line" => Some("No response to copy from"),
            "http-sign-out" => Some("No token to forget"),
            "http-add-variable" => {
                Some("Select a value, or put the cursor on a header or @name = value line")
            }
            "http-history-open" | "http-history-show" | "http-history-compare" => {
                Some("No request here")
            }
            "http-next-request" => Some("No later request"),
            "http-previous-request" => Some("No earlier request"),
            "http-response-resend" => Some("No response to send again"),
            "http-response-panel"
            | "http-response-next-line"
            | "http-response-previous-line"
            | "http-response-open" => Some("No response yet"),
            "http-response-copy-as-curl" => Some("No response to copy"),
            "http-response-save" => Some("No response to save"),
            // The example runs in no note.
            "notes-backlinks" => Some("This buffer is not a note in the notes folder"),
            "notes-backlink-open" => Some("No note is chosen"),
            "notes-follow" => Some("No note link here"),
            // The example's file has no copy kept, and is in no project.
            "local-history" => {
                Some("Local history has no copy of this file yet: one is kept at each save")
            }
            "local-history-project" => Some("This buffer is not in a project"),
            // The example's notes folder is empty.
            "notes-rebuild-index" => Some("Notes indexed: 0"),
            // Nothing was trusted where the example runs.
            "project-revoke-trust" => Some("/ was not trusted"),
            // No board runs an agent where the example runs.
            "agent-run-open" | "agent-run-open-read" => Some("No agent of the board is running"),
            // No agent panel is open where the example runs.
            "agent-newline" => Some("Open an agent panel first (C-c a a)"),
            // No tests have been run where the example runs.
            "test-rerun" | "test-rerun-failed" | "test-go" | "test-output" => {
                Some("No tests have been run yet")
            }
            "test-next-failure" => Some("No more failures"),
            "test-previous-failure" => Some("No failures before this one"),
            "test-file" | "test-project" | "test-at-point" => {
                Some("No test runner fits /: define one with define-test-runner!")
            }
            // Nor is the remote hosts panel.
            "remote-hosts-save"
            | "remote-hosts-connect"
            | "remote-hosts-remove"
            | "remote-hosts-close" => {
                Some("Open the remote hosts panel first (M-x remote-hosts-edit)")
            }
            // The example's buffer is no file of a project.
            "project-find-matching-file" => Some("This buffer is not a file of a project"),
            // The example is not in a terminal.
            "terminal-previous-prompt" | "terminal-next-prompt" => {
                Some("example is not a terminal")
            }
            // With the Board built in, this editor has no engine: the commands that ask it,
            // and those that need a screen or a selection, say so.
            "board-agents"
            | "board-goal"
            | "board-goals"
            | "board-open-link"
            | "board-worktrees"
            | "board-open"
            | "board-dock-board"
            | "board-dock-needs-you"
            | "board-dock-knowledge"
            | "board-dock-deliverables"
            | "board-dock-settings"
                if cfg!(feature = "board") =>
            {
                Some("the board is not running in this editor")
            }
            "board-agent-open" if cfg!(feature = "board") => Some("No agent here"),
            "board-goal-open-at" if cfg!(feature = "board") => Some("No goal here"),
            "board-message-master" if cfg!(feature = "board") => {
                Some("No goals: C-c b t lists them")
            }
            "board-new-goal-selection" if cfg!(feature = "board") => {
                Some("No region was selected where you came from")
            }
            // The Board is off in the default build; its commands say so.
            name if name.starts_with("board-") || name.starts_with("start-board-") => {
                Some("The Board is off in this build")
            }
            _ => None,
        };
        let complaints: Vec<String> = s
            .heard()
            .into_iter()
            .filter(|told| !done.iter().any(|start| told.starts_with(start)))
            .filter(|told| value != Some(told.as_str()))
            .collect();
        if let Some(root) = project {
            let _ = std::fs::remove_dir_all(root);
        }
        assert!(complaints.is_empty(), "{}: {complaints:?}", command.name);
    }
}

#[test]
fn one_function_decides_where_every_named_buffer_is_shown() {
    let mut s = Server::new();
    s.open_with(A, "/one", "", None);
    s.heard();
    // It wraps what was there, and sends everything to the messages.
    s.eval(
        r#"(let ([show (display-buffer-function)])
             (set-display-buffer-function!
               (lambda (cx name)
                 (message! cx (string-append "asked for " name))
                 (show cx "*messages*"))))"#,
    )
    .unwrap();
    for (keys, asked) in [
        ("C-x <right>", "*scratch*"),
        ("C-h e", "*messages*"),
        ("C-x b o n e RET", "one"),
    ] {
        // Back to a file, so that being sent to the messages shows.
        let path = "/one".into();
        s.send(Event::OpenFile { session: A, path });
        s.settle();
        s.heard();
        s.run(keys);
        assert_eq!(s.heard(), [format!("asked for {asked}")], "{keys}");
        let window = s.editor.session(A).unwrap().window();
        let shown = s.editor.buffer(window.buffer).unwrap().name();
        assert_eq!(shown, "*messages*", "{keys}");
    }

    // Anything but a procedure is refused, and the function stays.
    let refused = s
        .eval("(set-display-buffer-function! \"one\")")
        .unwrap_err();
    assert!(refused.contains("needs a procedure"), "{refused}");
    s.run("C-h e");
    assert_eq!(s.heard(), ["asked for *messages*"]);
}

/// Vyne's own commands go through the display function, never around it.
#[test]
fn no_built_in_command_shows_a_buffer_by_itself() {
    let commands = include_str!("../src/commands.scm");
    assert!(!commands.contains("show-buffer!"));
    assert!(commands.contains("(display-buffer cx "));
    let prelude = include_str!("../src/prelude.scm");
    assert_eq!(prelude.matches("%show-buffer!").count(), 1);
}

/// An editor whose commands are all the core's own helpers, under the same keys.
fn in_rust(scheme: &Editor) -> Editor {
    let mut editor = Editor::new();
    let definitions = scheme
        .registry()
        .iter()
        // Commands that only Scheme has, no key pressed here runs.
        .filter(|command| helper_names().any(|helper| helper == command.name))
        .map(|command| Definition {
            name: command.name.clone(),
            description: command.description.clone(),
            category: command.category.clone(),
            example: command.example.clone(),
            interactive: command.interactive,
            runs: Runs::Helper(command.name.clone()),
        })
        .collect();
    let bindings = bindings(scheme)
        .into_iter()
        .map(|(keymap, keys, command)| {
            let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
            Binding {
                keymap: keymap.map(str::to_owned),
                keys: keys.join(" "),
                // In a buffer the user can type in, RET's Scheme command is newline-and-indent.
                command: if command == "newline-or-open-link" {
                    "newline-and-indent".to_owned()
                } else {
                    command.to_owned()
                },
            }
        })
        .collect();
    assert!(editor.handle(Event::Define { definitions }).is_empty());
    assert!(editor.handle(Event::Bind { bindings }).is_empty());
    for session in [A, B] {
        let user = session.0;
        editor.handle(Event::SessionStarted { session, user });
    }
    editor
}

/// What a user of session A can see after an event, apart from the script's part.
fn seen(editor: &Editor, effects: &[Effect]) -> String {
    let window = editor.session(A).unwrap().window();
    let buffer = editor.buffer(window.buffer).unwrap().buffer();
    let outward: Vec<String> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Message { session, text } => Some(format!("{session:?} {text}")),
            Effect::WriteFile {
                snapshot, expect, ..
            } => Some(format!("write {:?} {expect:?}", snapshot.text)),
            Effect::Disconnect { session, .. } => Some(format!("leave {session:?}")),
            _ => None,
        })
        .collect();
    format!(
        "{:?} {:?} {} {outward:?}",
        buffer.text(),
        buffer.selection(window.view),
        buffer.is_modified()
    )
}

/// A small xorshift generator, so that failures can be repeated from their seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// The commands written in Scheme do what the core's own do.
#[test]
fn scheme_commands_match_the_rust_ones() {
    let keys = [
        "C-/", "C-/", "C-_", "C-x u", "C-M-_", "C-M-_", "C-x C-s", "C-g", "C-g", "C-x C-c",
        "C-x M-s", "a", "b", "é", "RET", "DEL", "C-b", "C-f", "C-p", "C-a",
    ];
    let mut s = Server::new();
    let (mut compared, mut ran) = (0, 0);
    for seed in 1..=60_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        // One server, since starting an engine takes a while; a new editor each time.
        let template = std::mem::replace(&mut s.editor, Editor::new());
        let mut rust = in_rust(&template);
        s.editor = in_rust(&template);
        let definitions = template
            .registry()
            .iter()
            .filter(|command| matches!(command.run, Run::Script))
            .map(|command| Definition {
                name: command.name.clone(),
                description: command.description.clone(),
                category: command.category.clone(),
                example: command.example.clone(),
                interactive: command.interactive,
                runs: Runs::Script,
            })
            .collect();
        s.editor.handle(Event::Define { definitions });
        let path = format!("/file-{seed}");
        if rng.below(2) == 0 {
            for session in [A, B] {
                open_alone(&mut rust, session, &path, "one\ntwo\n");
                s.open(session, &path, "one\ntwo\n");
            }
        }
        for step in 0..120 {
            let context = format!("seed {seed} step {step}");
            let events = match rng.below(12) {
                // The other user types, which can be in the way of an undo.
                0 => vec![Event::Text {
                    session: B,
                    text: "z".to_owned(),
                }],
                // Several cursors and selections.
                1 => vec![selections(&rust, &mut rng)],
                _ => Key::sequence(keys[rng.below(keys.len())])
                    .unwrap()
                    .into_iter()
                    .map(|key| Event::Key { session: A, key })
                    .collect(),
            };
            for event in events {
                let expected = rust.handle(event.clone());
                let mut effects = s.editor.handle(event);
                if let Some(Effect::RunScript(call)) = effects.first() {
                    s.scripts.run((**call).clone());
                    let report = s.reports.recv_timeout(LIMIT).expect("a script answers");
                    effects = s.editor.handle(report);
                    ran += 1;
                }
                // Now and then the file has changed under the editor.
                let result = if rng.below(4) == 0 {
                    Err(WriteError::Changed)
                } else {
                    Ok(FileStamp::of(b"written"))
                };
                answer_writes(&mut rust, &expected, &result);
                answer_writes(&mut s.editor, &effects, &result);
                assert_eq!(
                    seen(&s.editor, &effects),
                    seen(&rust, &expected),
                    "{context}"
                );
                compared += 1;
            }
        }
        s.editor = template;
    }
    assert!(compared > 5000 && ran > 2000, "{compared} {ran}");
}

/// Answers every write with `result`.
fn answer_writes(editor: &mut Editor, effects: &[Effect], result: &Result<FileStamp, WriteError>) {
    for effect in effects {
        if let Effect::WriteFile { request, .. } = effect {
            editor.handle(Event::FileWritten {
                request: *request,
                result: result.clone(),
            });
        }
    }
}

fn selections(editor: &Editor, rng: &mut Rng) -> Event {
    let window = editor.session(A).unwrap().window();
    let buffer = editor.buffer(window.buffer).unwrap().buffer();
    let len = buffer.text().len();
    let count = 1 + rng.below(3);
    let ranges = (0..count)
        .map(|_| {
            let a = buffer.text().floor_char_boundary(rng.below(len + 1));
            let b = buffer.text().floor_char_boundary(rng.below(len + 1));
            SelectionRange::new(a, b)
        })
        .collect();
    let transaction = Transaction {
        view: Some(window.view),
        selection: Selection::new(ranges, rng.below(count)),
        ..Transaction::new(buffer.version(), ChangeSet::default(), Origin::user(0))
    };
    Event::Edit {
        buffer: window.buffer,
        transaction,
    }
}

/// A user's replacement for a built-in command is lost with the engine, and the
/// built-in one comes back.
#[test]
fn a_new_engine_restores_the_built_in_commands() {
    let mut s = Server::with(|engine| {
        engine.register_fn("explode!", || -> usize { panic!("a test panics") });
    });
    s.command(SELF_INSERT, "C-c r", "(message! cx \"mine\")");
    s.command("boom", "C-t", "(explode!)");
    s.run("a");
    assert_eq!(s.heard(), ["mine"]);
    s.run("C-t");
    s.heard();
    // The first key after finds the command gone; the core is then told.
    s.run("b");
    let heard = s.heard();
    assert!(heard[0].contains("no longer has the command"), "{heard:?}");
    s.run("c");
    assert_eq!(s.text(), "c");
    assert!(s.heard().is_empty());
}

#[test]
fn the_messages_are_shown_and_buffers_gone_through_in_order() {
    let mut s = Server::new();
    s.open(A, "/one", "1");
    let name = |s: &Server| {
        let window = s.editor.session(A).unwrap().window();
        s.editor.buffer(window.buffer).unwrap().name().to_owned()
    };
    s.run("C-b");
    s.run("C-h e");
    assert_eq!(name(&s), "*messages*");
    assert!(s.text().ends_with("Beginning of buffer\n"), "{}", s.text());

    // In the order they were opened, around both ends.
    for expected in ["one", "*scratch*", "*messages*"] {
        s.run("C-x <right>");
        assert_eq!(name(&s), expected);
    }
    for expected in ["*scratch*", "one", "*messages*"] {
        s.run("C-x <left>");
        assert_eq!(name(&s), expected);
    }
    assert_eq!(s.heard(), ["Beginning of buffer"]);

    // A script may show only a buffer there is.
    s.command("lost", "C-t", "(display-buffer cx \"nowhere\")");
    s.run("C-t");
    let heard = s.heard();
    assert!(
        heard[0].contains("there is no buffer named nowhere"),
        "{heard:?}"
    );
    assert_eq!(name(&s), "*messages*");
}

/// The prefixes of a server's keymaps, those of modes and packages included, that
/// the key hints would call only "more keys…".
fn unnamed_prefixes(s: &Server) -> Vec<String> {
    let global = s.editor.keymap();
    let mut unnamed = std::collections::BTreeSet::new();
    for (mode, map) in std::iter::once(("global", global)).chain(s.editor.keymaps()) {
        for (sequence, _) in map.bindings() {
            for prefix in (1..sequence.len()).map(|end| &sequence[..end]) {
                if map
                    .prefix_name(prefix)
                    .or(global.prefix_name(prefix))
                    .is_none()
                {
                    let keys: Vec<String> = prefix.iter().map(ToString::to_string).collect();
                    unnamed.insert(format!("{mode}: {}", keys.join(" ")));
                }
            }
        }
    }
    unnamed.into_iter().collect()
}

#[test]
fn every_prefix_that_ships_has_a_name() {
    let mut s = Server::new();
    // The packages that come with Vyne are among what is checked.
    for mode in ["vc-status-mode", "evil-normal-mode"] {
        assert!(s.editor.keymaps().any(|(name, _)| name == mode), "{mode}");
    }
    assert_eq!(unnamed_prefixes(&s), [""; 0]);
    s.run("M-x e v i l - m o d e RET");
    assert_eq!(unnamed_prefixes(&s), [""; 0]);
    // A leader of your own keeps the names, those a mapping under it freed among them.
    s.eval("(set-setting! 'evil-leader \",\") (evil-leader-bind \"f f\" \"find-file\")")
        .unwrap();
    assert_eq!(unnamed_prefixes(&s), [""; 0]);
}
