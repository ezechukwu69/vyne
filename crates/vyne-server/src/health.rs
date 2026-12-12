//! `vyne health`: the languages a server started now would have, with their grammars,
//! language servers and debuggers. The user's packages and init file are loaded in
//! this process alone: there is no socket, nothing is restored or written, and no
//! language server, debugger, agent or grammar fetch is started.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::Editor;
use vyne_script::{Packages, Runtime, steel};

use crate::launch;
use crate::server::{load_init, load_packages};

/// What Scheme can call with no command to run it, and so from the top of an init file,
/// that writes, sends or starts something. Looking must do none of it.
const WITHHELD: &str = "\
    acp-start! remote-check! remote-prepare! folder-list acp-resume! acp-write-to-disk! \
    agent-terminal-launch! agent-terminal-launch-on! process-stop! \
    http-request forge-keep-token forge-signin forge-submit forge-resolve forge-viewed \
    forge-check-rerun forge-checkout forge-act forge-draft! forge-refresh forge-agent-review \
    %install-grammar! %package-fetch! %package-write-lock! %package-rollback! \
    %keep-projects! %add-project! %drop-added-project! %change-bookmarks! %rename-bookmark! \
    %follow-bookmarks! %project-data-set! %project-data-remove! %project-data-drop! \
    %trust-settings! %distrust-settings! %trust-tools! %spell-add-word! %outside-grant \
    %outside-revoke %notes-make! %notes-refresh! %notes-rebuild! %agenda-change \
    apply-file-changes %run-tool %cargo-launch vc-apply-suggestions vc-git-act \
    vc-git-command vc-git-branch-act vc-git-worktree-act vc-git-bisect vc-git-apply-hunk \
    vc-git-apply-lines vc-git-file-restore vc-git-stage-files vc-git-unstage-files \
    vc-git-discard-files vc-git-discard-staged vc-git-trash-untracked \
    vc-git-delete-untracked vc-git-write-message vc-git-rebase-save vc-jj-command \
    vc-jj-take-snapshot vc-jj-write-message vc-merge-act vc-merge-resolve \
    vc-mergetool-resolve vc-diffedit-apply";

type Rows = Arc<Mutex<Vec<Vec<String>>>>;

/// What is loaded, and whether to colour what is said of it.
pub struct Asked<'a> {
    /// One language, or with none all of them.
    pub language: Option<&'a str>,
    pub colour: bool,
}

/// What `vyne health` prints, or why the language asked for is not there.
///
/// # Errors
///
/// Fails if the script runtime cannot start or answer.
pub fn health(asked: &Asked) -> io::Result<Result<String, String>> {
    let safe = std::env::var_os("VYNE_SAFE").is_some_and(|value| !value.is_empty());
    let off = std::env::var_os("VYNE_NO_INIT").is_some_and(|value| !value.is_empty());
    let init = launch::init_file().filter(|_| !safe);
    let mut about = Vec::new();
    if off {
        about.push("VYNE_NO_INIT is set, so init.scm was not loaded.".to_owned());
    }
    of(init, launch::packages(), about, asked)
}

fn of(
    init: Option<PathBuf>,
    packages: Option<Packages>,
    mut about: Vec<String>,
    asked: &Asked,
) -> io::Result<Result<String, String>> {
    let [facts, servers, choices] = [Rows::default(), Rows::default(), Rows::default()];
    let (theirs, table, chosen) = (
        Arc::clone(&facts),
        Arc::clone(&servers),
        Arc::clone(&choices),
    );
    let (sender, reports) = mpsc::channel();
    let mut runtime = Runtime::spawn_with_packages(
        packages.clone(),
        move |engine| {
            let facts = Arc::clone(&theirs);
            engine.register_fn("%health-give!", move |rows: Vec<Vec<String>>| {
                *lock(&facts) = rows;
            });
            let table = Arc::clone(&table);
            engine.register_fn("%health-servers", move || lock(&table).clone());
            let chosen = Arc::clone(&chosen);
            engine.register_fn("%health-choices", move || {
                let lines = lock(&chosen);
                lines
                    .iter()
                    .filter_map(|row| row.first().cloned())
                    .collect::<Vec<_>>()
            });
        },
        move |event| {
            let _ = sender.send(event);
        },
    )?;
    let mut run = |code: String| -> io::Result<()> {
        let (done, evaluated) = mpsc::channel();
        runtime.evaluate(code, move |result| {
            let _ = done.send(result);
        });
        evaluated
            .recv()
            .map_err(io::Error::other)?
            .map_err(io::Error::other)
    };
    let refused = |name: &str| {
        format!(
            "(set! {name} (lambda ignored (error \"vyne health starts nothing: {name} was not run\")))"
        )
    };
    run(WITHHELD.split_whitespace().map(refused).collect())?;
    if let Some(packages) = &packages
        && let Some(problem) = load_packages(&mut runtime, packages)
    {
        about.push(problem);
    }
    if let Some(path) = &init
        && let Some(problem) = load_init(&mut runtime, path)
    {
        about.push(format!("{problem}. What it declared besides is listed."));
    }
    let mut editor = Editor::new();
    for event in reports.try_iter() {
        editor.handle(event);
    }
    let (table, lines) = editor.language_server_choice();
    lock(&servers).clone_from(&table);
    *lock(&choices) = lines.iter().map(|line| vec![line.clone()]).collect();
    let (done, evaluated) = mpsc::channel();
    runtime.evaluate(
        "(%health-give! (%health-facts (%health-servers) (%health-choices)))".to_owned(),
        move |result| {
            let _ = done.send(result);
        },
    );
    evaluated
        .recv()
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?;
    let facts = lock(&facts);
    let said = match asked.language {
        Some(language) => vyne_script::health::detail(&facts, language, asked.colour),
        None => Ok(vyne_script::health::report(&facts, asked.colour)),
    };
    Ok(said.map(|said| {
        let about: String = about
            .iter()
            .map(|line| format!("{}\n", vyne_script::health::wrap(line)))
            .collect();
        match about.is_empty() {
            true => said,
            false => format!("{about}\n{said}"),
        }
    }))
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_init_file_adds_comes_first_and_a_broken_form_is_named() {
        let directory = std::env::temp_dir().join(format!("vyne-health-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let init = directory.join("init.scm");
        std::fs::write(
            &init,
            "(grammar-source! \"zig\" \"/no/such/grammar\")\n\
             (define-major-mode 'zz-mode \"ZZ\" \"Edit ZZ.\" (list \"*.zz\"))\n\
             (set-setting-for! (list 'mode 'zz-mode) 'grammar \"zig\")\n\
             (define-language-server! \"rust-analyzer\" (list \"/no/such/analyzer\")\n\
               (list (list \"rust-mode\" \"rust\")) (list))\n\
             (define-debug-adapter! \"zzdb\" (list \"/no/such/zzdb\") (list \"zz-mode\"))\n\
             (no-such-function)\n\
             (process-stop! 1 #f)\n\
             (define-language-server! \"after\" (list \"sh\") (list (list \"zz-mode\" \"zz\")) (list))\n",
        )
        .unwrap();
        let asked = |language| Asked {
            language,
            colour: false,
        };
        let all = of(Some(init.clone()), None, Vec::new(), &asked(None))
            .unwrap()
            .unwrap();
        let words = all.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains("line 7, (no-such-function)"), "{all}");
        assert!(words.contains("line 8, (process-stop! 1 #f)"), "{all}");
        assert!(
            words.contains("vyne health starts nothing: process-stop!"),
            "{all}"
        );
        let yours = all.find("\nYours\n").unwrap();
        let vynes = all.find("\nVyne's\n").unwrap();
        let helix = all.find("\nFrom Helix\n").unwrap();
        assert!(yours < vynes && vynes < helix, "{all}");
        let mine = &all[yours..vynes];
        for wanted in [
            "zz*",
            "✗ rust-analyzer*",
            "debug: ✗ zzdb*",
            "✓ after*",
            "on first open*",
        ] {
            assert!(mine.contains(wanted), "{wanted}: {mine}");
        }
        // Only a path too long for any line goes over.
        let long = |line: &str| line.chars().count() > 80 && line.trim().contains(' ');
        assert!(!all.lines().any(long), "{all}");
        let one = of(Some(init.clone()), None, Vec::new(), &asked(Some("zz")))
            .unwrap()
            .unwrap();
        assert!(one.contains("Missing:  /no/such/zzdb"), "{one}");
        let none = of(Some(init), None, Vec::new(), &asked(Some("rsut")))
            .unwrap()
            .unwrap_err();
        assert!(none.contains("rust"), "{none}");
        let _ = std::fs::remove_dir_all(directory);
    }
}
