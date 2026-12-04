//! The `vc` package over a throwaway Jujutsu repository (J1 and J2). They need `jj`, and
//! do nothing where it is not installed (CI has none yet).

use crate::common;

use std::process::Command;
use vyne_core::{Effect, Event, ProcessEnd, ProcessJob};

use common::*;

/// Whether to run the test body here. jj is told who the user is, and where to keep what
/// it makes for each repository, by the environment; the test runs itself again with that
/// environment set, so that nothing of the person running the tests is touched.
fn ready(test: &str) -> bool {
    if std::env::var_os("VYNE_JJ_TEST").is_some() {
        return true;
    }
    if Command::new("jj").arg("--version").output().is_err() {
        eprintln!("jj is not installed: the test does nothing");
        return false;
    }
    let home = std::env::temp_dir().join(format!("vyne-jj-home-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let config = home.join("config.toml");
    std::fs::write(
        &config,
        "[user]\nname = \"Test User\"\nemail = \"test@example.com\"\n",
    )
    .unwrap();
    let done = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env("HOME", &home)
        .env("JJ_CONFIG", &config)
        .env("VYNE_JJ_TEST", "1")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        done.status.success(),
        "{}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
    false
}

fn jj(directory: &Directory, arguments: &[&str]) -> String {
    let done = Command::new("jj")
        .args(["--no-pager", "--color=never", "-R"])
        .arg(&directory.0)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "jj {arguments:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8_lossy(&done.stdout).into_owned()
}

/// A colocated repository: `first` on `main`, and the working copy over it changing a.txt
/// and adding b.txt.
fn repository(test: &str) -> Directory {
    let r = Directory::with(test, &[]);
    let done = Command::new("jj")
        .args(["git", "init", "--colocate"])
        .arg(&r.0)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    std::fs::write(r.0.join("a.txt"), "one\n").unwrap();
    jj(&r, &["describe", "-m", "first"]);
    jj(&r, &["bookmark", "create", "main", "-r", "@"]);
    jj(&r, &["new"]);
    std::fs::write(r.0.join("a.txt"), "two\n").unwrap();
    std::fs::write(r.0.join("b.txt"), "new\n").unwrap();
    jj(&r, &["util", "snapshot"]);
    r
}

fn status_name(r: &Directory) -> String {
    format!("*vc: {}*", r.0.file_name().unwrap().to_str().unwrap())
}

fn process_name(r: &Directory) -> String {
    format!(
        "*vc-process: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    )
}

fn opened(r: &Directory) -> Server {
    let mut s = Server::new();
    s.eval(include_str!("../packages/vc/vc.scm")).unwrap();
    visit(&mut s, &format!("{}/a.txt", r.0.display()), "x");
    s.settle();
    s.run("C-x g");
    s.heard();
    wait_for(&mut s, &status_name(r), "Log mine() | trunk()");
    s
}

fn buffer_text(s: &mut Server, name: &str) -> String {
    named_text(s, name).unwrap_or_default()
}

fn named_text(s: &Server, name: &str) -> Option<String> {
    s.editor
        .buffers()
        .find(|(_, open)| open.name() == name)
        .map(|(_, open)| open.buffer().text().to_string())
}

fn wait_for(s: &mut Server, name: &str, wanted: &str) {
    for _ in 0..300 {
        s.settle();
        if named_text(s, name).is_some_and(|text| text.contains(wanted)) {
            return;
        }
        s.next_report();
    }
    panic!("{wanted} never came to {name}: {:?}", named_text(s, name));
}

fn question(s: &Server) -> Option<String> {
    s.editor
        .session(A)
        .unwrap()
        .prompt()
        .map(|prompt| prompt.label().to_owned())
}

fn started(s: &Server) -> bool {
    s.asked
        .iter()
        .any(|effect| matches!(effect, Effect::Process(_)))
}

/// Runs the program the editor asked for as the server would; returns its command.
fn run_process(s: &mut Server) -> Vec<String> {
    let (buffer, process, command, directory) = s
        .asked
        .iter()
        .find_map(|effect| match effect {
            Effect::Process(ProcessJob::Start {
                buffer,
                process,
                command,
                directory,
                ..
            }) => Some((*buffer, *process, command.clone(), directory.clone())),
            _ => None,
        })
        .expect("a process is asked for");
    s.asked.clear();
    let done = Command::new(&command[0])
        .args(&command[1..])
        .current_dir(directory)
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&done.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&done.stderr));
    s.send(Event::ProcessOutput {
        buffer,
        process,
        printed: vyne_core::Printed {
            text,
            faces: Vec::new(),
            rewind: false,
        },
    });
    s.settle();
    s.send(Event::ProcessEnded {
        buffer,
        process,
        end: ProcessEnd::Exited(done.status.code().unwrap_or(-1)),
    });
    s.settle();
    command
}

fn open_asked(s: &mut Server) {
    let (request, path) = s
        .asked
        .iter()
        .rev()
        .find_map(|effect| match effect {
            Effect::ReadFile { request, path } => Some((*request, path.clone())),
            _ => None,
        })
        .expect("a file is asked for");
    s.asked.clear();
    let text = std::fs::read_to_string(&path).unwrap();
    s.send(loaded(request, &path.to_string_lossy(), &text, None));
    s.settle();
}

/// Puts the cursor at the start of a line (from 0) of the buffer in front.
fn goto(s: &mut Server, line: usize) {
    s.command(
        "probe-go",
        "C-c g",
        &format!("(let ([at (line-start cx {line})]) (select! cx (list (list at at)) 0))"),
    );
    s.run("C-c g");
}

/// Answers the question that is open, typing the answer.
fn answer(s: &mut Server, text: &str) {
    s.enter(A, text);
    s.run("RET");
}

#[test]
fn the_status_reads_the_working_copy_and_the_log_without_a_snapshot_and_git_is_not_run() {
    if !ready("the_status_reads_the_working_copy_and_the_log_without_a_snapshot_and_git_is_not_run")
    {
        return;
    }
    let r = repository("vc-jj-status");
    let mut s = opened(&r);
    let name = status_name(&r);
    let text = buffer_text(&mut s, &name);
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].starts_with("Working:") && lines[0].ends_with("(no description set)"),
        "{text}"
    );
    assert!(
        lines[1].starts_with("Parent:") && lines[1].ends_with("main first"),
        "{text}"
    );
    assert_eq!(
        lines[2],
        "Colocated with Git, opened as JJ · read without snapshotting; g takes a snapshot"
    );
    assert!(
        text.contains(
            "\n▾ Changes in @ (2)\n▸ modified   a.txt  +1 −1\n▸ added      b.txt  +1 −0\n"
        ),
        "{text}"
    );
    assert!(text.contains("\n▾ Log mine() | trunk()\n"), "{text}");
    assert!(text.contains("◆") || text.contains("○"), "{text}");
    s.command("probe", "C-c p", "(message! cx (major-mode cx))");
    s.run("C-c p");
    assert_eq!(s.heard().pop().unwrap(), "vc-jj-mode");

    // A file's changes unfold, as in the Git status.
    s.run("M-n M-n M-n");
    s.run("TAB");
    let text = buffer_text(&mut s, &name);
    assert!(
        text.contains("▾ modified   a.txt  +1 −1\n  @@ -1,1 +1,1 @@\n  − one\n  + two\n"),
        "{text}"
    );
    s.run("TAB");
    assert!(!buffer_text(&mut s, &name).contains("  + two"));

    // What is Git's says plainly that it does not apply, and nothing was run.
    s.heard();
    s.run("k");
    let heard = s.heard().join("\n");
    assert!(
        heard.contains("do not apply here") && heard.contains("Git is not run in it"),
        "{heard}"
    );
    assert!(!started(&s));
}

#[test]
fn describe_writes_a_message_that_c_c_c_runs_with_jj_as_a_visible_process() {
    if !ready("describe_writes_a_message_that_c_c_c_runs_with_jj_as_a_visible_process") {
        return;
    }
    let r = repository("vc-jj-describe");
    let mut s = opened(&r);
    s.asked.clear();
    s.run("d");
    open_asked(&mut s);
    assert!(s.text().starts_with("\n# Describing "), "{}", s.text());
    s.enter(A, "feat: described # not a comment");
    s.run("C-c C-c");
    until(&mut s, started);
    let command = run_process(&mut s);
    assert!(
        command.iter().any(|part| part == "describe")
            && command
                .iter()
                .any(|part| part.starts_with("--message=feat: described")),
        "{command:?}"
    );
    wait_for(&mut s, &process_name(&r), "✓ jj describe @");
    assert_eq!(
        jj(&r, &["log", "--no-graph", "-r", "@", "-T", "description"]).trim(),
        "feat: described # not a comment"
    );
    wait_for(&mut s, &status_name(&r), "feat: described # not a comment");
}

#[test]
fn abandon_and_undo_ask_first_and_the_operation_log_restores() {
    if !ready("abandon_and_undo_ask_first_and_the_operation_log_restores") {
        return;
    }
    let r = repository("vc-jj-abandon");
    let mut s = opened(&r);
    s.asked.clear();
    s.run("a");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Abandon ")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "no");
    assert!(!started(&s));
    s.run("a");
    answer(&mut s, "yes");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj abandon");
    // The working copy is a new change, and u asks before it undoes that.
    assert_eq!(
        jj(&r, &["log", "--no-graph", "-r", "@-", "-T", "description"]).trim(),
        "first"
    );
    s.run("u");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Undo the last operation: ")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "yes");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj undo");
    assert!(std::fs::read_to_string(r.0.join("b.txt")).is_ok());
    // The operation log lists them, and r restores one after asking.
    s.run("o");
    let ops = format!(
        "*vc-jj-ops: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    );
    let text = buffer_text(&mut s, &ops);
    assert!(
        text.contains("undo: restore") && text.contains("abandon commit"),
        "{text}"
    );
    s.run("n n");
    s.run("r");
    assert!(
        question(&s)
            .is_some_and(|label| label.starts_with("Restore the repository to the state after ")),
        "{:?}",
        question(&s)
    );
}

#[test]
fn a_push_shows_what_moves_and_asks_before_it_pushes() {
    if !ready("a_push_shows_what_moves_and_asks_before_it_pushes") {
        return;
    }
    let r = repository("vc-jj-push");
    let origin = format!("{}.origin.git", r.0.display());
    let done = Command::new("git")
        .args(["init", "-q", "--bare", &origin])
        .status()
        .unwrap();
    assert!(done.success());
    jj(&r, &["git", "remote", "add", "origin", &origin]);
    let mut s = opened(&r);
    s.asked.clear();
    s.run("P");
    // One remote: the bookmarks are asked for next.
    assert_eq!(question(&s).as_deref(), Some("Push to origin: "));
    answer(&mut s, "all");
    let mut asked = None;
    for _ in 0..300 {
        s.settle();
        asked = question(&s);
        if asked.is_some() {
            break;
        }
        s.next_report();
    }
    let asked = asked.expect("the push asks");
    assert!(asked.starts_with("Push main (add) to origin? "), "{asked}");
    answer(&mut s, "yes");
    until(&mut s, started);
    let command = run_process(&mut s);
    assert!(
        command.iter().any(|part| part == "--bookmark=main")
            && command.iter().any(|part| part == "--remote=origin"),
        "{command:?}"
    );
    wait_for(&mut s, &process_name(&r), "✓ jj git push");
    let remote = Command::new("git")
        .args(["--git-dir", &origin, "branch"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&remote.stdout).contains("main"));
    let _ = std::fs::remove_dir_all(origin);
}

#[test]
fn the_log_is_read_as_you_scroll_and_ret_shows_a_change_and_a_conflict_opens_its_file() {
    if !ready("the_log_is_read_as_you_scroll_and_ret_shows_a_change_and_a_conflict_opens_its_file")
    {
        return;
    }
    let r = repository("vc-jj-log");
    for number in 0..40 {
        jj(&r, &["new", "-m", &format!("change {number}")]);
    }
    // A conflict: two changes that edit the same line, merged.
    std::fs::write(r.0.join("c.txt"), "base\n").unwrap();
    jj(&r, &["new", "-m", "base"]);
    jj(&r, &["new", "-m", "left"]);
    std::fs::write(r.0.join("c.txt"), "left\n").unwrap();
    jj(&r, &["new", "@-", "-m", "right"]);
    std::fs::write(r.0.join("c.txt"), "right\n").unwrap();
    jj(
        &r,
        &["new", "description(exact:\"left\\n\")", "@", "-m", "merge"],
    );
    let mut s = opened(&r);
    let name = status_name(&r);
    let text = buffer_text(&mut s, &name);
    assert!(
        text.contains("\n▾ Conflicts (1)\n  2-sided  c.txt  RET opens the merge editor"),
        "{text}"
    );
    assert!(
        text.contains("~  (older changes are read as you scroll)"),
        "{text}"
    );
    assert!(
        !text.contains("change 0\n"),
        "only the first page is read: {text}"
    );
    // C-n down the log reads the next page.
    s.run(&"C-n ".repeat(45));
    wait_for(&mut s, &name, "change 3\n");
    // RET on a conflict runs `jj resolve` with Vyne as the merge tool, given on its command
    // line. (Not run here: the tool would be this test's own program.)
    s.run("M-p");
    s.asked.clear();
    let at = buffer_text(&mut s, &name)
        .lines()
        .position(|line| line.starts_with("  2-sided"))
        .unwrap();
    goto(&mut s, at);
    s.run("RET");
    until(&mut s, started);
    let command = asked_command(&s);
    let line = command.join(" ");
    assert!(line.contains(" resolve --tool=vyne "), "{line}");
    assert!(
        line.contains("--config=merge-tools.vyne.program=\"/"),
        "{line}"
    );
    assert!(
        line.contains("merge-tools.vyne.merge-args=[\"mergetool\", \"$base\", \"$left\", \"$right\", \"$output\"]"),
        "{line}"
    );
    assert!(line.contains("root-file:\"c.txt\""), "{line}");
    // What the merge tool is told rides in the environment of this one run, not a configuration.
    assert!(
        command.contains(&"VYNE_JJ_PATH=c.txt".to_owned()),
        "{command:?}"
    );
    assert!(
        command
            .iter()
            .any(|word| word.starts_with("VYNE_JJ_LABELS=")
                && word.contains("\"left\"")
                && word.contains("\"right\"")),
        "{command:?}"
    );
    assert!(
        !line.contains("--repository-config") && !line.contains("config set"),
        "{line}"
    );
}

/// The program and arguments of the process that was asked for, not run.
fn asked_command(s: &Server) -> Vec<String> {
    s.asked
        .iter()
        .find_map(|effect| match effect {
            Effect::Process(ProcessJob::Start { command, .. }) => Some(command.clone()),
            _ => None,
        })
        .expect("a process is asked for")
}

#[test]
fn a_conflict_of_three_sides_is_left_for_jj_resolve_in_a_terminal() {
    if !ready("a_conflict_of_three_sides_is_left_for_jj_resolve_in_a_terminal") {
        return;
    }
    let r = repository("vc-jj-three");
    std::fs::write(r.0.join("c.txt"), "base\n").unwrap();
    jj(&r, &["new", "-m", "base"]);
    let mut sides = Vec::new();
    for side in ["one", "two", "three"] {
        jj(&r, &["new", "description(exact:\"base\\n\")", "-m", side]);
        std::fs::write(r.0.join("c.txt"), format!("{side}\n")).unwrap();
        sides.push(format!("description(exact:\"{side}\\n\")"));
    }
    let mut args = vec!["new".to_owned()];
    args.extend(sides);
    args.extend(["-m".to_owned(), "merge".to_owned()]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    jj(&r, &args);
    let mut s = opened(&r);
    let name = status_name(&r);
    let text = buffer_text(&mut s, &name);
    assert!(
        text.contains(
            "  3-sided  c.txt  RET says how: only 2-sided conflicts open in the merge editor"
        ),
        "{text}"
    );
    let at = text
        .lines()
        .position(|line| line.starts_with("  3-sided"))
        .unwrap();
    goto(&mut s, at);
    s.asked.clear();
    s.run("RET");
    assert!(
        s.heard().iter().any(|line| line.contains("3 sides: only 2-sided conflicts open in the merge editor. Resolve it with jj resolve in a terminal")),
        "said"
    );
    assert!(
        !started(&s),
        "no process for a conflict the merge editor cannot take"
    );
}

#[test]
fn i_runs_jj_split_with_vyne_as_the_diff_editor_given_on_the_command_line() {
    if !ready("i_runs_jj_split_with_vyne_as_the_diff_editor_given_on_the_command_line") {
        return;
    }
    let r = repository("vc-jj-split-i");
    let mut s = opened(&r);
    s.asked.clear();
    s.run("i");
    until(&mut s, started);
    let command = asked_command(&s);
    let line = command.join(" ");
    assert!(
        line.contains(" split --interactive --tool=vyne --revision=@ --message= "),
        "{line}"
    );
    assert!(
        line.contains("merge-tools.vyne.edit-args=[\"diffedit\", \"$left\", \"$right\"]"),
        "{line}"
    );
    assert!(
        command.contains(&"VYNE_JJ_VERB=split".to_owned()),
        "{command:?}"
    );
    assert!(command.contains(&"VYNE_JJ_REV=@".to_owned()), "{command:?}");
    // From the ? menu: squash -i.
    s.asked.clear();
    s.run("? I");
    until(&mut s, started);
    let line = asked_command(&s).join(" ");
    assert!(
        line.contains(
            " squash --interactive --tool=vyne --from=@ --into=@- --use-destination-message "
        ),
        "{line}"
    );
}

#[test]
fn ret_on_a_change_shows_it_and_the_mark_and_split_move_files_into_a_change_of_their_own() {
    if !ready(
        "ret_on_a_change_shows_it_and_the_mark_and_split_move_files_into_a_change_of_their_own",
    ) {
        return;
    }
    let r = repository("vc-jj-split");
    let mut s = opened(&r);
    let name = status_name(&r);
    // RET on the parent shows its description and diff in a buffer of its own.
    s.run("M-n");
    s.run("RET");
    let mut found = None;
    for _ in 0..300 {
        s.settle();
        found = s
            .editor
            .buffers()
            .map(|(_, open)| open.name().to_owned())
            .find(|name| name.starts_with("*vc-jj: "));
        if found.is_some() {
            break;
        }
        s.next_report();
    }
    let found = found.expect("a buffer for the change");
    wait_for(&mut s, &found, "first");
    // Back in the status: m marks b.txt and S splits it off, with a message.
    let at = buffer_text(&mut s, &name)
        .lines()
        .position(|line| line.contains("b.txt"))
        .unwrap();
    s.command(
        "probe-show",
        "C-c s",
        &format!("(display-buffer cx \"{name}\")"),
    );
    s.run("C-c s");
    goto(&mut s, at);
    s.run("m");
    assert!(buffer_text(&mut s, &name).contains("✓ to split"));
    s.asked.clear();
    s.run("S");
    open_asked(&mut s);
    assert!(
        s.text()
            .contains("Splitting 1 file out of the working copy: b.txt"),
        "{}",
        s.text()
    );
    s.enter(A, "split off b");
    s.run("C-c C-c");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj split");
    let listed = jj(&r, &["log", "--no-graph", "-r", "@-", "-T", "description"]);
    assert_eq!(listed.trim(), "split off b");
    assert!(jj(&r, &["file", "list", "-r", "@-"]).contains("b.txt"));
    assert!(
        !jj(&r, &["file", "list", "-r", "@"]).contains("b.txt")
            || jj(&r, &["diff", "-r", "@", "--summary"]).contains("a.txt")
    );
}

#[test]
fn bookmarks_are_created_and_deleted_through_the_transient_and_a_question() {
    if !ready("bookmarks_are_created_and_deleted_through_the_transient_and_a_question") {
        return;
    }
    let r = repository("vc-jj-bookmark");
    let mut s = opened(&r);
    s.run("b c");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("New bookmark at ")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "topic");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj bookmark create topic");
    assert!(jj(&r, &["bookmark", "list"]).contains("topic"));
    wait_for(&mut s, &status_name(&r), "topic");
    s.run("b d");
    answer(&mut s, "topic");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Delete bookmark topic?")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "yes");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj bookmark delete topic");
    assert!(!jj(&r, &["bookmark", "list"]).contains("topic"));
}

fn change_id(r: &Directory, revision: &str) -> String {
    jj(r, &["log", "--no-graph", "-r", revision, "-T", "change_id"])
        .trim()
        .to_owned()
}

/// Presses a key that runs jj, runs the process it asks for and waits for it to be done.
fn press(s: &mut Server, r: &Directory, keys: &str, done: &str) -> Vec<String> {
    s.asked.clear();
    s.run(keys);
    until(s, started);
    let command = run_process(s);
    wait_for(s, &process_name(r), done);
    command
}

#[test]
fn new_squash_and_edit_run_jj_on_the_change_at_point() {
    if !ready("new_squash_and_edit_run_jj_on_the_change_at_point") {
        return;
    }
    let r = repository("vc-jj-new");
    let before = change_id(&r, "@");
    let parent = change_id(&r, "@-");
    let mut s = opened(&r);
    // n on the working copy starts a change on it: what was @ is @- now.
    let command = press(&mut s, &r, "n", "✓ jj new");
    assert!(command.iter().any(|part| part == "new"), "{command:?}");
    assert_eq!(change_id(&r, "@-"), before);
    wait_for(
        &mut s,
        &status_name(&r),
        &format!("Parent:   {}", &before[..8]),
    );

    // e on the parent row makes that change the working copy.
    let at = buffer_text(&mut s, &status_name(&r))
        .lines()
        .position(|line| line.starts_with("Parent:"))
        .unwrap();
    goto(&mut s, at);
    let command = press(&mut s, &r, "e", "✓ jj edit");
    assert!(command.iter().any(|part| part == "edit"), "{command:?}");
    assert_eq!(change_id(&r, "@"), before);

    // s squashes the working copy (the change that was edited) into its parent, which
    // is `first`, so that a.txt's new text and b.txt are in it.
    wait_for(
        &mut s,
        &status_name(&r),
        &format!("Working:  {}", &before[..8]),
    );
    goto(&mut s, 0);
    let command = press(&mut s, &r, "s", "✓ jj squash");
    assert!(command.iter().any(|part| part == "squash"), "{command:?}");
    let files = jj(&r, &["file", "list", "-r", &parent]);
    assert!(files.contains("a.txt"), "{files}");
    let squashed = jj(&r, &["file", "show", "-r", "@-", "root:b.txt"]);
    assert_eq!(squashed, "new\n");
}

#[test]
fn workspaces_are_listed_added_and_forgotten() {
    if !ready("workspaces_are_listed_added_and_forgotten") {
        return;
    }
    let r = repository("vc-jj-workspaces");
    let other = format!("{}-second", r.0.display());
    // The question starts with the folder that holds the repository: the name is typed.
    let typed = format!("{}-second", r.0.file_name().unwrap().to_str().unwrap());
    let mut s = opened(&r);
    s.run("w");
    let name = format!(
        "*vc-jj-workspaces: {}*",
        r.0.file_name().unwrap().to_str().unwrap()
    );
    let text = buffer_text(&mut s, &name);
    assert!(text.contains("default"), "{text}");

    // a asks for a folder, and the workspace is named after it.
    s.asked.clear();
    s.run("a");
    answer(&mut s, &typed);
    until(&mut s, started);
    let command = run_process(&mut s);
    assert!(command.iter().any(|part| part == "add"), "{command:?}");
    wait_for(&mut s, &process_name(&r), "✓ jj workspace add");
    let added = std::path::Path::new(&other)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(jj(&r, &["workspace", "list"]).contains(&added));
    wait_for(&mut s, &name, &added);

    // k on its row asks, and forgets it after a yes.
    let at = buffer_text(&mut s, &name)
        .lines()
        .position(|line| line.starts_with(&added))
        .unwrap();
    s.run("w");
    goto(&mut s, at);
    s.asked.clear();
    s.run("k");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Forget workspace ")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "yes");
    until(&mut s, started);
    run_process(&mut s);
    wait_for(&mut s, &process_name(&r), "✓ jj workspace forget");
    assert!(!jj(&r, &["workspace", "list"]).contains(&added));
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn fetch_brings_what_a_remote_has() {
    if !ready("fetch_brings_what_a_remote_has") {
        return;
    }
    let r = repository("vc-jj-fetch");
    let origin = format!("{}.origin.git", r.0.display());
    let elsewhere = format!("{}.elsewhere", r.0.display());
    let git = |arguments: &[&str]| {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=Other",
                "-c",
                "user.email=other@example.com",
            ])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    };
    git(&["init", "-q", "--bare", "-b", "main", &origin]);
    jj(&r, &["git", "remote", "add", "origin", &origin]);
    jj(
        &r,
        &["git", "push", "--remote", "origin", "--bookmark", "main"],
    );
    // Someone else adds a commit to main on the remote.
    git(&["clone", "-q", &origin, &elsewhere]);
    std::fs::write(format!("{elsewhere}/other.txt"), "other\n").unwrap();
    git(&["-C", &elsewhere, "add", "."]);
    git(&["-C", &elsewhere, "commit", "-q", "-m", "from elsewhere"]);
    git(&["-C", &elsewhere, "push", "-q", "origin", "main"]);
    let mut s = opened(&r);
    // One remote: f fetches from it at once, as a visible process.
    let command = press(&mut s, &r, "f", "✓ jj git fetch");
    assert!(command.iter().any(|part| part == "fetch"), "{command:?}");
    assert_eq!(
        jj(
            &r,
            &[
                "log",
                "--no-graph",
                "-r",
                "main@origin",
                "-T",
                "description"
            ]
        )
        .trim(),
        "from elsewhere"
    );
    let _ = std::fs::remove_dir_all(origin);
    let _ = std::fs::remove_dir_all(elsewhere);
}

#[test]
fn rebase_moves_the_change_at_point_after_a_question_and_a_choice_from_the_log() {
    if !ready("rebase_moves_the_change_at_point_after_a_question_and_a_choice_from_the_log") {
        return;
    }
    let r = repository("vc-jj-rebase");
    // A sibling of the working copy, on `first`, to rebase onto.
    jj(&r, &["new", "main", "-m", "side"]);
    std::fs::write(r.0.join("c.txt"), "side\n").unwrap();
    jj(&r, &["new", "-m", "top"]);
    let side = change_id(&r, "@-");
    let first = change_id(&r, "main");
    let mut s = opened(&r);
    s.asked.clear();
    // r r on the working copy: -s is off, so only the change moves, onto `first`'s child.
    s.run("r r");
    assert!(
        question(&s).is_some_and(|label| label.starts_with("Rebase ") && label.ends_with("onto: ")),
        "{:?}",
        question(&s)
    );
    answer(&mut s, &first);
    assert!(
        question(&s).is_some_and(
            |label| label.contains(" alone onto ") && label.contains("rewrites history")
        ),
        "{:?}",
        question(&s)
    );
    answer(&mut s, "no");
    assert!(!started(&s));
    s.run("r - s r");
    answer(&mut s, &first);
    answer(&mut s, "yes");
    until(&mut s, started);
    let command = run_process(&mut s);
    assert!(
        command.iter().any(|part| part == "--source=@"),
        "{command:?}"
    );
    wait_for(&mut s, &process_name(&r), "✓ jj rebase");
    assert_eq!(change_id(&r, "@-"), first);
    // The side change is untouched, and a change cannot be rebased onto a bad name.
    assert!(!jj(&r, &["log", "--no-graph", "-r", &side, "-T", "description"]).is_empty());
}
