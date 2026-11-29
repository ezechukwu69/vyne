//! The Rust functions Scheme calls, each with what help says about it.

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::context::Context;
use crate::documentation::Documentation;

/// Registers each helper and documents it from the same entry, so that none can be
/// without the other.
macro_rules! helpers {
    ($($function:path => $name:literal, $category:literal, $arguments:literal,
        $description:literal, $example:literal;)*) => {
        pub(crate) fn register(engine: &mut Engine) {
            $(engine.register_fn($name, $function);)*
        }

        pub(crate) fn documentation() -> Vec<Documentation> {
            vec![$(Documentation {
                name: $name.to_owned(),
                category: $category.to_owned(),
                arguments: $arguments.to_owned(),
                description: $description.to_owned(),
                example: $example.to_owned(),
            }),*]
        }
    };
}

helpers! {
    Context::command_name => "command-name", "commands", "cx",
        "Return the name the command was run by.",
        "(command-name cx)";
    Context::typed_text => "typed-text", "commands", "cx",
        "Return the text typed or pasted that ran the command, or #f if none did. Line breaks are as the buffer keeps them.",
        "(or (typed-text cx) \"nothing typed\")";
    Context::buffer_name => "buffer-name", "buffers", "cx",
        "Return the buffer's name.",
        "(message! cx (string-append \"In \" (buffer-name cx)))";
    Context::buffer_names => "buffer-names", "buffers", "cx",
        "Return the names of the open buffers, oldest first.",
        "(message! cx (car (buffer-names cx)))";
    Context::show_buffer => "%show-buffer!", "internal", "cx name",
        "Show the buffer of a name in the window, without asking the display function: see display-buffer. It happens after the command's edits and its other requests. If a command asks twice, the last one counts. A name no buffer had when the command began is an error.",
        "(%show-buffer! cx \"*scratch*\")";
    Context::buffer_id => "buffer-id", "buffers", "cx name",
        "Return the number of the open buffer of a name, or #f if there was none when the command began. A buffer keeps its number while it is open, and no later buffer is given it.",
        "(buffer-id cx \"*scratch*\")";
    Context::buffer_name_of => "buffer-name-of", "buffers", "cx id",
        "Return the name of the open buffer of a number, or #f if there was none when the command began.",
        "(buffer-name-of cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_file => "buffer-file", "buffers", "cx id",
        "Return the path of the file of the buffer of a number, or #f if it has none or is not open.",
        "(buffer-file cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_modified => "buffer-modified?", "buffers", "cx id",
        "Return whether the buffer of a number had changes not saved when the command began, or #f if it is not open. A buffer without a file counts as changed once typed in.",
        "(buffer-modified? cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_size_of => "buffer-size-of", "buffers", "cx id",
        "Return the length in bytes of the text of the buffer of a number, as it was when the command began, or #f if it was not open.",
        "(buffer-size-of cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_substring_of => "buffer-substring-of", "buffers", "cx id start end",
        "Return the text between two positions of the buffer of a number, as it was when the command began, or #f if it was not open. Positions count bytes from zero; ones outside the text or inside a character are an error.",
        "(buffer-substring-of cx (buffer-id cx \"*scratch*\") 0 0)";
    Context::search_text => "search-text", "searching", "cx id text from",
        "Return where a text first is, at or after a position, in the buffer of a number as it was when the command began, as a list of its start and end, or #f if it is not found. Capitals count. For the buffer shown, give (buffer-id cx (buffer-name cx)).",
        "(search-text cx (buffer-id cx (buffer-name cx)) \"TODO\" 0)";
    Context::search_regexp => "search-regexp", "searching", "cx id pattern from",
        "As search-text, for the first stretch that a regular expression matches. A pattern that cannot be read is an error.",
        "(search-regexp cx (buffer-id cx (buffer-name cx)) \"[0-9]+\" 0)";
    Context::buffer_version => "buffer-version", "buffers", "cx id",
        "Return how many changes the text of the buffer of a number had when the command began, or #f if it is not open.",
        "(buffer-version cx (buffer-id cx \"*scratch*\"))";
    Context::kill_buffer => "kill-buffer!", "buffers", "cx id",
        "Close the buffer of a number after the command's edits, with its other requests about buffers in the order made. Windows showing it show another. A buffer with a file and unsaved changes is kept, with a message; one being written is closed once that is done; *messages* is never closed, and a new empty *scratch* takes the place of a closed one. A number no buffer had when the command began is an error.",
        "(let ([id (buffer-id cx \"notes.txt\")]) (if id (kill-buffer! cx id) #f))";
    Context::discard_buffer => "discard-buffer!", "buffers", "cx id version",
        "As kill-buffer!, but the unsaved changes are lost with the buffer, if its text still has the version given: see buffer-version. Ask the user first.",
        "(let ([id (buffer-id cx \"notes.txt\")]) (if id (discard-buffer! cx id (buffer-version cx id)) #f))";
    Context::save_buffer_by_id => "save-buffer-by-id!", "files", "cx id",
        "Save the buffer of a number to its file if it has changes, after the command's edits, with its other requests about buffers in the order made. A number no buffer had when the command began is an error.",
        "(let ([id (buffer-id cx \"notes.txt\")]) (if id (save-buffer-by-id! cx id) #f))";
    Context::buffer_path => "buffer-path", "buffers", "cx",
        "Return the path of the buffer's file, or #f if it has none.",
        "(or (buffer-path cx) \"no file\")";
    Context::buffer_size => "buffer-size", "buffers", "cx",
        "Return the length of the buffer's text in bytes, which is the position of its end.",
        "(buffer-size cx)";
    Context::buffer_substring => "buffer-substring", "buffers", "cx start end",
        "Return the text between two positions. Positions count bytes from zero; one outside the text or inside a character is an error.",
        "(buffer-substring cx 0 (buffer-size cx))";
    Context::next_grapheme => "next-grapheme", "buffers", "cx position",
        "Return the position after the character, as a reader sees it, that follows a position; at the end, the end.",
        "(next-grapheme cx 0)";
    Context::previous_grapheme => "previous-grapheme", "buffers", "cx position",
        "Return the position before the character, as a reader sees it, that precedes a position; at the start, zero.",
        "(previous-grapheme cx (buffer-size cx))";
    Context::line_count => "line-count", "buffers", "cx",
        "Return the number of lines. A text that ends with a line break has an empty last line.",
        "(line-count cx)";
    Context::line_at => "line-at", "buffers", "cx position",
        "Return the number, from zero, of the line a position is on.",
        "(line-at cx (buffer-size cx))";
    Context::line_start => "line-start", "buffers", "cx line",
        "Return the position where a line starts. Lines count from zero; one that does not exist is an error.",
        "(line-start cx 0)";
    Context::line_end => "line-end", "buffers", "cx line",
        "Return the position where a line ends, before its line break.",
        "(buffer-substring cx (line-start cx 0) (line-end cx 0))";
    Context::selections => "selections", "selections", "cx",
        "Return the selections as a list of lists, each an anchor and a head. A cursor has both at one position.",
        "(map (lambda (range) (car (cdr range))) (selections cx))";
    Context::primary_selection => "primary-selection", "selections", "cx",
        "Return the index, in the list of selections, of the primary one.",
        "(list-ref (selections cx) (primary-selection cx))";
    Context::select => "select!", "selections", "cx selections primary",
        "Set the selections the window has after the command, as a list of lists of an anchor and a head, with the index of the primary one. Positions are in the text as the command's edits leave it.",
        "(select! cx (list (list 0 (buffer-size cx))) 0)";
    Context::replace => "replace!", "editing", "cx start end text",
        "Replace the text between two positions. Every edit of a command uses positions in the text the command was given, whatever its other edits do; edits must not overlap. Insertions at one place keep their order. The edits are made together when the command returns, as one undo step.",
        "(replace! cx 0 0 \"> \")";
    Context::undo => "undo!", "editing", "cx",
        "Undo the user's latest change in the buffer, after the command's own edits.",
        "(undo! cx)";
    Context::redo => "redo!", "editing", "cx",
        "Redo the change the user last undid in the buffer, after the command's own edits.",
        "(redo! cx)";
    Context::save => "save!", "files", "cx",
        "Save the buffer to its file, after the command's own edits.",
        "(save! cx)";
    Context::save_anyway => "save-anyway!", "files", "cx",
        "Save the buffer to its file, after the command's own edits, even if the file has changed on disk since it was read.",
        "(save-anyway! cx)";
    Context::recover => "recover!", "files", "cx",
        "Replace the buffer's text with the text an earlier run kept for its file and never saved, after the command's own edits. The file is not written.",
        "(recover! cx)";
    Context::discard_recovery => "discard-recovery!", "files", "cx",
        "Remove the text an earlier run kept for the buffer's file.",
        "(discard-recovery! cx)";
    Context::prompt => "%prompt!", "internal", "cx label command candidates",
        "Ask the user to choose among candidates, each a list of a text and then perhaps a note, a kind and a key. See prompt!.",
        "(%prompt! cx \"Colour: \" \"pick-colour\" (list (list \"red\")))";
    Context::prompt_source => "%prompt-source!", "internal", "cx label command source",
        "Ask the user to choose among the candidates a source of this number finds for the input. See prompt!.",
        "(%prompt-source! cx \"Colour: \" \"pick-colour\" 1)";
    Context::prompt_text => "prompt-text!", "prompts", "cx label command initial",
        "Ask the user for any text, beginning with an input that may be empty. The command named is then run, and prompt-answer gives it what was entered.",
        "(prompt-text! cx \"Name: \" \"greet\" \"\")";
    Context::prompt_file => "prompt-file!", "prompts", "cx label command initial",
        "Ask the user for a file, beginning with an input such as a directory ending with /, and completing the names in the directory it has reached. The command named is then run, and prompt-answer gives it the path, which need not exist.",
        "(prompt-file! cx \"Find file: \" \"find-file\" (buffer-directory cx))";
    Context::write_file => "write-file!", "files", "cx path command",
        "Write the buffer to the file at an absolute path, after the command's edits, and have it visit that file and take its name once written. If there is a file there already, nothing is written: the command named is run instead, and command-data gives it a list of the file's true path. It may ask the user and then call write-file-anyway!. Nothing is written if another buffer visits that file.",
        "(write-file! cx \"/tmp/notes\" \"write-file\")";
    Context::write_file_anyway => "write-file-anyway!", "files", "cx path",
        "Write the buffer to the file at an absolute path as write-file! does, replacing a file that is there.",
        "(write-file-anyway! cx \"/tmp/notes\")";
    Context::prompt_answer => "prompt-answer", "prompts", "cx",
        "Return what the user answered if the command was run to receive the answer to a prompt, and #f otherwise.",
        "(prompt-answer cx)";
    Context::prompt_command => "prompt-command", "prompts", "cx",
        "Return the name of the command that gets the answer of the prompt the command was run in, or #f if it was not run in a prompt.",
        "(prompt-command cx)";
    Context::prompt_for_file => "prompt-for-file?", "prompts", "cx",
        "Return whether the command was run in a prompt that asks for a file.",
        "(prompt-for-file? cx)";
    Context::prompt_candidates => "prompt-candidates", "prompts", "cx",
        "Return the candidates that matched the input of the prompt the command was run in, best first, each as the string that accepting it would answer with: in a file prompt it begins with the directory, and a directory ends with /. The list is empty if nothing matches, if the prompt is for text, and while a directory is being listed. Return #f if the command was not run in a prompt. Like all a command reads, this is what there was when it began.",
        "(let ([offered (prompt-candidates cx)])\n  (if offered (message! cx (number->string (length offered))) #f))";
    Context::prompt_selected => "prompt-selected", "prompts", "cx",
        "Return the index, in the list prompt-candidates gives, of the candidate selected when the command began, or #f if none was or the command was not run in a prompt.",
        "(let ([at (prompt-selected cx)])\n  (if at (message! cx (list-ref (prompt-candidates cx) at)) #f))";
    Context::select_candidate => "select-candidate!", "prompts", "cx index",
        "Select a candidate of the prompt the command was run in, by its index in the list prompt-candidates gives, after the command's edits and its other requests. The candidate chosen is selected even if it has moved, as the edits may have it do; if it is no longer among those matching, the command says so and a following accept-candidate! does nothing. If a command asks twice, the last one counts. An index that is not in the list is an error, as is running outside a prompt.",
        "(if (prompt-selected cx) (select-candidate! cx 0) #f)";
    Context::accept_candidate => "accept-candidate!", "prompts", "cx",
        "Answer the prompt the command was run in as minibuffer-accept does, after the command's edits, its other requests and any select-candidate!: with the selected candidate, going into it if it is a directory of a file prompt. The candidates are those matching the input as the command leaves it, and an edit of the input selects the first, or none in a file prompt whose input ends in /. With none selected, a file prompt and a prompt for text take the input, and others take it only if it is a candidate, saying No match otherwise. If a directory listing arrives while the command runs, the answer is what RET would give then, though the command saw no candidates. Only run-command! comes later; a prompt! the same command asks for is refused, as this prompt is still open when it is asked. Of this and accept-input!, the last asked counts. Running outside a prompt is an error.",
        "(if (prompt-candidates cx) (accept-candidate! cx) #f)";
    Context::accept_input => "accept-input!", "prompts", "cx",
        "Answer the prompt the command was run in with its input as it is, whatever is selected, as minibuffer-accept-input does, after the command's edits and its other requests. A prompt that requires one of its candidates says No match unless the input is one. Of this and accept-candidate!, the last asked counts. Running outside a prompt is an error.",
        "(if (prompt-candidates cx) (accept-input! cx) #f)";
    Context::session => "%session", "internal", "cx",
        "Return the number of the session the command was run in.",
        "(%session cx)";
    Context::close_prompt => "close-prompt!", "prompts", "cx",
        "Close the prompt the command was run in without answering it, after the command's edits and its other requests, such as showing a buffer. Of this, accept-candidate! and accept-input!, the last asked counts. Running outside a prompt is an error.",
        "(if (prompt-candidates cx) (close-prompt! cx) #f)";
    Context::matching_style => "matching-style", "prompts", "cx",
        "Return how the input of the prompt the command was run in is matched: words, prefix, substring, regexp or flex. Return #f if the command was not run in a prompt.",
        "(matching-style cx)";
    Context::set_matching_style => "%set-matching-style!", "internal", "cx name own",
        "Match a prompt's input in the way named: see set-matching-style!. Own says that a script defined a style of the name.",
        "(begin (prompt! cx \"Colour: \" \"pick-colour\" (list \"red\"))\n       (%set-matching-style! cx \"flex\" #f))";
    Context::history_order => "history-order", "prompts", "cx",
        "Return whether the prompt the command was run in lists what was chosen before first. Return #f too if the command was not run in a prompt.",
        "(history-order cx)";
    Context::set_history_order => "set-history-order!", "prompts", "cx on",
        "List the candidates chosen before in answer to the same command first, the latest first, or do not. A candidate that is what was typed stays ahead of them. It is for the prompt the same command asks, or else the one the command runs in, in place of the history-order setting. With neither, the command says there is no prompt.",
        "(begin (prompt! cx \"Colour: \" \"pick-colour\" (list \"red\"))\n       (set-history-order! cx #t))";
    Context::preview_themes => "preview-themes!", "prompts", "cx",
        "While a prompt is open, draw with the theme its selected candidate names, and with the settings' themes again once it closes. It is for the prompt the same command asks, or else the one the command runs in. With neither, the command says there is no prompt.",
        "(begin (prompt! cx \"Look: \" \"pick-look\" (theme-names))\n       (preview-themes! cx))";
    Context::command_data => "command-data", "prompts", "cx",
        "Return the strings the command was run with: those a prompt-with-data! kept, for a command receiving its answer; the path in the way, for a command that write-file! runs; or what a task came to, for the command start-task! names. Otherwise the list is empty.",
        "(command-data cx)";
    Context::beside_data => "%beside-data", "internal", "cx",
        "Return what a hook run beside typing is about, or #f outside one.",
        "(%beside-data cx)";
    Context::keep_with_prompt => "%prompt-keep!", "internal", "cx data",
        "Hand these strings back with the answer to the prompt the same command asks for. See prompt-with-data!.",
        "(%prompt-keep! cx (list \"notes.txt\"))";
    Context::open_file => "open-file!", "files", "cx path",
        "Show the file at an absolute path in the window, after the command's edits and its other requests. If a command asks twice, the last one counts.",
        "(open-file! cx \"/etc/hosts\")";
    Context::show_at_line => "show-at-line!", "files", "cx line",
        "Put the cursor at the start of a line, counted from one, of what the command shows with display-buffer or opens with open-file!, once it is shown. A line past the end is the last. A command that shows and opens nothing is not moved.",
        "(begin (open-file! cx \"/etc/hosts\") (show-at-line! cx 2))";
    Context::buffer_directory => "buffer-directory", "files", "cx",
        "Return the directory of the buffer's file, ending with /, or / if it has no file.",
        "(buffer-directory cx)";
    Context::commands => "command-list", "commands", "cx",
        "Return the commands offered to users, each as a list of its name and description.",
        "(message! cx (car (car (command-list cx))))";
    Context::command_keys => "command-keys", "commands", "cx name",
        "Return the key sequences that run a command offered to users, as the global keys were when the command began, in a fixed order. The list is empty if none do, or there is no such command.",
        "(command-keys cx \"undo\")";
    Context::command_category => "command-category", "commands", "cx name",
        "Return the category of a command offered to users, or #f if there is no such command.",
        "(command-category cx \"undo\")";
    Context::evaluate => "evaluate!", "commands", "cx code",
        "Evaluate a string of Scheme after this command, in the same buffer. The code may use cx, which is then the context of the evaluation, to change the buffer. The value of its last expression is shown in the message area, or Evaluated if it has none, and an error is shown there too. The user's keys wait for it, and C-g stops it. If a command asks twice, the last one counts.",
        "(evaluate! cx \"(+ 1 2)\")";
    Context::run_command => "run-command!", "commands", "cx name",
        "Run a command by name after this one, as if the user had run it. If a command asks twice, the last one counts.",
        "(run-command! cx 'end-of-buffer)";
    Context::next_word => "next-word", "buffers", "cx position",
        "Return the position where the word after a position ends, or the end of the text. A word is a run of letters and digits.",
        "(next-word cx 0)";
    Context::previous_word => "previous-word", "buffers", "cx position",
        "Return the position where the word before a position starts, or zero.",
        "(previous-word cx (buffer-size cx))";
    Context::text_size => "text-size", "buffers", "cx text",
        "Return how many bytes a string takes, which is how far it moves the positions after it.",
        "(text-size cx \"é\")";
    Context::mark => "mark", "selections", "cx",
        "Return the positions marked in the buffer, one for each cursor that set them, or #f if none are.",
        "(mark cx)";
    Context::set_mark => "set-mark!", "selections", "cx positions",
        "Mark positions in the buffer, given in the text as it is after the command's edits.",
        "(set-mark! cx (list 0))";
    Context::push_mark => "push-mark!", "selections", "cx positions",
        "Mark positions as set-mark! does, keeping the marks they replace to go back to. Sixteen are kept for each window and buffer.",
        "(push-mark! cx (list 0))";
    Context::pop_mark => "pop-mark!", "selections", "cx",
        "After the command's edits, move to the marks and make the ones kept before them the marks. It says so if there are none.",
        "(pop-mark! cx)";
    Context::prefix_argument => "prefix-argument", "commands", "cx",
        "Return the number the user gave the command with C-u or digit keys, or #f if none. C-u alone gives four.",
        "(prefix-argument cx)";
    Context::plain_prefix_argument => "plain-prefix-argument?", "commands", "cx",
        "Return whether the command was given C-u with no number or sign.",
        "(plain-prefix-argument? cx)";
    Context::window_lines => "window-lines", "windows", "cx",
        "Return how many lines of text the window shows.",
        "(window-lines cx)";
    Context::show_cursor_at => "show-cursor-at!", "windows", "cx line",
        "After the command's edits, scroll so that the cursor's line is so many lines below the top of the window, which is zero, as far as the window and the text allow. If a command asks twice, the last one counts.",
        "(show-cursor-at! cx 0)";
    Context::last_recenter => "last-command-recentered", "windows", "cx",
        "Return the step the command before this one said it had scrolled around the cursor to, or #f.",
        "(last-command-recentered cx)";
    Context::recentered => "recentered!", "windows", "cx step",
        "Say that the command scrolled around the cursor, to this step of its round, for the next command to ask about.",
        "(recentered! cx 0)";
    Context::mark_active => "mark-active?", "selections", "cx",
        "Return whether moving selects from the mark.",
        "(mark-active? cx)";
    Context::set_mark_active => "set-mark-active!", "selections", "cx active",
        "Say whether moving is to select from the mark. A command that changes the text ends it unless it says otherwise.",
        "(set-mark-active! cx #t)";
    Context::kill => "kill!", "killing", "cx pieces join",
        "Keep text the command removes, a string for each cursor. The join is \"new\" for a kill of its own, or \"after\" or \"before\" to add to the latest one.",
        "(kill! cx (list \"gone\") \"new\")";
    Context::copy => "copy!", "killing", "cx pieces",
        "Keep a copy of text, a string for each cursor, as a kill that later killing does not add to by itself.",
        "(copy! cx (list \"copied\"))";
    Context::kill_ring_length => "kill-ring-length", "killing", "cx",
        "Return how many kills are kept.",
        "(kill-ring-length cx)";
    Context::kill_ring_ref => "kill-ring-ref", "killing", "cx back",
        "Return the kill so many before the latest, which is zero, as a string for each of the command's selections, with the buffer's line endings; or #f if there is none. A kill made with another number of cursors gives each the whole of it, a line apiece.",
        "(kill-ring-ref cx 0)";
    Context::last_kill => "last-command-killed?", "killing", "cx",
        "Return whether the command before this one killed text.",
        "(last-command-killed? cx)";
    Context::last_yank => "last-command-yanked", "killing", "cx",
        "Return which kill the command before this one yanked, counting back from the latest, or #f if it yanked none.",
        "(last-command-yanked cx)";
    Context::yanked => "yanked!", "killing", "cx back",
        "Say that the command yanked the kill so many before the latest.",
        "(yanked! cx 0)";
    Context::capitalized => "capitalized", "editing", "cx text",
        "Return a string with its first character in title case and the rest in lower case.",
        "(capitalized cx \"vYNE\")";
    Context::command_documentation => "command-documentation", "help", "cx name",
        "Return what there is to say of a command, whether users are offered it or not, as a list of its description, category, example, \"yes\" or \"no\" for being offered, and the keys that ran it when the command began, joined by commas. Return #f if there is no command of the name.",
        "(command-documentation cx \"undo\")";
    Context::command_names => "command-names", "help", "cx",
        "Return the names of every command, those offered to users first.",
        "(length (command-names cx))";
    Context::key_bindings => "key-bindings", "help", "cx",
        "Return the key sequences in effect in the buffer when the command began, each as a list of the keys and the command they run. The keys of prompts and searches are not among them.",
        "(length (key-bindings cx))";
    Context::keymap_bindings => "keymap-bindings", "help", "cx name",
        "Return the key sequences that the keymap of a name binds, such as that of a mode, each as a list of the keys and the command they run. A name with no keymap has none. The global keymap has no name: key-bindings returns what is in effect.",
        "(keymap-bindings cx \"help-mode\")";
    Context::set_text => "set-buffer-text!", "buffers", "cx name text",
        "Make the buffer of a name, one that only Vyne writes in, hold a text, after the command's edits, with every cursor in it at the start. The buffer is made if there is none, and display-buffer in the same command shows it. A buffer the user edits, a file's or *messages* is refused with a message.",
        "(begin (set-buffer-text! cx \"*notes*\" \"Hello\") (display-buffer cx \"*notes*\"))";
    Context::called_name => "called-name", "help", "cx",
        "Return the name of the function whose call is being typed at the cursor, if documentation-source! or its documentation gives a line for it in the buffer's major mode, and #f otherwise.",
        "(message! cx (or (called-name cx) \"No call here\"))";
    Context::set_linked_text => "%set-linked-text!", "internal", "cx name text links",
        "As set-buffer-text!, with stretches of the text to be shown as links: each a list of a start and an end, counted in bytes, in order and apart.",
        "(%set-linked-text! cx \"*help*\" \"See undo.\" (list (list 4 8)))";
    Context::show_previous => "show-previous-buffer!", "buffers", "cx",
        "Show what the window showed before the buffer it shows now, after the command ends. If there is nothing, nothing happens.",
        "(show-previous-buffer! cx)";
    Context::split_window => "split-window!", "windows", "cx side",
        "Split the window in two after the command ends, \"below\" or to the \"right\". Both show the buffer at the same place, and the one split keeps the keyboard. A window too short to split below is left, with a message.",
        "(split-window! cx \"right\")";
    Context::delete_window => "delete-window!", "windows", "cx",
        "Close the window after the command ends, giving its room to its neighbour. The only window stays, with a message.",
        "(begin (split-window! cx \"below\") (delete-window! cx))";
    Context::delete_other_windows => "delete-other-windows!", "windows", "cx",
        "Close every other window after the command ends.",
        "(delete-other-windows! cx)";
    Context::other_window => "other-window!", "windows", "cx count",
        "Move the keyboard that many windows on after the command ends, left to right and top to bottom, around from the last to the first. A negative count goes back.",
        "(other-window! cx 1)";
    Context::use_other_window => "use-other-window!", "windows", "cx",
        "Move the keyboard to the next window after the command ends, splitting the only one first. display-buffer and open-file! in the same command then show what they show there.",
        "(begin (use-other-window! cx) (display-buffer cx \"*messages*\"))";
    Context::window_ids => "window-ids", "windows", "cx",
        "Return the numbers of the windows as the command began, left to right and top to bottom, then a floating popup.",
        "(length (window-ids cx))";
    Context::current_window => "current-window", "windows", "cx",
        "Return the number of the window that had the keyboard when the command began.",
        "(current-window cx)";
    Context::window_buffer => "window-buffer", "windows", "cx window",
        "Return the name of the buffer a window showed when the command began, or #f if there is no window of that number.",
        "(window-buffer cx (current-window cx))";
    Context::window_height => "window-height", "windows", "cx window",
        "Return the lines of text a window showed when the command began, or #f if there is no window of that number.",
        "(window-height cx (current-window cx))";
    Context::select_window => "select-window!", "windows", "cx window",
        "Give the keyboard to the window of a number after the command ends. If there is no such window by then, there is a message.",
        "(select-window! cx (car (window-ids cx)))";
    Context::resize_window => "resize-window!", "windows", "cx side amount",
        "Make the window larger after the command ends, or smaller if the amount is negative, at the cost of the part beside it: \"below\" counts lines of height, and \"right\" percent of the width the two share. Panels and popups cannot be resized, and each part keeps some room.",
        "(begin (split-window! cx \"below\") (resize-window! cx \"below\" 3))";
    Context::refresh_text => "refresh-buffer-text!", "buffers", "cx name text",
        "As set-buffer-text!, keeping each cursor on its line.",
        "(refresh-buffer-text! cx \"*list*\" \"one\\ntwo\")";
    Context::refresh_text_at => "refresh-buffer-text-at!", "buffers", "cx name text line",
        "As set-buffer-text!, putting every cursor in the buffer at the start of a line, counted from zero, or of the last one if there are fewer.",
        "(refresh-buffer-text-at! cx \"*list*\" \"one\\ntwo\" 1)";
    Context::inhibit_read_only => "inhibit-read-only!", "buffers", "cx",
        "Let this command's edits change a buffer the user cannot type in, such as a directory listing. *messages* and prompts excepted.",
        "(inhibit-read-only! cx)";
    Context::watch => "watch-directories!", "files", "cx name paths",
        "Watch the directories at these full paths for the buffer of a name, in place of those it watched; none stops watching. When a file is added to one, removed from it or renamed, directory-changed-hook runs while a window shows the buffer, or when one next does, and hook-data gives the buffer's name and the directory. Changes to what is in a file are not told. The buffer must be there once the command's text has been set.",
        "(begin (set-buffer-text! cx \"*list*\" \"\") (watch-directories! cx \"*list*\" (list \"/\")))";
    Context::set_read_only => "set-buffer-read-only!", "buffers", "cx on",
        "Stop the user typing in the command's buffer, or let them, after the command ends and before any text it sets with set-buffer-text!. *messages* and prompts cannot be changed so.",
        "(set-buffer-read-only! cx #f)";
    Context::quit_window => "quit-window!", "windows", "cx",
        "Put away what the window shows after the command ends. A window that a display rule made for the buffer is closed, and the keyboard goes back to where it was; any other shows what it showed before.",
        "(quit-window! cx)";
    Context::toggle_popup => "toggle-popup!", "windows", "cx",
        "Put the popup up or away after the command ends, keeping its buffer. One brought up is the one up last, and takes the keyboard. Buffers become popups by display rules: see display-rule!. With none there is a message.",
        "(toggle-popup! cx)";
    Context::next_popup => "next-popup!", "windows", "cx",
        "Bring up the popup after the one up, in the order they first came up and around from the last, and give it the keyboard. With none up, bring up the one up last.",
        "(next-popup! cx)";
    Context::remember => "%remember!", "internal", "cx name answer",
        "Have the editor keep an answer under a name, as it keeps those to prompts.",
        "(%remember! cx \"menu:greet-menu\" \"- l\")";
    Context::save_defaults => "%save-defaults!", "internal", "cx menu values",
        "Have the editor keep a list of strings as the saved defaults of the menu of a name, or with none forget them.",
        "(%save-defaults! cx \"greet-menu\" (list))";
    Context::forget_history => "%forget-history!", "internal", "cx",
        "Forget the answers the editor keeps, and remove the file that keeps them between runs: see the command forget-history.",
        "(%forget-history! cx)";
    Context::matched_rules => "%matched-rules!", "internal", "cx names",
        "Say which display rules that match by a procedure match the buffer this command is showing: see display-buffer.",
        "(%matched-rules! cx (list))";
    Context::read_key => "read-key-sequence!", "keys", "cx command",
        "Give the next key sequence the user types to the command of a name instead of running what it is bound to. The command's command-data is then a list of the keys and the command they would have run, or an empty string. C-g gives up.",
        "(read-key-sequence! cx \"describe-key\")";
    Context::open_menu => "%open-menu!", "internal", "cx command title entries data",
        "Show a menu when the command ends: see define-menu. Each entry is a list of five strings: the heading it is under, its keys, its description, a value shown after that, and anything if it is set or an empty string. Choosing an entry closes the menu and runs the command named, whose command-data is the keys followed by the data.",
        "(%open-menu! cx \"help-menu\" \"Title\" (list (list \"Group\" \"a\" \"An entry\" \"\" \"\")) (list))";
    Context::major_mode => "major-mode", "modes", "cx",
        "Return the name of the buffer's major mode, or #f if it has none.",
        "(or (major-mode cx) \"no mode\")";
    Context::minor_modes => "minor-modes", "modes", "cx",
        "Return the names of the minor modes on in the buffer, the latest turned on first.",
        "(length (minor-modes cx))";
    Context::set_major_mode => "set-major-mode!", "modes", "cx name",
        "Edit the buffer in the major mode of a name from when the command returns, and run that mode's hook. The buffer keeps the mode whatever its file is called. A name that is no major mode is told of in the message area.",
        "(set-major-mode! cx 'text-mode)";
    Context::set_minor_mode => "set-minor-mode!", "modes", "cx name on",
        "Turn the minor mode of a name on, or with #f off, in the buffer from when the command returns. Turning one on runs its hook. A name that is no minor mode is told of in the message area.",
        "(begin\n  (define-minor-mode 'focus-mode \"Focus\" \"Keep to the task.\")\n  (set-minor-mode! cx 'focus-mode #t))";
    Context::toggle_minor_mode => "toggle-minor-mode!", "modes", "cx name",
        "Turn the minor mode of a name on in the buffer if it is off, and off if it is on, as set-minor-mode! does.",
        "(begin\n  (define-minor-mode 'focus-mode \"Focus\" \"Keep to the task.\")\n  (toggle-minor-mode! cx 'focus-mode))";
    Context::message => "message!", "messages", "cx text",
        "Show a line in the message area when the command returns.",
        "(message! cx \"Done\")";
    Context::disconnect => "disconnect!", "session", "cx",
        "End the connection of the client that ran the command. A server left with no client then quits, unless the setting keep-server-running is on.",
        "(disconnect! cx)";
}
