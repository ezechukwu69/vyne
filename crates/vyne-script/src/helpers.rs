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
    Context::buffer_read_only => "buffer-read-only?", "buffers", "cx id",
        "Return whether the text of the buffer of a number could not be changed by typing when the command began, or #f if it is not open.",
        "(buffer-read-only? cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_size_of => "buffer-size-of", "buffers", "cx id",
        "Return the length in bytes of the text of the buffer of a number, as it was when the command began, or #f if it was not open.",
        "(buffer-size-of cx (buffer-id cx \"*scratch*\"))";
    Context::buffer_line_range_of => "buffer-line-range-of", "buffers", "cx id line",
        "Return where a line (from zero) of the buffer of a number starts and ends, before its line break, as a list of two byte positions, as the buffer was when the command began; #f if it was not open or has no such line.",
        "(buffer-line-range-of cx (buffer-id cx \"*scratch*\") 0)";
    Context::buffer_substring_of => "buffer-substring-of", "buffers", "cx id start end",
        "Return the text between two positions of the buffer of a number, as it was when the command began, or #f if it was not open. Positions count bytes from zero; ones outside the text or inside a character are an error.",
        "(buffer-substring-of cx (buffer-id cx \"*scratch*\") 0 0)";
    Context::search_text => "search-text", "searching", "cx id text from",
        "Return where a text first is, at or after a position, in the buffer of a number as it was when the command began, as a list of its start and end, or #f if it is not found. Capitals count. For the buffer shown, give (buffer-id cx (buffer-name cx)).",
        "(search-text cx (buffer-id cx (buffer-name cx)) \"TODO\" 0)";
    Context::text_matches => "text-matches", "searching", "cx text start end words limit",
        "Return where a text is between two positions of the buffer, each place as a list of its start and end, none over another. Capitals count, and a text may run over the ends of lines. With words true, a text that is a word is not found inside a longer one. There are at most as many as the limit, the first ones in order; with a negative limit, the last ones, from the end.",
        "(text-matches cx \"TODO\" 0 (buffer-size cx) #t 100)";
    Context::word_at => "word-at", "buffers", "cx position",
        "Return the start and end of the word at a position or ending there, or #f if there is none. A word is letters, digits and _, as names in programs are.",
        "(word-at cx 0)";
    Context::search_regexp => "search-regexp", "searching", "cx id pattern from",
        "As search-text, for the first stretch that a regular expression matches. A pattern that cannot be read is an error.",
        "(search-regexp cx (buffer-id cx (buffer-name cx)) \"[0-9]+\" 0)";
    Context::matching_lines => "matching-lines", "searching", "cx id pattern limit",
        "Return the lines of the buffer of a number that a regular expression matches, at most so many: each a list of strings, its number from zero, its text, and where each match starts and ends in it, in bytes, joined by spaces. Capitals count only if the pattern has one. A pattern that cannot be read is an error.",
        "(matching-lines cx (buffer-id cx (buffer-name cx)) \"[0-9]+\" 100)";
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
    Context::syntax_grammar => "syntax-grammar", "syntax", "cx",
        "Return the name of the grammar that parsed the buffer's text, or #f if none has.",
        "(or (syntax-grammar cx) \"no grammar\")";
    Context::syntax_symbols => "%syntax-symbols", "internal", "cx",
        "Return the symbols of the buffer, each its name, kind, depth, start, end and where its name begins, or #f without syntax: see imenu.",
        "(%syntax-symbols cx)";
    Context::syntax_folds => "syntax-folds", "syntax", "cx",
        "Return the parts of the buffer that may be folded away, in order, each a list of the line it starts on and the last line to fold under that one, or #f if the buffer has no syntax. Lines count from zero.",
        "(syntax-folds cx)";
    Context::indent_folds => "indent-folds", "syntax", "cx",
        "Return the parts of the buffer that may be folded away by their indentation, in order, each a list of a line followed by more indented ones and the last of those: what folding does in a buffer with no grammar. Lines count from zero.",
        "(indent-folds cx)";
    Context::folds => "folds", "display", "cx",
        "Return what the window folds away of the buffer, in order, each a list of a line and the last of the lines folded under it. Lines count from zero.",
        "(folds cx)";
    Context::set_folds => "set-folds!", "display", "cx folds",
        "Fold lines away in the window, in place of what was folded, after the command's edits: a list of folds, each a list of a line and the last of the lines to fold under it. An empty list shows every line. A cursor in what is folded goes to the end of the line it is under, and moving one into a fold opens it. A fold that would hide nothing is left out. Those made by hand that are not in the list are open, and still remembered: see make-folds!.",
        "(set-folds! cx (list))";
    Context::made_folds => "made-folds", "display", "cx",
        "Return the folds made by hand in the window, open or closed, in order, each a list of a line and the last of the lines that fold under it. Lines count from zero.",
        "(made-folds cx)";
    Context::make_folds => "make-folds!", "display", "cx folds",
        "Fold lines away in the window beside what is folded already, after the command's edits, and remember each fold as made by hand: opened, it can be closed again, until its text is deleted or forget-folds! is called. They are given as to set-folds!, and may lie within or across one another.",
        "(make-folds! cx (list (list 0 1)))";
    Context::forget_folds => "forget-folds!", "display", "cx folds",
        "Forget folds made by hand in the window, given as made-folds returns them, and show their lines. Any that is not one is left alone if open, and opened if closed.",
        "(forget-folds! cx (made-folds cx))";
    Context::syntax_captures => "syntax-captures", "syntax", "cx name",
        "Return the stretches of a name in the buffer, in order, each its start and end, or #f if the buffer has no syntax. The name is a part such as function, class or comment, or any capture of the grammar's queries: see syntax-capture-names.",
        "(syntax-captures cx \"function\")";
    Context::syntax_object => "syntax-object", "syntax", "cx name inner start end",
        "Return the start and end of the part of a name to select when those positions are selected: the smallest that holds them and is not them, or else the next. With inner true it is what is within the part, such as a function's body. Return #f if there is none, or no syntax.",
        "(syntax-object cx \"function\" #f 0 0)";
    Context::syntax_enclosing => "syntax-enclosing", "syntax", "cx start end",
        "Return the start and end of the smallest part of the syntax that holds the stretch between two positions and more, or #f if there is none, or no syntax.",
        "(syntax-enclosing cx 0 0)";
    Context::syntax_indentation => "syntax-indentation", "syntax", "cx first last unit",
        "Return the indentation the syntax gives the lines from first to last, counted from zero, with unit as one step: each a list of where a line's leading blanks start and end and what to put there. Lines it says nothing certain of are left out. Return #f if the buffer has no rules to indent by.",
        "(syntax-indentation cx 0 1 (buffer-setting cx 'indent-unit))";
    Context::syntax_capture_names => "syntax-capture-names", "syntax", "cx",
        "Return the names syntax-captures takes in this buffer, or #f if it has no syntax.",
        "(syntax-capture-names cx)";
    Context::syntax_object_names => "syntax-object-names", "syntax", "cx",
        "Return the names of the parts syntax-object takes in this buffer, such as function, or #f if it has no syntax.",
        "(syntax-object-names cx)";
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
    Context::undo_to => "undo-to!", "editing", "cx how amount",
        "After the command's own edits, take the buffer's text to another state that the user's changes have brought it through, those undone and then typed over among them: with \"steps\", so many states later in the order they were made, or earlier if negative; with \"seconds\", the state it was in so many seconds after the present one was made, or before; with \"state\", the one of a number from undo-states!. What others have changed stays. If one of their changes is in the way, the text is left as it is and that is said.",
        "(undo-to! cx \"steps\" -1)";
    Context::undo_states => "undo-states!", "editing", "cx buffer command",
        "After the command ends, run another with the command-data \"undo-states\", the number of the buffer asked about (see buffer-id), and six strings for each state the user's changes have brought its text through, up to the newest 1000, the newest first: the state's number, when it was made in seconds since 1970 (\"\" for the text before any change), \"now\" for the present one, \"undo 2\" or \"redo 1\" for one so many undos or redoes away and \"\" for one on another branch, \"1\" if it is as the file was saved, and the beginnings of the text its change put in and took out.",
        "(undo-states! cx (buffer-id cx \"*scratch*\") \"undo-history-read\")";
    Context::undo_text => "undo-text!", "editing", "cx buffer state command",
        "After the command ends, run another with the command-data \"undo-text\", the number of a state of a buffer's text, as undo-states! gives it, the number of a line from one, and up to 80 lines of the text in that state from there, about what its change did: each led by a space, by + if the change put it in or by - if the change took it out. If a change of someone else's is in the way of showing it, \"blocked\" and who come after the number instead.",
        "(undo-text! cx (buffer-id cx \"*scratch*\") 0 \"undo-history-read\")";
    Context::save => "save!", "files", "cx",
        "Save the buffer to its file, after the command's own edits.",
        "(save! cx)";
    Context::save_anyway => "save-anyway!", "files", "cx",
        "Save the buffer to its file, after the command's own edits, even if the file has changed on disk since it was read.",
        "(save-anyway! cx)";
    Context::recover => "recover!", "files", "cx",
        "Replace the buffer's text with the text an earlier run kept for its file and never saved, after the command's own edits. The file is not written.",
        "(recover! cx)";
    Context::revert => "revert!", "files", "cx",
        "Read the buffer's file again and put what it holds in place of the text, after the command's own edits. Unsaved changes are replaced; undo brings them back. A text changed while the file is read is left as it is.",
        "(revert! cx)";
    Context::revert_buffer_by_id => "revert-buffer-by-id!", "files", "cx id",
        "As revert!, for the buffer of a number, after the command's edits, with its other requests about buffers in the order made. Unsaved changes are replaced; ask first. A number no buffer had when the command began is an error.",
        "(let ([id (buffer-id cx \"notes.txt\")]) (if id (revert-buffer-by-id! cx id) #f))";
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
    Context::prompt_secret => "prompt-secret!", "prompts", "cx label command",
        "Ask the user for a secret such as a password or a passphrase. The input is shown as dots, and neither it nor the answer is kept in the history of answers or listed with the command's others. The command named is then run, and prompt-answer gives it the text, which it must use and drop at once: never put it in a buffer, a message, a log, a file or a command's arguments.",
        "(prompt-secret! cx \"Passphrase: \" \"unlock\")";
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
    Context::accept_any_input => "accept-any-input!", "prompts", "cx",
        "Let any text answer the prompt the same command asks, and have RET give what is typed where the candidates for it have not come yet. Without this, a prompt whose candidates a procedure computes takes only one of them, and RET waits for them.",
        "(begin (prompt! cx \"Line: \" \"take-line\" (lambda (typed) (list typed)))\n       (accept-any-input! cx))";
    Context::suggest_only => "%prompt-suggest!", "internal", "cx",
        "Let any text answer the prompt the same command asks, as accept-any-input! does, and select none of its candidates until the user moves to one, so that RET gives what is typed even where a candidate matches it.",
        "(begin (prompt! cx \"Name: \" \"take-name\" (list \"Ada\"))\n       (%prompt-suggest! cx))";
    Context::preview_themes => "preview-themes!", "prompts", "cx",
        "While a prompt is open, draw with the theme its selected candidate names, and with the settings' themes again once it closes. It is for the prompt the same command asks, or else the one the command runs in. With neither, the command says there is no prompt.",
        "(begin (prompt! cx \"Look: \" \"pick-look\" (theme-names))\n       (preview-themes! cx))";
    Context::count_prompt_matches => "count-prompt-matches!", "prompts", "cx forward",
        "Have the prompt the same command asks count what its input, read as a regular expression with capitals counting, matches in the buffer the command was run in. In place of the count of candidates it shows which match a search from the cursor would go to, onward if forward is true and back if not, and how many there are. With no prompt asked, the command says there is no prompt.",
        "(begin (prompt-text! cx \"Pattern: \" \"take-pattern\" \"\")\n       (count-prompt-matches! cx #t))";
    Context::command_data => "command-data", "prompts", "cx",
        "Return the strings the command was run with: those a prompt-with-data! kept, for a command receiving its answer; the path in the way, for a command that write-file! runs; or what a task came to, for the command start-task! names. Otherwise the list is empty.",
        "(command-data cx)";
    Context::beside_data => "%beside-data", "internal", "cx",
        "Return what a hook run beside typing is about, or #f outside one.",
        "(%beside-data cx)";
    Context::keep_with_prompt => "%prompt-keep!", "internal", "cx data",
        "Hand these strings back with the answer to the prompt the same command asks for. See prompt-with-data!.",
        "(%prompt-keep! cx (list \"notes.txt\"))";
    Context::mark_prompt_paths => "%prompt-mark-changes!", "internal", "cx directory",
        "Say beside the candidates of the prompt the same command asks for, which are paths from the directory at this full path, what Git says has changed, once it has said.",
        "(%prompt-mark-changes! cx \"/home/ada/work\")";
    Context::bookmark_context => "%bookmark-context", "internal", "cx position",
        "Return what is kept of the text about the line of a position, to find the line by again: the line before, the line and the one after, a line each.",
        "(%bookmark-context cx 0)";
    Context::bookmark_line => "%bookmark-line", "internal", "cx line around",
        "Return the line, counted from one, that a place kept on a line with the text about it, as %bookmark-context gives it, is on now.",
        "(%bookmark-line cx 1 \"\")";
    Context::show_bookmark => "%show-bookmark!", "internal", "cx line column around",
        "Like show-at-place!, but take the line that now agrees with the text that was about the line, as %bookmark-context gives it.",
        "(begin (open-file! cx \"/etc/hosts\") (%show-bookmark! cx 2 0 \"\"))";
    Context::search_with_prompt => "%prompt-search-symbols!", "internal", "cx",
        "Have the prompt the same command asks for list, after its own candidates, the symbols of the project that a language server of the buffer finds for what is typed. Each reads as its name, two spaces and its path, line and column.",
        "(%prompt-search-symbols! cx)";
    Context::open_file => "open-file!", "files", "cx path",
        "Show the file at an absolute path in the window, after the command's edits and its other requests. If a command asks twice, the last one counts.",
        "(open-file! cx \"/etc/hosts\")";
    Context::open_file_beside => "open-file-beside!", "files", "cx path",
        "As open-file!, for a command run in a panel or a popup: the file is shown in a window of code, one that shows it already before others, and the keyboard stays in the panel. show-at-line! applies to it. Elsewhere it is open-file!.",
        "(open-file-beside! cx \"/etc/hosts\")";
    Context::show_at_line => "show-at-line!", "files", "cx line",
        "Put the cursor at the start of a line, counted from one, of what the command shows with display-buffer or opens with open-file!, once it is shown. A line past the end is the last. A command that shows and opens nothing is not moved.",
        "(begin (open-file! cx \"/etc/hosts\") (show-at-line! cx 2))";
    Context::show_at_place => "show-at-place!", "files", "cx line column",
        "Like show-at-line!, but put the cursor this many bytes into the line, or at its end if it is shorter.",
        "(begin (open-file! cx \"/etc/hosts\") (show-at-place! cx 2 4))";
    Context::buffer_directory => "buffer-directory", "files", "cx",
        "Return the directory of the buffer's file, ending with /. A buffer of no file is in its workspace's directory, or if that has none, in the folder the session's client was started in, and / without either.",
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
    Context::refresh_markdown_text => "refresh-markdown-text!", "buffers", "cx name markdown",
        "As set-markdown-text!, keeping each cursor on its line.",
        "(refresh-markdown-text! cx \"*notes*\" \"# Notes\")";
    Context::set_markdown_text => "set-markdown-text!", "buffers", "cx name markdown",
        "As set-buffer-text!, with Markdown shown formatted: its marks are left out, headings, emphasis, links and code are drawn in faces, and a block of code is set in and coloured by the grammar of the language it names. What language servers write is understood, not all of Markdown.",
        "(begin (set-markdown-text! cx \"*notes*\" \"# Title\\n\\nSome `code`.\") (display-buffer cx \"*notes*\"))";
    Context::set_diff_text => "set-diff-text!", "buffers", "cx name file old new grammar context",
        "As set-buffer-text!, with how the text new differs from the text old: a heading that names file and counts the lines that come and go, then each changed part under a heading with the lines it shows, among as many unchanged lines on either side as context says. Each line has a mark in a gutter and its number in the old text and in the new, and is in the faces of diffs. grammar names the grammar both are coloured by, such as \"rust\", or is empty for none; a name that no grammar has is an error.",
        "(begin (set-diff-text! cx \"*diff*\" \"main.rs\" \"fn a() {}\" \"fn b() {}\" \"rust\" 3) (display-buffer cx \"*diff*\"))";
    Context::set_diff_files => "set-diff-files!", "buffers", "cx name rows",
        "As set-diff-text!, for many files at once: rows is the flat list of strings that vc-git-diff returns, six for each file or commit header, which are written one after another, each file as set-diff-text! writes it, by the grammar its name has. A file that cannot be shown has a note under its heading, and one past the limits only a heading.",
        "(set-diff-files! cx \"*diff*\" (list))";
    Context::set_diff_files_at => "set-diff-files-at!", "buffers", "cx name rows file new-line",
        "As set-diff-files!, with the cursor put on the heading of the file of that number (counted from 0, not counting a commit's header), or, if new-line is more than 0, on the heading of its changed part that holds that line of the new text.",
        "(set-diff-files-at! cx \"*diff*\" (list) 0 0)";
    Context::show_markdown_at_cursor => "show-markdown-at-cursor!", "help", "cx markdown",
        "After the command ends, show Markdown formatted in a box beside the cursor, in up to half the window's lines, until the next key or until the cursor or the text changes. C-g only puts it away. Where there is more than fits, the last line ends in an ellipsis.",
        "(show-markdown-at-cursor! cx \"Press **RET** to go on.\")";
    Context::markdown_line => "markdown-line", "help", "cx markdown",
        "Return the one line of Markdown that says what it is about, formatted: the first declaration it quotes as code, or else the first line that says something. Return #f if there is none.",
        "(markdown-line cx \"## A **bold** title\")";
    Context::called_name => "called-name", "help", "cx",
        "Return the name of the function whose call is being typed at the cursor, if documentation-source! or its documentation gives a line for it in the buffer's major mode, and #f otherwise.",
        "(message! cx (or (called-name cx) \"No call here\"))";
    Context::set_linked_text => "%set-linked-text!", "internal", "cx name text links follows",
        "As set-buffer-text!, with stretches of the text to be shown as links: each a list of a start and an end, counted in bytes, in order and apart. follows has, for each link, a list of its target and the command that follows it.",
        "(%set-linked-text! cx \"*help*\" \"See undo.\" (list (list 4 8)) (list (list \"undo\" \"help-follow\")))";
    Context::follow_link => "%follow-link!", "internal", "cx",
        "Run the command of the link at the cursor after the command ends, if it is on one that set-linked-text! wrote.",
        "(%follow-link! cx)";
    Context::toggle_follow => "toggle-buffer-follow!", "buffers", "cx name",
        "After the command ends, turn follow mode of the log buffer of a name, such as a debug session's output, on or off, and say which. While it is on, every window showing the buffer goes to the end as text is added; while it is off, none moves, and the status line of the buffer says not following. A debug session's output is followed from the start.",
        "(toggle-buffer-follow! cx \"*debug app*\")";
    Context::show_previous => "show-previous-buffer!", "buffers", "cx",
        "Show what the window showed before the buffer it shows now, after the command ends. If there is nothing, nothing happens.",
        "(show-previous-buffer! cx)";
    Context::toggle_bottom_panel => "toggle-bottom-panel!", "windows", "cx names",
        "After the command ends, put the panel at the bottom away if it shows a buffer of one of these names; else show one of them there, the keyboard staying where it is: the one the panel showed when it was last closed, if among them, else the first there is. It comes at the size the panel was closed with.",
        "(toggle-bottom-panel! cx (list \"*messages*\"))";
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
    Context::window_width => "window-width", "windows", "cx window",
        "Return the columns of text a window had room for when the command began, or #f if there is no window of that number or its client has not said.",
        "(window-width cx (current-window cx))";
    Context::select_window => "select-window!", "windows", "cx window",
        "Give the keyboard to the window of a number after the command ends. If there is no such window by then, there is a message.",
        "(select-window! cx (car (window-ids cx)))";
    Context::window_first_line => "window-first-line", "windows", "cx window",
        "Return the first line a window showed when the command began, counted from zero, or #f if there is no window of that number.",
        "(window-first-line cx (current-window cx))";
    Context::select_window_beside => "select-window-beside!", "windows", "cx side",
        "Give the keyboard, after the command ends, to the window on a side of the one that has it: \"left\", \"right\", \"above\" or \"below\". With none there, nothing happens.",
        "(select-window-beside! cx \"left\")";
    Context::split_cursors => "%split-cursors", "internal", "cx",
        "Return a context for each selection, in order, in which it is the only one: for running a command written for one cursor at every cursor. %join-cursors! does what was done in them.",
        "(length (%split-cursors cx))";
    Context::join_cursors => "%join-cursors!", "internal", "cx contexts",
        "Do what was done in the contexts %split-cursors gave: every edit, as one change, with every selection, what was killed as a piece each, and of the rest what was done in the main selection's. Where two would change the same text, the first does.",
        "(%join-cursors! cx (%split-cursors cx))";
    Context::set_marker => "set-marker!", "selections", "cx name position",
        "Keep a position of the buffer by a name, given in the text as it is after the command's edits. It moves as the text before it changes, until the buffer is closed or the name is given another. A buffer keeps at most 1024.",
        "(set-marker! cx \"here\" 0)";
    Context::git_branch => "git-branch", "git", "cx",
        "Return the branch checked out where the buffer's file is, or the start of the commit's name where none is, or #f if the file is in no repository or Git is not asked about it.",
        "(message! cx (or (git-branch cx) \"no repository\"))";
    Context::git_file_state => "git-file-state", "git", "cx",
        "Return how the buffer's file stands in its repository: \"committed\", \"added\" for one to be committed, \"untracked\" or \"ignored\", or #f as git-branch does.",
        "(message! cx (or (git-file-state cx) \"unknown\"))";
    Context::git_changes => "git-changes", "git", "cx",
        "Return how the buffer's text, as the command began, differs from its file in the last commit, in the order of its lines (in a status line segment, as last found, which may be of the text a moment before): each change a list of its kind (\"added\", \"changed\", \"removed\" for lines gone from before a line, or \"removed-after\" for lines gone from the end), the line it is marked on, counted from zero, how many lines it has now and had then, the positions its lines start and end at, and the text it had. The list is empty where there are no changes or none are counted, as for a file Git does not track.",
        "(message! cx (number->string (length (git-changes cx))))";
    Context::git_change_texts => "git-change-texts", "git", "cx change",
        "Return two texts for one change of git-changes, by its place in that list counted from zero: the file as the last commit has it, and that text with this change alone made to it.",
        "(unless (null? (git-changes cx)) (git-change-texts cx 0))";
    Context::marker_position => "marker-position", "selections", "cx name",
        "Return the position kept in the buffer by a name, as it was when the command began, or #f.",
        "(marker-position cx \"here\")";
    Context::resize_window => "resize-window!", "windows", "cx side amount",
        "Make the window larger after the command ends, or smaller if the amount is negative, at the cost of the part beside it: \"below\" counts lines of height, and \"right\" percent of the width the two share. Each part keeps some room. In a floating popup \"right\" counts percent of the width of the whole room, of which it keeps a fifth at least.",
        "(begin (split-window! cx \"below\") (resize-window! cx \"below\" 3))";
    Context::set_window_width => "set-window-width!", "windows", "cx columns",
        "After the command ends, move the division beside the window so that it shows that many columns of text. Each part keeps some room, side by side a twentieth of it at least. The client has to say how wide windows are, which the window on screen does.",
        "(begin (split-window! cx \"right\") (set-window-width! cx 40))";
    Context::maximize_window => "maximize-window!", "windows", "cx side",
        "After the command ends, give the window all the room it can have at the cost of every part beside it: \"below\" in height, \"right\" in width, or \"both\". Each other window keeps some room, and a floating popup takes the whole width.",
        "(begin (split-window! cx \"below\") (maximize-window! cx \"below\"))";
    Context::minimize_window => "minimize-window!", "windows", "cx side",
        "After the command ends, leave the window the least room, giving the rest to the part beside it: \"below\" in height, \"right\" in width, or \"both\". A floating popup is left a fifth of the width at least.",
        "(begin (split-window! cx \"below\") (minimize-window! cx \"below\"))";
    Context::balance_windows => "balance-windows!", "windows", "cx",
        "After the command ends, give every window the share of room its split was made with: a half, unless a display rule said otherwise. Panels and popups keep their size.",
        "(balance-windows! cx)";
    Context::refresh_text => "refresh-buffer-text!", "buffers", "cx name text",
        "As set-buffer-text!, keeping each cursor on its line.",
        "(refresh-buffer-text! cx \"*list*\" \"one\\ntwo\")";
    Context::refresh_text_at => "refresh-buffer-text-at!", "buffers", "cx name text line",
        "As set-buffer-text!, putting every cursor in the buffer at the start of a line, counted from zero, or of the last one if there are fewer.",
        "(refresh-buffer-text-at! cx \"*list*\" \"one\\ntwo\" 1)";
    Context::refresh_text_faced_at => "refresh-buffer-text-faced-at!", "buffers", "cx name text line specs",
        "As refresh-buffer-text-at!, with faces put over lines of the text: specs is a list of strings, a line number (from zero) and then its faces written as \"start end face\" triples, joined by spaces, with bytes counted from the line's start, and the face a name a theme has. Later faces are over earlier ones.",
        "(refresh-buffer-text-faced-at! cx \"*list*\" \"one\\ntwo\" 1 (list \"0\" \"0 3 keyword\"))";
    Context::inhibit_read_only => "inhibit-read-only!", "buffers", "cx",
        "Let this command's edits change a buffer the user cannot type in, such as a directory listing. *messages* and prompts excepted.",
        "(inhibit-read-only! cx)";
    Context::watch => "watch-directories!", "files", "cx name paths",
        "Watch the directories at these full paths for the buffer of a name, in place of those it watched; none stops watching. When a file is added to one, removed from it or renamed, directory-changed-hook runs while a window shows the buffer, or when one next does, and hook-data gives the buffer's name and the directory. Changes to what is in a file are not told. The buffer must be there once the command's text has been set.",
        "(begin (set-buffer-text! cx \"*list*\" \"\") (watch-directories! cx \"*list*\" (list \"/\")))";
    Context::select_tab => "select-tab!", "tabs", "cx by",
        "After the command ends, show the buffer of the tab this many to the right of the one the window shows, or to the left if negative, going round at the ends of its tab line.",
        "(select-tab! cx 1)";
    Context::move_tab => "move-tab!", "tabs", "cx by",
        "After the command ends, move the tab the window shows this many places to the right, or to the left if negative, as far as the ends.",
        "(move-tab! cx -1)";
    Context::close_tab => "close-tab!", "tabs", "cx",
        "After the command ends, take the tab the window shows off its tab line and show the one to its right, or else to its left. The buffer stays open. The only tab stays, and there is a message.",
        "(close-tab! cx)";
    Context::tab_to_other_window => "move-tab-to-other-window!", "tabs", "cx",
        "After the command ends, move the tab the window shows to the next window, which shows it and gets the keyboard. Panels and popups are not among those. The only tab stays, and there is a message, as there is if there is no other window.",
        "(move-tab-to-other-window! cx)";
    Context::keep_tab => "keep-tab!", "tabs", "cx",
        "After the command ends, make the tab the window shows one that stays, if it is a preview.",
        "(keep-tab! cx)";
    Context::preview_tab => "preview-tab!", "tabs", "cx",
        "Give a preview tab to the file this command opens with open-file!: one that the next preview in the window takes the place of, unless it has been typed in, kept or opened some other way first. The buffer stays open. A file that has a tab there already keeps it.",
        "(preview-tab! cx)";
    Context::diagnostics => "diagnostics", "languages", "cx",
        "Return what language servers say is wrong in this buffer, in the order of its text: each a list of where it starts, where it ends, how bad it is (\"error\", \"warning\", \"information\" or \"hint\"), the message, what found it and its code, the last two empty where not said.",
        "(unless (null? (diagnostics cx)) (message! cx (list-ref (car (diagnostics cx)) 3)))";
    Context::code_lenses => "code-lenses", "languages", "cx",
        "Return what language servers offer beside the lines of this buffer, such as running a test, in the order of its text: each a list of its line, counted from zero, what it reads, and the number run-code-lens! knows it by.",
        "(message! cx (number->string (length (code-lenses cx))))";
    Context::ask_waiting_question => "ask-language-server-question!", "languages", "cx",
        "After the command ends, have the command answer-language-server run with the latest question of a language server that is yet to be answered, or say that none is asking.",
        "(ask-language-server-question! cx)";
    Context::answer_language_server => "answer-language-server!", "languages", "cx number title",
        "After the command ends, tell the language server that asked the question of this number which of what it offered was chosen: nothing, if it offered no such title. The command answer-language-server is given the number.",
        "(unless (null? (command-data cx)) (answer-language-server! cx (string->number (car (command-data cx))) \"Reload\"))";
    Context::run_code_lens => "run-code-lens!", "languages", "cx number",
        "After the command ends, have the language server carry out what the code lens of this number offers: see code-lenses. A message says why if it cannot.",
        "(unless (null? (code-lenses cx)) (run-code-lens! cx (list-ref (car (code-lenses cx)) 2)))";
    Context::rename_symbol => "rename-symbol!", "languages", "cx name",
        "After the command ends, have the language server give what is at the cursor this name, in every file it finds it. The changes are made all together or not at all, and files are left unsaved. A message says what was done, or why nothing was.",
        "(when (language-server-buffer? cx) (rename-symbol! cx \"total\"))";
    Context::format_with_server => "format-with-server!", "languages", "cx",
        "After the command ends, have the language server lay out the buffer, or what is selected, with the indentation the setting indent-unit says. Nothing is changed if the text has changed meanwhile.",
        "(when (language-server-buffer? cx) (format-with-server! cx))";
    Context::run_code_action => "run-code-action!", "languages", "cx number",
        "After the command ends, have the language server do what it offered under this number, in answer to the question \"code-actions\": make its changes, all together or not at all, and run its command. A message says what was done, or why it was not.",
        "(when (pair? (command-data cx))\n  (run-code-action! cx (string->number (cadr (command-data cx)))))";
    Context::show_signature => "show-signature!", "languages", "cx",
        "After the command ends, ask the language server for the signature of the function being called at the cursor, and show it until the cursor leaves the call. A message says if no server serves the buffer or none is known there.",
        "(when (language-server-buffer? cx) (show-signature! cx))";
    Context::start_process => "start-process!", "processes", "cx buffer command directory then follow",
        "After the command ends, run a program, given as a list of its name and arguments, in a directory given by its whole path. What it prints goes to the end of the buffer of this name, which only Vyne writes in, after any text set in this command; colours are kept. A program still writing into the buffer is ended first. The program reads nothing, and runs with all it starts in a group of its own. When it has ended, the command named, if the name is not empty, is run in this session once nothing else is going on there, and command-data gives it \"ended\", the buffer's name, then \"exited\" and the code, \"signalled\" and the signal's number, or \"failed\" and why. With follow true it is also run as output comes, given \"output\" and the buffer's name; read what is new with buffer-substring-of. A buffer keeps the last four megabytes or so.",
        "(begin\n  (start-process! cx \"*files*\" (list \"ls\") \"/\" \"\" #f)\n  (display-buffer cx \"*files*\"))";
    Context::start_terminal => "start-terminal!", "processes", "cx buffer command directory then",
        "After the command ends, run a program on a terminal in the buffer of this name, which only Vyne writes in: its screen is shown in place of text, keys typed there go to it, and it may be a shell or a full-screen program. The command is a list of the program's name and arguments, the directory a whole path. When it has ended, the command named, if the name is not empty, is run as for start-process!. The escape key C-] makes the next key an editor key.",
        "(begin\n  (start-terminal! cx \"*terminal*\" (list \"/bin/sh\") \"/\" \"\")\n  (display-buffer cx \"*terminal*\"))";
    Context::start_process_with_input => "start-process-with-input!", "processes", "cx buffer command directory then follow",
        "As start-process!, but the program reads what send-to-process! gives it, until end-process-input! says there is no more. One that reads its input to the end waits until then.",
        "(begin\n  (start-process-with-input! cx \"*sorted*\" (list \"sort\") \"/\" \"\" #f)\n  (send-to-process! cx \"*sorted*\" \"b\\na\\n\" #f)\n  (end-process-input! cx \"*sorted*\"))";
    Context::send_to_process => "send-to-process!", "processes", "cx buffer text echo",
        "After the command ends and any program it starts has been, give the program writing into the buffer of this name this text to read. With echo true the text is added to the buffer too; in a terminal, which shows what the program makes of it, echo true has the text typed as keys instead of pasted. A message says if none is running there, or if it was not started to read input.",
        "(send-to-process! cx \"*compilation*\" \"yes\\n\" #t)";
    Context::end_process_input => "end-process-input!", "processes", "cx buffer",
        "After the command ends, tell the program writing into the buffer of this name that there is nothing more for it to read.",
        "(end-process-input! cx \"*compilation*\")";
    Context::signal_process => "signal-process!", "processes", "cx buffer signal",
        "After the command ends, send a signal to the program writing into the buffer of this name and to all it started: \"INT\", \"TERM\", \"KILL\", \"HUP\", \"QUIT\", \"STOP\", \"CONT\", \"USR1\" or \"USR2\". A message says if none is running there.",
        "(signal-process! cx \"*compilation*\" \"INT\")";
    Context::terminal_prompt => "terminal-jump-prompt!", "processes", "cx buffer forward",
        "After the command ends, scroll the terminal in the buffer of this name to the shell prompt before the one at the top of its view, or after it with forward true (to the live screen past the last). Prompts are the places the shell told the terminal of with OSC 133 `A`. A message says if the buffer is not a terminal.",
        "(terminal-jump-prompt! cx \"*terminal*\" #f)";
    Context::kill_process => "kill-process!", "processes", "cx buffer",
        "After the command ends, end the program writing into the buffer of this name and all it started: they are asked to end, and after a second made to. A message says if none is running there.",
        "(kill-process! cx \"*compilation*\")";
    Context::debug_launch => "%debug-launch!", "internal", "cx name adapter command project request arguments",
        "After the command ends, run a debug adapter's command in the project's directory, talk to it on its standard input and output, and send it request, \"launch\" or \"attach\", with these arguments in JSON. Return the new session's number. Use debug-start!, which finds the adapter by name.",
        "(lambda (cx) (%debug-launch! cx \"app\" \"lldb\" (list \"lldb-dap\") \"/tmp\" \"launch\" \"{}\"))";
    Context::debug_connect => "%debug-connect!", "internal", "cx name adapter host port project request arguments",
        "As %debug-launch!, but connect to an adapter already listening on a host and port over TCP.",
        "(lambda (cx) (%debug-connect! cx \"app\" \"dart\" \"127.0.0.1\" 4711 \"/tmp\" \"attach\" \"{}\"))";
    Context::debug_request => "debug-request!", "debugging", "cx id command arguments then",
        "After the command ends, send the debug session of a number a request: any command the adapter knows, its own custom ones too, with its arguments as JSON text (\"\" for none). Return the request's number. When the answer comes, the command named, if not empty, is run in this session once it is free, and command-data gives it the session's number, the command, \"true\" or \"false\" for success, the answer's body as JSON, or why it failed, and the request's number.",
        "(lambda (cx) (debug-request! cx (debug-focused cx \"/tmp\") \"threads\" \"\" \"\"))";
    Context::debug_stop => "debug-stop!", "debugging", "cx id",
        "After the command ends, end the debug session of a number: the adapter is asked to disconnect and end what it debugs, and after a second made to.",
        "(lambda (cx) (debug-stop! cx 1))";
    Context::debug_focus => "debug-focus!", "debugging", "cx id",
        "After the command ends, make the debug session of a number the one its project has in focus, which commands act on, and have its events told to this session.",
        "(lambda (cx) (debug-focus! cx 1))";
    Context::debug_sessions => "debug-sessions", "debugging", "cx",
        "Return the debug sessions as the command began, oldest first, each a list: its number, name, adapter, project, state (\"starting\", \"running\" or \"stopped\"), the thread it stopped in or #f, why it stopped, and the buffer its output goes to.",
        "(debug-sessions cx)";
    Context::debug_focused => "debug-focused", "debugging", "cx project",
        "Return the number of the debug session in focus in the project of this root, or #f if it has none.",
        "(debug-focused cx \"/tmp\")";
    Context::debug_breakpoints => "debug-breakpoints", "debugging", "cx",
        "Return the breakpoints as the command began, by file and line, each a list: the file's path, the line counted from one, the condition, the hit condition and the log message, each \"\" if not given. Their lines follow edits.",
        "(debug-breakpoints cx)";
    Context::debug_set_breakpoints => "debug-set-breakpoints!", "debugging", "cx path breakpoints",
        "After the command ends, make these the breakpoints of the file at this full path, and send them to the debug sessions of its project. Each is a list of its line counted from one and, if wanted, a condition, a hit condition and a log message. An empty list takes them all away.",
        "(lambda (cx) (debug-set-breakpoints! cx \"/tmp/main.rs\" (list (list 3) (list 9 \"x > 2\"))))";
    Context::debug_set_exceptions => "debug-set-exception-filters!", "debugging", "cx project filters",
        "After the command ends, stop at the exceptions of these filters, named as the adapter names them (such as \"raised\" or \"uncaught\"), in the debug sessions of the project of this root, now and when they start.",
        "(lambda (cx) (debug-set-exception-filters! cx \"/tmp\" (list \"uncaught\")))";
    Context::debug_exceptions => "debug-exception-filters", "debugging", "cx project",
        "Return the exception filters set for the project of this root.",
        "(debug-exception-filters cx \"/tmp\")";
    crate::context::loose_json => "%loose-json", "internal", "path",
        "Return the text of the file at a path with comments and commas before a closing bracket taken out, as VS Code's launch.json allows them, or #f if it cannot be read.",
        "(%loose-json \"/nowhere/launch.json\")";
    Context::process_running => "process-running?", "processes", "cx buffer",
        "Return whether a program started into the buffer of this name is still running, as the command began.",
        "(process-running? cx \"*compilation*\")";
    crate::monitor::process_sample => "process-sample", "processes",
        "",
        "Read the processes Vyne has started, and what each started, once, from the system: only a process monitor that is open should call it. Returns a list of rows, each a list of texts: the number, the name (indented under what started it), CPU use in percent of one core (as a number, or n/a), memory in MiB, GPU (n/a: see process-gpu-note), the kind, what started it, what it is for, yes or no for whether it may be stopped, and what is lost if it is stopped or why not. An error says why the figures could not be read.",
        "(map (lambda (row) (car (cdr row))) (process-sample))";
    crate::monitor::process_totals => "process-totals", "processes",
        "",
        "Return the sums of the latest process-sample as numbers: CPU use in tenths of a percent of one core, memory in KiB, the number of cores, and the number of processes.",
        "(car (process-totals))";
    crate::monitor::process_stop_warning => "process-stop-warning", "processes", "pid",
        "Return what stopping the process of this number would take away from the interface, empty if nothing, or an error saying why it may not be stopped: Vyne did not start it, or it is one the interface cannot do without.",
        "(process-stop-warning 4242)";
    crate::monitor::process_stop => "process-stop!", "processes", "pid force",
        "Stop a process Vyne started: with force #f it is asked to end (and what it started, if it leads a group) and \"asked\" is returned; with force #t it is made to, \"forced\" is returned, which is refused unless it was asked at least three seconds ago and is still there. A process Vyne did not start, one that may never be stopped, and one whose number now belongs to another process are refused with an error. The caller should ask the user first: see process-stop-warning.",
        "(process-stop! 4242 #f)";
    crate::monitor::process_gpu_note => "process-gpu-note", "processes",
        "",
        "Return why per-process GPU use is not shown on this system.",
        "(process-gpu-note)";
    crate::acp::acp_define_agent => "acp-define-agent!", "agents", "name command args v2",
        "Add an ACP agent that can be started, or replace the one of this name: its program, its arguments (a list of texts) and whether protocol version 2 is asked for (#t) or only version 1 (#f). Returns the name.",
        "(acp-define-agent! \"mine\" \"my-agent\" (list \"--acp\") #t)";
    crate::acp::acp_set_v2 => "acp-set-v2!", "agents", "name v2",
        "Set whether ACP version 2 is asked for when the agent of this name is started. An agent that only speaks version 1 is served as version 1 either way.",
        "(acp-set-v2! \"Claude\" #f)";
    crate::acp::acp_agents => "acp-agents", "agents", "",
        "Return the agents that can be started, as rows of text: the name, the program, its arguments, yes or no for whether version 2 is asked for, and yes or no for whether the program is found on the PATH.",
        "(map car (acp-agents))";
    crate::acp::board_available => "board-available?", "agents", "",
        "Return whether this build has the Vyne Board: it is off by default while it is reviewed, and the Board's commands, keys and start screen entries are not made without it.",
        "(board-available?)";
    crate::acp::program_on_path => "program-on-path?", "agents", "program",
        "Return whether a program of this name is found on the PATH Vyne runs with.",
        "(program-on-path? \"claude\")";
    crate::acp::acp_start => "acp-start!", "agents", "name folder",
        "Start the agent of this name with the whole path of a folder as its project, and open a session in it. It waits for the agent, so call it from a task. Returns the session's number, or an error that says why the agent did not start, including the versions asked and offered when they do not meet.",
        "(acp-start! \"Claude\" \"/home/ada/work\")";
    crate::local_history::local_history_record => "local-history-record!", "files", "path text limit max-size at",
        "Keep text as the newest snapshot of the file at a whole path in local history, in the state directory, apart from Git. Nothing is kept for a file on another machine, for text the newest snapshot already is, or for text longer than max-size bytes; the oldest snapshots beyond limit are dropped. at is the time in milliseconds since 1970, or 0 for now. Return whether a snapshot was kept.",
        "(local-history-record! \"/home/ada/notes.txt\" \"text\" 50 1048576 0)";
    crate::local_history::local_history_list => "local-history-list", "files", "path",
        "Return the snapshots of the file at a whole path, newest first, each as its stamp (the time it was taken, in milliseconds since 1970, as text), its size in bytes and its time as UTC text.",
        "(map car (local-history-list \"/home/ada/notes.txt\"))";
    crate::local_history::local_history_read => "local-history-read", "files", "path stamp",
        "Return the text of the snapshot of the file at a whole path that has a stamp, as local-history-list gives it, or an error if there is none.",
        "(map (lambda (one) (local-history-read \"/home/ada/notes.txt\" (car one))) (local-history-list \"/home/ada/notes.txt\"))";
    crate::local_history::local_history_recent => "local-history-recent", "files", "",
        "Return the files that have snapshots, the one saved last first, each as its whole path, the stamp, size and time of its newest snapshot, and how many snapshots it has.",
        "(map car (local-history-recent))";
    crate::remote_hosts::remote_target => "remote-target", "files", "text",
        "Return the remote name that a place typed stands for: ssh:user@host, with :port or :path after it (a port given nowhere is the one remembered for that user and host); remote:NAME, a host kept, with :path after it if wanted; or /ssh:user@host as a file prompt makes it, with no path yet. Each is the home there unless a path is given. Return #f for any other text, which is a name already; an error if it names no machine or a host not kept. Nothing is connected.",
        "(remote-target \"ssh:root@192.0.2.7:2222\")";
    crate::remote_hosts::remote_machine => "remote-machine", "files", "place",
        "Return the machine a place is on, when it is another reached over ssh or tailscale ssh, as a list of its home there (/ssh:user@host#port:) and what its workspace is called: the name of the host kept for it, else user@host. Return #f for a place on this machine or of GitHub or GitLab. Nothing is connected.",
        "(remote-machine \"/ssh:root@192.0.2.7#2222:/srv/app/\")";
    crate::remote_hosts::remote_saved_hosts => "remote-saved-hosts", "files", "",
        "Return the hosts kept, in the order they were added, each as a list of its key (its name, or for a key file remembered from a quick ssh: its place, /ssh:user@host#port:), name (\"\" for one remembered), transport (ssh or tailscale), user, host, port and key file, \"\" for those not set. They are kept in remote-hosts.json in the state directory, which holds no password or passphrase.",
        "(map cadr (remote-saved-hosts))";
    crate::remote_hosts::remote_host_save => "remote-host-save!", "files", "key name transport user host port key-file",
        "Keep a host for remote:NAME in the place of the one kept under key (\"\" adds one), and return its key. transport is ssh or tailscale (tailscale ssh, which logs in as the tailnet allows and is given no key file); user, port and key-file may be \"\". An error says why it is refused: a name already used or not of letters, digits, . _ and -, a host or user a command line could take for an option, a port that is not one, or no file at the key file's path. Nothing is connected.",
        "(remote-host-save! \"\" \"web\" \"ssh\" \"deploy\" \"192.0.2.10\" \"22\" \"\")";
    crate::remote_hosts::remote_host_remove => "remote-host-remove!", "files", "key",
        "Forget the host kept under key, as remote-saved-hosts gives it. Return #t, or #f if there was none.",
        "(remote-host-remove! \"web\")";
    crate::remote_hosts::remote_key_wanted => "remote-key-wanted", "files", "",
        "Return the remote name whose ssh login was refused for want of a key file, as the editor is told to ask for one (remote-key-ask), with the folder to look for keys in (~/.ssh/ as a whole path), and forget it; #f if none was.",
        "(remote-key-wanted)";
    crate::remote_hosts::remote_key_remember => "remote-key-remember!", "files", "name key-file",
        "Keep the key file at a path (~/ is the home directory) for the machine of a remote name, in the hosts kept that reach it or as one with no name, so that ssh is given it with -i from then on. Return its whole path, or an error if no file is there. Only the path is kept, never the key or its passphrase.",
        "(with-handler (lambda (failure) (to-string failure)) (remote-key-remember! \"/ssh:me@192.0.2.7:\" \"~/.ssh/id_ed25519\"))";
    crate::acp::remote_hosts => "remote-hosts", "agents", "",
        "Return the machines an agent can run on, as rows of the host as agent-terminal-launch-on! takes it, a name and what it is: the hosts of ~/.ssh/config, then the tailnet's machines when the tailscale program is there (tailscale: for those with Tailscale SSH on, else ssh: to their MagicDNS name). It runs tailscale status, so call it from a task.",
        "(map car (remote-hosts))";
    crate::acp::remote_check => "remote-check!", "agents", "host program",
        "Check that a program is installed on the host, as its login shell finds it. Returns nothing, or an error that says it is not, or why the host could not be reached. It connects, so call it from a task.",
        "(remote-check! \"ssh:devbox\" \"claude\")";
    crate::acp::remote_prepare => "remote-prepare!", "agents", "host project folder clone carry branch",
        "Ready the folder on the host that an agent works in, for the project at the whole path here: with clone #t, a folder that is not there is cloned from the project's origin (or sent whole when it has none); a branch other than \"\" makes a new worktree beside the folder; carry #t brings the uncommitted work over, as uncommitted changes, to a new clone or worktree only. Commits the host has already are not sent again. Returns the folder the agent works in, the folder named with ~ made whole, and the new worktree's folder and branch (\"\" when none). It connects, so call it from a task.",
        "(remote-prepare! \"ssh:devbox\" \"/home/ada/work\" \"~/work\" #t #f \"\")";
    crate::acp::folder_list => "folder-list", "agents", "host folder",
        "Return a folder made whole (~ and .. resolved) and then the folders in it, by name and sorted, hidden ones left out: on this machine when host is \"\", else on that host (as agent-terminal-launch-on! takes it). It reads the disk or connects, so call it from a task.",
        "(folder-list \"\" \"~\")";
    crate::acp::acp_revision => "acp-revision", "agents", "session",
        "Return how many times the state of this agent session has changed, to see whether to draw it again.",
        "(acp-revision 1)";
    crate::acp::acp_snapshot => "acp-snapshot", "agents", "session",
        "Return all that the panel of an agent session shows as rows of text whose first cell says what the row is: meta, msg, tool, change, note, plan, ask, hunk, config, choice or auth. See agent.scm for the cells of each.",
        "(length (acp-snapshot 1))";
    crate::acp::acp_sessions => "acp-sessions", "agents", "",
        "Return the agent sessions as rows of text: the number, the agent, the protocol version, the state (starting, idle, running, needs-you or ended), the folder, how many files it changed, the question it waits on, why it ended, how many seconds ago it was started, and the host it runs on (\"\" for this machine).",
        "(length (acp-sessions))";
    crate::acp::acp_prompt => "acp-prompt!", "agents", "session text attachments",
        "Send the agent a prompt. Attachments are lists of a file's path and its text. Returns at once; the answer arrives in the session's state.",
        "(acp-prompt! 1 \"Fix the failing test\" (list))";
    crate::acp::acp_cancel => "acp-cancel!", "agents", "session",
        "Ask the agent to stop what it is doing this turn. The session stays.",
        "(acp-cancel! 1)";
    crate::acp::acp_cancel_tool => "acp-cancel-tool!", "agents", "session tool",
        "Ask the agent to cancel one tool call (version 2 only; an error says so on version 1).",
        "(acp-cancel-tool! 1 \"call-1\")";
    crate::acp::acp_stop => "acp-stop!", "agents", "session",
        "End an agent session and its process. What it was doing is lost, so ask the user first.",
        "(acp-stop! 1)";
    crate::acp::acp_answer => "acp-answer!", "agents", "session ask answer",
        "Answer a question the agent put: answer is \"once\", \"always\" (for a command, until the session ends) or \"deny\". Nothing is done to a file or run until it is allowed.",
        "(acp-answer! 1 3 \"once\")";
    crate::acp::acp_decide => "acp-decide!", "agents", "session ask file hunk accept",
        "Accept (#t) or reject (#f) one hunk of a proposed edit. When every hunk is decided the agent is told, and only the accepted hunks are written.",
        "(acp-decide! 1 3 0 0 #t)";
    crate::acp::acp_set_config => "acp-set-config!", "agents", "session option value",
        "Set an option of the session, such as the model or the mode, to one of its choices.",
        "(acp-set-config! 1 \"model\" \"opus\")";
    crate::acp::acp_login => "acp-login!", "agents", "session method",
        "Sign in to the agent with one of the methods it offers.",
        "(acp-login! 1 \"oauth\")";
    crate::acp::acp_logout => "acp-logout!", "agents", "session",
        "Sign out of the agent (version 2 only).",
        "(acp-logout! 1)";
    crate::acp::acp_resume => "acp-resume!", "agents", "session saved",
        "Load or resume an earlier session of the agent by its identifier, as the version of the connection does it.",
        "(acp-resume! 1 \"sess-1\")";
    crate::acp::acp_overlay => "acp-overlay!", "agents", "session buffers",
        "Give the agent the unsaved text of open files to read in place of the disk: a list of lists of a whole path and the text.",
        "(acp-overlay! 1 (list (list \"/home/ada/work/a.rs\" \"fn main() {}\")))";
    crate::acp::acp_read_file => "acp-read-file", "agents", "path",
        "Return the text of the file at the whole path, to mention it to an agent: an error if it is not text or is over 200,000 bytes.",
        "(acp-read-file \"/home/ada/work/a.rs\")";
    crate::acp::acp_take_writes => "acp-take-writes!", "agents", "session",
        "Return the edits the user accepted that are not in place yet, as rows of the write's number, the whole path and the whole new text, and forget them.",
        "(acp-take-writes! 1)";
    crate::acp::acp_wrote => "acp-wrote!", "agents", "session write why",
        "Tell the agent that an accepted write was put in place, with an empty why, or that it was not, and why.",
        "(acp-wrote! 1 4 \"\")";
    crate::acp::acp_write_to_disk => "acp-write-to-disk!", "agents", "session write",
        "Write an accepted edit to its file, for a file no buffer holds, and tell the agent. Only inside the agent's project.",
        "(acp-write-to-disk! 1 4)";
    crate::terminals::agent_terminal_launch => "agent-terminal-launch!", "agents", "title program args directory",
        "Queue a coding agent for a terminal: the program with its arguments (a list of texts), started in the folder at the whole path directory with the variable that tells `vyne mcp` the board session is of a Vyne terminal. Returns the name of the terminal's buffer; agent-terminal-take! gives what to start.",
        "(agent-terminal-launch! \"Claude Code\" \"claude\" (list) \"/home/ada/work\")";
    crate::terminals::agent_terminal_launch_on => "agent-terminal-launch-on!", "agents", "title program args directory host",
        "Queue a coding agent for a terminal that runs it on another machine: ssh -t host (or tailscale ssh) starts the program with its arguments in the folder there. A host of \"\" is this machine, as agent-terminal-launch!. Returns the name of the terminal's buffer, which names the host.",
        "(agent-terminal-launch-on! \"Claude Code\" \"claude\" (list) \"~/work\" \"ssh:devbox\")";
    crate::terminals::agent_terminal_take => "agent-terminal-take!", "agents", "",
        "Return the agent terminals that wait to be started, as rows of the buffer's name, the folder and the command, and forget them. Start each with start-terminal!.",
        "(agent-terminal-take!)";
    crate::terminals::agent_cards => "%agent-cards", "internal", "",
        "Return the board cards that agents hold, as rows of the agent's folder, its terminal's tab (empty for an agent panel) and the card's label. Empty where no board is hosted. It asks the board's engine: call it in a task.",
        "(%agent-cards)";
    crate::board::board_call => "%board-call", "internal", "tool args",
        "Call one of the user's board tools (a name starting board.) with a hash of its arguments, and return its answer as JSON text, for a task to give its command, which reads it with %board-read. It waits on the board's engine, so it is an error outside a task; with no board in this editor it is an error too.",
        "(start-task! cx \"goals\" \"board-goals-read\" (lambda () (%board-call \"board.goals\" (hash))))";
    crate::board::board_slug => "%board-slug", "internal", "title",
        "Return the name the board gives a goal of this title: its letters and digits in lower case, joined by dashes.",
        "(%board-slug \"Session restore\")";
    crate::board::board_summary => "%board-summary", "internal", "",
        "Return the mode line's count of the board's agents, as the server read it on its last beat: the masters running, the workers running and what needs you.",
        "(%board-summary)";
    crate::board::board_link_take => "%board-link-take", "internal", "",
        "Return, once, what the last vyne://board link or vyne board asked for: a list of the project and the goal, either empty, or #f.",
        "(%board-link-take)";
    crate::board::board_read => "%board-read", "internal", "text",
        "Read a board answer's JSON text as Scheme data: a hash with string keys for an object, a list for an array, and #f for null.",
        "(hash-ref (%board-read \"{\\\"goals\\\": []}\") \"goals\")";
    crate::terminals::agent_runs => "%agent-runs", "internal", "",
        "Return the board's agent runs, live ones first, as rows of the run's label, its directory and its state (starting, running, exited, lost or failed). Empty where no board is hosted. It asks the board's engine: call it in a task.",
        "(%agent-runs)";
    crate::terminals::agent_terminals => "agent-terminals", "agents", "",
        "Return the terminals started for agents as rows of the buffer's name, its state (running, exited or gone) and the host it runs on (\"\" for this machine).",
        "(agent-terminals)";
    crate::terminals::agent_terminal_ended => "agent-terminal-ended!", "agents", "tab gone",
        "Record that the agent terminal of this buffer name ended (gone is #f) or that its buffer is no longer open (gone is #t).",
        "(agent-terminal-ended! \"*Claude Code*\" #f)";
    crate::terminals::agent_terminal_wakes_take => "agent-terminal-wakes-take!", "agents", "",
        "Return the text the Board's wake-up asked to type into agent terminals, as rows of the buffer's name and the text, and forget it.",
        "(agent-terminal-wakes-take!)";
    crate::terminals::agent_terminal_jump_asked => "agent-terminal-jump-asked", "agents", "",
        "Return, once, the name of the agent terminal that a Board window asked to jump to, as a list that is empty if none was asked.",
        "(agent-terminal-jump-asked)";
    Context::agent_write => "agent-write!", "agents", "cx agent group path text command",
        "After the command ends, put text as the whole text of the open buffer of the file at the whole path, as a change of the named agent that undo takes back with the others of the same group number. Then run the command with the command-data \"agent-wrote\", the path, \"done\", \"not-open\" or \"refused\", and why. Nothing is saved.",
        "(agent-write! cx \"Claude\" 1 \"/home/ada/work/a.rs\" \"fn main() {}\" \"show-wrote\")";
    Context::format_with_server_and_save => "format-with-server-and-save!", "languages", "cx",
        "As format-with-server!, and then, once the server's changes are made, write the buffer without the hooks of saving. For formatting from file-saved-hook.",
        "(when (language-server-buffer? cx) (format-with-server-and-save! cx))";
    Context::apply_formatted => "apply-formatted!", "languages", "cx id version text save command",
        "After the command ends, make the buffer of a number hold the text, as one change that keeps selections where their lines stay, if its text is still of the version given (see buffer-version). With save true, a buffer that changed is then written, without the hooks of saving. Then run the command, if its name is not empty, with the command-data \"formatted\" and \"done\", \"unchanged\", \"stale\" or \"refused\".",
        "(apply-formatted! cx (buffer-id cx \"*scratch*\") (buffer-version cx (buffer-id cx \"*scratch*\")) \"text\\n\" #f \"\")";
    Context::linted => "set-linter-diagnostics!", "languages", "cx id version source findings",
        "After the command ends, put what a linter of the name source found in the buffer of a number in place of what it found before, if the text is still of the version given. Each finding is a list of strings: the line and the column in characters, both from one, the severity (\"error\", \"warning\", \"information\" or \"hint\"), the message and the code. They are diagnostics like a language server's.",
        "(set-linter-diagnostics! cx (buffer-id cx \"*scratch*\") (buffer-version cx (buffer-id cx \"*scratch*\")) \"mine\" (list (list \"1\" \"1\" \"warning\" \"unused\" \"\")))";
    Context::all_diagnostics => "ask-all-diagnostics!", "languages", "cx command",
        "After the command ends, run the command with the command-data \"diagnostics\" and then, for each thing said to be wrong, in the open buffers and in files a language server reports that are not open, six strings: its file or else buffer name, the line from one, the bytes into the line, the severity, the message and what found it.",
        "(ask-all-diagnostics! cx \"show-diagnostics\")";
    Context::agent_undo => "agent-undo!", "agents", "cx agent group command",
        "After the command ends, undo what agent-write! of the named agent did with the group number, in every buffer, or in none if a later change is in the way in one of them or it is read-only. Then run the command with the command-data \"agent-undone\" and either \"done\" and how many buffers changed, or \"blocked\" and the name of the buffer in the way.",
        "(agent-undo! cx \"Claude\" 1 \"show-undone\")";
    crate::acp::acp_take_changed => "acp-take-changed!", "agents", "session",
        "The paths of the files an ACP v2 agent says it has changed itself since the last call: those of its completed tool calls. Vyne writes none of them.",
        "(acp-take-changed! 1)";
    Context::tell_servers_of_files => "tell-servers-of-files!", "languages", "cx changes",
        "After the command ends, have the buffers of what was renamed visit it where it now is, and tell the language servers that files were made, renamed or deleted, those under a server's root that asks to hear of it. Each change is a list of the path that was, empty for a new file, and the path that is, empty for a deleted one, as take-file-changes returns them.",
        "(tell-servers-of-files! cx (take-file-changes))";
    Context::ask_servers_before_files => "ask-servers-before-files!", "languages", "cx changes command data",
        "After the command ends, ask each language server that asks to be asked, in turn and for each kind of change, what it would change before files are renamed, deleted or made, such as the lines that import them, and make that. Then, or at once where none does, and in two seconds at most where one does not answer, run the command. Its command-data is \"asked\", what to say of the server's changes, which is empty or a clause beginning with a semicolon, and then data. Changes are as for tell-servers-of-files!, and nothing is done to any file by this.",
        "(ask-servers-before-files! cx (list (list \"/tmp/a.rs\" \"/tmp/b.rs\")) \"beginning-of-buffer\" (list))";
    Context::project_search => "project-search!", "searching", "cx id root text options command",
        "After the command ends, search the files of the project at the whole path root for text on threads of their own, and run the command with what they find as they find it. id is a number you choose for the search, which a later search of the same number replaces, stopping it. The options are strings: \"regex\" or \"literal\" (the default), \"ignore-case\", \"match-case\" or \"smart-case\" (the default: capitals count if the text has one), \"context\" to give each match the lines that open the functions, types and blocks around it, \"around=N\" to add the N lines either side of it (up to 20), and \"include=PATTERN\" and \"exclude=PATTERN\", patterns written as in a .gitignore, of the files to search and to leave out. Files that .gitignore files and .git/info/exclude leave out, files over 4 MiB, and files that are not text are not searched; open buffers with unsaved changes are searched as they are. Lines are matched one at a time. The command's command-data is \"hits\", the number, how many matches came before, and then six strings for each: the file's path from the root, its line counted from one, the bytes into the line that the match starts and ends at, the line, and the context, which is lines of a number counted from one, a tab and the line, joined by line breaks. It is later \"done\", the number, how many files were searched, \"true\" if there were more matches than are kept, and why the search failed, which is empty if it did not. A search that is stopped says no more. A match is known by how many came before it, counting from zero.",
        "(project-search! cx 1 \"/home/ada/work\" \"TODO\" (list \"context\" \"exclude=*.md\") \"show-matches\")";
    Context::project_lines_apply => "project-lines-apply!", "searching", "cx id changes command",
        "After the command ends, change lines of the files of a project search as the list of strings changes say, four for each: the file's whole path, the line counted from one, the line as the search found it and the text it is to have, which has no line break. It is done as project-replace-apply! does it, to the buffers' own text, with a line that has changed since left alone and reported, in one step that project-replace-undo! undoes. It is how the lines of a results buffer that were edited by hand are made in the files. The command's command-data is as project-replace-apply! gives it.",
        "(project-lines-apply! cx 1 (list \"/home/ada/work/a.txt\" \"3\" \"old\" \"new\") \"show-applied\")";
    Context::project_reserve => "project-reserve!", "searching", "cx id",
        "After the command ends, keep a project search's number for lines you list yourself, such as the places a language server gives, so that project-lines-apply! and project-replace-undo! work on it. Nothing is searched, and project-replace-plan! says it cannot be planned. project-search-end! lets it go.",
        "(project-reserve! cx 1)";
    Context::project_search_end => "project-search-end!", "searching", "cx id",
        "After the command ends, stop the project search of a number, if it is running, and forget what it found and any replacement planned. Nothing that was replaced is undone.",
        "(project-search-end! cx 1)";
    Context::project_replace_plan => "project-replace-plan!", "searching", "cx id matches template command",
        "After the command ends, work out what replacing in some of the matches of a project search would do, without changing anything, and run the command with it. matches are the numbers of those to replace, counted from zero as the search tells them, or none for all. In a regular expression search the template may use $1 and ${name} for the groups of what matched, and $$ for a $; otherwise it is the text as it is. The command's command-data is \"plan\", the number, how many lines would change, and then four strings for each: the file's whole path, its line counted from one, the line and what it would become. A line with several matches is changed once, with all that were chosen. A line whose replacement is no different, or that was too long to keep, is left out. A plan replaces the one before it.",
        "(project-replace-plan! cx 1 (list) \"fixed\" \"show-plan\")";
    Context::project_replace_apply => "project-replace-apply!", "searching", "cx id command",
        "After the command ends, make the replacement planned for a project search, and run the command. Each file is changed in its buffer, which is opened if it is not, and left unsaved. A line whose buffer no longer holds the line the search found, unsaved changes included, is left as it is, as is one in a read-only buffer or a file that cannot be read. The changes to a buffer are one transaction, and those of every file of the search are undone together by project-replace-undo!. The command's command-data is \"applied\", the number, how many lines were changed and in how many buffers, and then three strings for each line that was left: the file's whole path, its line counted from one and why.",
        "(project-replace-apply! cx 1 \"show-applied\")";
    Context::project_replace_discard => "project-replace-discard!", "searching", "cx id",
        "After the command ends, drop the replacement planned for a project search without making it.",
        "(project-replace-discard! cx 1)";
    Context::project_replace_undo => "project-replace-undo!", "searching", "cx id command",
        "After the command ends, undo every change the replacements of a project search made, in all the buffers, as one step, and run the command. If any of those buffers has been changed since, nothing is undone. The command's command-data is \"undone\", the number and how many buffers, or \"not-undone\", the number and why.",
        "(project-replace-undo! cx 1 \"show-undone\")";
    Context::ask_project_diagnostics => "ask-project-diagnostics!", "languages", "cx",
        "After the command ends, ask the language servers of this buffer for what is wrong in their whole project, not only in the open files. What they say is added to what ask-all-diagnostics! lists, and the diagnostics-changed-hook runs as it comes; a server that cannot say it is named in a message.",
        "(ask-project-diagnostics! cx)";
    Context::restart_language_servers => "restart-language-servers!", "languages", "cx",
        "After the command ends, stop the language servers of this buffer and start them again.",
        "(restart-language-servers! cx)";
    Context::language_server_buffer => "language-server-buffer?", "languages", "cx",
        "Return whether a language server serves this buffer.",
        "(if (language-server-buffer? cx) (ask-language-server! cx \"hover\" \"show-it\"))";
    Context::buffer_language_servers => "buffer-language-servers", "languages", "cx",
        "Return the names of the language servers this buffer is a document of, in the order of the names; none if no server serves it. A server that failed to start is among them.",
        "(unless (null? (buffer-language-servers cx)) (message! cx (car (buffer-language-servers cx))))";
    Context::language_server_choices => "language-server-choices", "languages", "cx",
        "Return lines saying, for each language with several servers declared by define-language-server-group!, which of them run and why, then each candidate and whether it runs. None if there is no group.",
        "(for-each (lambda (line) (message! cx line)) (language-server-choices cx))";
    Context::language_server_table => "language-servers", "languages", "cx",
        "Return a list for each declared language server: its name, its program, \"alternative\" if it is a group's candidate that is not run or else an empty string, then the major modes it serves.",
        "(for-each (lambda (row) (message! cx (car row))) (language-servers cx))";
    Context::ask_language_server => "ask-language-server!", "languages", "cx question command",
        "After the command ends, ask this buffer's language server about the cursor, and later run a command with the answer, without anything waiting. The question is \"definition\", \"declaration\", \"type-definition\", \"implementation\", \"references\", \"hover\", \"highlights\", \"prepare-rename\", \"code-actions\", \"incoming-calls\", \"outgoing-calls\", \"supertypes\", \"subtypes\", \"document-link\", \"moniker\", \"folds\", \"selections\" or \"linked-ranges\". The calls, the types and a link are places. For a moniker it is \"told\" and the name, or an empty string. For highlights it is \"ranges\" and then, for each use, the positions in the buffer where it starts and ends. Folds are \"ranges\" too, from where the first line of each part starts to where its last one does, and so are selections: what is at the cursor, then each larger part around it. Linked ranges are what is edited along with what is at the cursor, itself among them. For places the command's command-data is \"places\" and then, for each, its path, its line counted from one, the bytes into the line and what the line reads. For hover it is \"told\" and what the server says. For prepare-rename it is \"told\" and the name that would be changed. For code-actions it is \"actions\" and then, for each thing offered, its number, what it reads, its kind, which is \"fix\", \"refactor\", \"source\" or \"other\", and a note, which may be empty. The answer is dropped if the text or the cursor has changed meanwhile, and asking again drops what was asked before.",
        "(ask-language-server! cx \"definition\" \"go-to-definition\")";
    Context::workspace_names => "workspace-names", "workspaces", "cx",
        "Return the names of the workspaces, in the order of the bar.",
        "(message! cx (car (workspace-names cx)))";
    Context::workspace_name => "workspace-name", "workspaces", "cx",
        "Return the name of the workspace your windows are of.",
        "(message! cx (workspace-name cx))";
    Context::workspace_directory => "workspace-directory", "workspaces", "cx name",
        "Return the directory of the workspace of a name, where file names are asked in from a buffer of no file, or #f if it has none or there is no such workspace.",
        "(workspace-directory cx (workspace-name cx))";
    Context::workspace_buffers => "workspace-buffers", "workspaces", "cx name",
        "Return the names of the open buffers of the workspace of a name, in the order they came to it: those a window has shown there and that have not been moved out. A workspace that is not there has none.",
        "(workspace-buffers cx (workspace-name cx))";
    Context::new_workspace => "new-workspace!", "workspaces", "cx name directory",
        "After the command ends, make a workspace after yours and go to it. It begins with what the window shows. An empty name stands for the last part of the directory, or without one a number; a name that is taken gets <2> and so on. An empty directory gives it none. What the command opens is opened there.",
        "(new-workspace! cx \"notes\" \"\")";
    Context::session_kept => "session-kept?", "workspaces", "cx",
        "Return #t if the session of an earlier run is kept to be restored: Vyne started with the setting session-restore not always and the session had files, and it has not been restored, forgotten or saved over since.",
        "(session-kept? cx)";
    Context::restore_session => "session-restore!", "workspaces", "cx",
        "After the command ends, bring back the session of an earlier run that is kept: its workspaces, windows, files, cursors and tabs, those that are there still. What your window shows stays in front. With none kept there is a message.",
        "(session-restore! cx)";
    Context::forget_session => "session-forget!", "workspaces", "cx",
        "Forget the session of an earlier run that is kept, so that the start screen does not offer it. The file that keeps it is written over with the next save.",
        "(session-forget! cx)";
    Context::save_session => "session-save!", "workspaces", "cx",
        "After the command ends, write the workspaces as they are now to the file that keeps them, at once, in place of the earlier session.",
        "(session-save! cx)";
    Context::switch_workspace => "switch-workspace!", "workspaces", "cx name",
        "After the command ends, go to the workspace of a name: your windows become as it was last left, and panels stay. If there is none, there is a message. What the command shows or opens is shown there.",
        "(switch-workspace! cx \"main\")";
    Context::step_workspace => "step-workspace!", "workspaces", "cx by",
        "After the command ends, go to the workspace this many after yours in the bar, or before it if negative, going round at the ends.",
        "(step-workspace! cx 1)";
    Context::close_workspace => "close-workspace!", "workspaces", "cx",
        "After the command ends, do away with your workspace and go to a neighbour, as does anyone else who is on it. Its buffers stay open. The only workspace stays, and there is a message.",
        "(close-workspace! cx)";
    Context::rename_workspace => "rename-workspace!", "workspaces", "cx name",
        "After the command ends, give your workspace this name, with <2> and so on if it is taken. A blank name is refused with a message.",
        "(rename-workspace! cx \"scratchpad\")";
    Context::move_workspace => "move-workspace!", "workspaces", "cx by",
        "After the command ends, move your workspace this many places along the bar, left if negative, as far as the ends.",
        "(move-workspace! cx -1)";
    Context::move_buffer_to_workspace => "move-buffer-to-workspace!", "workspaces", "cx name",
        "After the command ends, move the buffer the window shows from your workspace to the one of a name, which is made if there is none. Your windows that showed it show what they showed before. The scratch buffer belongs everywhere and is not moved. A blank name is an error.",
        "(move-buffer-to-workspace! cx \"notes\")";
    Context::set_segment => "set-segment!", "status", "cx name text",
        "Make the segment of the status line of a name read this text for the command's buffer, once the command ends; an empty string takes it off the line. The text is a string, or a list of spans, each a list of a string and the name of a face, or of a string alone. It stays until set again. The segment must have been declared: see define-status-segment!.",
        "(set-segment! cx \"words\" \"3 words\")";
    Context::set_key_row => "set-key-row!", "status", "cx keys",
        "Give the command's buffer a row of keys, each a list of a key as it is typed and what it does, once the command ends. The row is drawn at the foot of the frame while a window on the buffer has the focus and the message area has nothing else to say. An empty list takes it away. A hook of status-hook may set it, as it sets segments.",
        "(set-key-row! cx (list (list \"RET\" \"open\") (list \"q\" \"leave\")))";
    Context::ui_popup => "%ui-popup!", "internal", "cx name above back",
        "Show the surface of a name at the cursor, once the command ends; an empty name takes it away.",
        "(%ui-popup! cx \"hover\" #f 0)";
    Context::ui_focused_kind => "%ui-focused-kind", "internal", "cx",
        "The kind of the element that had the keyboard in the command's buffer when it began, such as tree or button, or an empty string.",
        "(%ui-focused-kind cx)";
    Context::ui_focus => "%ui-focus!", "internal", "cx surface model",
        "Give the keyboard to the element of a surface that shows a model.",
        "(%ui-focus! cx \"panel\" \"files\")";
    Context::ui_view => "%ui-view!", "internal", "cx surface model cursor open",
        "Set the cursor and the open nodes of a model of a surface, once the command ends.",
        "(%ui-view! cx \"panel\" \"files\" \"a\" (list))";
    Context::ui_cursor => "%ui-cursor", "internal", "cx surface model",
        "The key of the row the cursor of a model of a surface was on when the command began, or an empty string.",
        "(%ui-cursor cx \"panel\" \"files\")";
    Context::ui_open => "%ui-open!", "internal", "cx name owner component state tree",
        "Open the surface of a name for an owner (a package, user or vyne), held by the buffer of that name which set-buffer-text! made in the same command, with a state and the tree of elements that the component made of it. The state is kept in Rust.",
        "(%ui-open! cx \"panel\" \"user\" \"panel\" (hash) (text \"hi\"))";
    Context::ui_failed => "%ui-failed!", "internal", "cx name why",
        "Say that rendering the surface of a name failed, for this reason: the user is told, and the third failure in a row stops the surface.",
        "(%ui-failed! cx \"panel\" \"no such key\")";
    Context::ui_update => "%ui-update!", "internal", "cx name state tree",
        "Give the open surface of a name a new state and the tree made of it, once the command ends.",
        "(%ui-update! cx \"panel\" (hash) (text \"hi\"))";
    Context::ui_close => "%ui-close!", "internal", "cx name",
        "End the surface of a name, once the command ends. Its buffer is closed by ui-close!.",
        "(%ui-close! cx \"panel\")";
    Context::ui_rows => "%ui-rows!", "internal", "cx name model rows add",
        "Fill the model of a name of the surface of a name with rows, each a list of key, parent key (empty for none), text, icon, whether it has children and a face, or with add true add them to the rows there, a row of a key already there taking its place. At most 50,000 rows at a time and a million in all.",
        "(%ui-rows! cx \"files\" \"files\" (list (list \"a\" \"\" \"a\")) #f)";
    Context::ui_remove_rows => "%ui-remove-rows!", "internal", "cx name model keys",
        "Take the rows of these keys, and the rows under them, out of the model of a name of the surface of a name.",
        "(%ui-remove-rows! cx \"files\" \"files\" (list \"a\"))";
    Context::ui_filter => "%ui-filter!", "internal", "cx name model text",
        "Show only the rows of a model with this text in a cell, in any case; empty shows all. Rust does it, so that a model of many rows is not walked in Scheme.",
        "(%ui-filter! cx \"procs\" \"procs\" \"vyne\")";
    Context::ui_sort => "%ui-sort!", "internal", "cx name model column descending",
        "Sort the rows of a table by a column, counting from zero; numbers by value, the rest by text, in Rust.",
        "(%ui-sort! cx \"procs\" \"procs\" 1 #t)";
    Context::ui_every => "%ui-every!", "internal", "cx name seconds event",
        "Give the component's handler this event every so many seconds, at least one, while a window shows the surface; zero or less ends it.",
        "(%ui-every! cx \"clock\" 1 \"tick\")";
    Context::ui_every_hidden => "%ui-every-hidden!", "internal", "cx name seconds event",
        "As %ui-every!, but also while no window shows the surface, in the first session then.",
        "(%ui-every-hidden! cx \"clock\" 1 \"tick\")";
    Context::ui_decorate => "%ui-decorate!", "internal", "cx buffer owner key kind line start end text face command",
        "Draw on a buffer's text, once the command ends: kind is gutter, end, above or range; line counts from zero (not used by range), start and end are byte offsets of a range.",
        "(%ui-decorate! cx \"a.rs\" \"user\" \"mark\" \"gutter\" 3 0 0 \"●\" \"warning\" \"\")";
    Context::ui_undecorate => "%ui-undecorate!", "internal", "cx buffer owner key",
        "Take back an owner's decorations of a buffer, those of the key, or all if it is empty.",
        "(%ui-undecorate! cx \"a.rs\" \"user\" \"\")";
    Context::ui_segment_action => "%ui-segment-action!", "internal", "cx name owner label",
        "Say a status item can be clicked, under this name for a reader who cannot see it; an empty label says it cannot.",
        "(%ui-segment-action! cx \"clock\" \"user\" \"Clock\")";
    Context::ui_forget_owner => "%ui-forget-owner!", "internal", "cx owner",
        "Take back the decorations and clickable items of an owner.",
        "(%ui-forget-owner! cx \"git\")";
    Context::set_read_only => "set-buffer-read-only!", "buffers", "cx on",
        "Stop the user typing in the command's buffer, or let them, after the command ends and before any text it sets with set-buffer-text!. *messages* and prompts cannot be changed so.",
        "(set-buffer-read-only! cx #f)";
    Context::quit_window => "quit-window!", "windows", "cx",
        "Put away what the window shows after the command ends. A window that a display rule made for the buffer is closed, and the keyboard goes back to where it was; any other shows what it showed before.",
        "(quit-window! cx)";
    Context::popup_window => "popup-window!", "windows", "cx",
        "After the command ends, make the window a floating popup, taking it out of its place: a panel or an ordinary window, with what it shows and where it is in it. A popup at an edge is made to float. The only window that is not a panel leaves a window beside it showing what it showed before, as previous-buffer would; with nothing before, it stays, with a message. A client that cannot draw a floating popup has it at the bottom.",
        "(popup-window! cx)";
    Context::dock_popup => "dock-popup!", "windows", "cx",
        "After the command ends, make the popup that is up what it was before popup-window!: a panel at its edge, or a window where it was among the others. One that was always a popup becomes a panel at its edge, or at the bottom if it floats. It is a popup no longer.",
        "(dock-popup! cx)";
    Context::move_popup => "move-popup!", "windows", "cx place",
        "After the command ends, have the popup that is up come up in another place, \"left\", \"right\", \"top\", \"bottom\" or \"float\". It stays a popup, and comes up there from then on.",
        "(move-popup! cx \"right\")";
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
    Context::read_one_key => "read-key!", "keys", "cx command",
        "Give the next key the user types to the command of a name, as read-key-sequence! gives a sequence, but one key alone, even where keys bound would go on after it. The command's command-data is then a list of the key and an empty string. C-g gives up.",
        "(read-key! cx \"evil-take-key\")";
    Context::open_menu => "%open-menu!", "internal", "cx command title entries data",
        "Show a menu when the command ends: see define-menu. Each entry is a list of six strings: the heading it is under, its keys, its description, a value shown after that, anything if it is set or an empty string, and the note of an entry that destroys something (empty for the others). Choosing an entry closes the menu and runs the command named, whose command-data is the keys followed by the data.",
        "(%open-menu! cx \"help-menu\" \"Title\" (list (list \"Group\" \"a\" \"An entry\" \"\" \"\" \"\")) (list))";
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
    Context::word_boundary => "word-boundary", "buffers", "cx position motion big",
        "Return where a motion over words goes from a position, as Vim counts words: runs of letters, digits and _, runs of other marks, and empty lines. The motion is \"next\" for the start of the next word, \"previous\" for the start of this one or the one before, \"end\" for the last character of this word or the next, and \"previous-end\" for the last character of the one before. With big true, anything not blank is of one word.",
        "(word-boundary cx 0 \"next\" #f)";
    Context::enclosing_pair => "enclosing-pair", "buffers", "cx position open close",
        "Return the start and end of the smallest pair of brackets that holds a position, either bracket included, or #f if none does. Open and close are each one punctuation character. Brackets in strings and comments count too.",
        "(enclosing-pair cx 0 \"(\" \")\")";
    Context::enclosing_tag => "enclosing-tag", "buffers", "cx position inner",
        "Return the start and end of the smallest element, from its opening tag such as <p> to its closing one, that holds a position, or with inner true what is between the tags; #f if none does. A tag never closed is passed over.",
        "(enclosing-tag cx 0 #t)";
    Context::wrapped_rows => "wrapped-rows", "buffers", "cx line columns tab",
        "Return where each row of a line begins, the line counted from zero, when it is wrapped at so many columns with tab stops so far apart. The first is the line's start. For a client that draws scaled faces, lines about the cursor of a buffer that wraps are parted by the width their text is drawn at, as the window parts them. Rows after the first start where the line's indentation does, when wrap-keeps-indent is on.",
        "(wrapped-rows cx 0 80 8)";
    Context::wrapped_lead => "wrapped-lead", "buffers", "cx line columns tab",
        "Return how many columns the rows of a line after its first start in, the line counted from zero, when it is wrapped at so many columns with tab stops so far apart: the width of its indentation and its list marker or comment leader, at most half of the columns, or 0 if wrap-keeps-indent is off.",
        "(wrapped-lead cx 0 80 8)";
    Context::search_regexp_backward => "search-regexp-backward", "searching", "cx id pattern before",
        "As search-regexp, for the last stretch that begins before a position.",
        "(search-regexp-backward cx (buffer-id cx (buffer-name cx)) \"[0-9]+\" (buffer-size cx))";
    Context::key_count => "key-count", "keys", "cx",
        "Return how many keys the user had typed when the command was run, its own among them. Keys fed by feed-keys! are not counted.",
        "(key-count cx)";
    Context::keys_since => "keys-since", "keys", "cx count",
        "Return the keys the user typed after the first so many, written as bind-key reads them, or #f if so many are no longer kept. A session keeps about its last two thousand.",
        "(keys-since cx (key-count cx))";
    Context::recent_keys => "recent-keys", "keys", "cx",
        "Return the last three hundred keys the user pressed, as the commands they ran: a line each, with the keys as bind-key reads them and the command's name, the latest last. Keys typed into a password prompt are left out, and so are keys fed by feed-keys!.",
        "(recent-keys cx)";
    Context::replaying_keys => "replaying-keys?", "keys", "cx",
        "Return whether the key that led to this command was one fed by feed-keys!, not typed.",
        "(replaying-keys? cx)";
    Context::feed_keys => "feed-keys!", "keys", "cx keys",
        "Take keys, written as bind-key reads them, after the command as if the user typed them. Scripts that feed more than ten thousand between two keys of the user's are stopped.",
        "(feed-keys! cx \"C-a C-k\")";
    Context::run_after_keys => "run-after-keys!", "keys", "cx command",
        "Run the command of a name once the keys this command feeds with feed-keys! have been taken, and all they led to.",
        "(begin (feed-keys! cx \"C-a C-k\") (run-after-keys! cx \"undo\"))";
    Context::offer_key => "offer-key!", "keys", "cx key command",
        "Have the next key typed run the command of a name if it is this key; any other does what it always does, and the offer is over.",
        "(offer-key! cx \"e\" \"call-last-kbd-macro\")";
    Context::paragraph_lines => "paragraph-lines", "editing", "cx line comment",
        "Return the first and last line of the paragraph that a line is in, or of the next after blank lines, or #f if there is none. Lines count from zero. A paragraph is ended by a blank line, the start of a list's item, a heading, and a line with other marks before its words: comment is what begins each line of a comment, such as //, or /* for one whose lines may begin with a star, or an empty string.",
        "(paragraph-lines cx 0 \"//\")";
    Context::fill_lines => "fill-lines!", "editing", "cx first last width tab comment",
        "Break each paragraph of the lines from first to last anew, so that none goes past so many columns, and return what the lines then hold. Comment marks, as paragraph-lines is told of them, quotation marks and the indentation of lists are kept. tab is how many columns a tab takes.",
        "(fill-lines! cx 0 0 80 8 \"//\")";
    Context::fill_lines_as => "fill-lines-as!", "editing", "cx first last layout tab comment",
        "Break each paragraph of the lines from first to last anew as fill-lines! does, but by layout: \"sentences\" for a line to each sentence, or \"joined\" for one line to the paragraph. Return what the lines then hold.",
        "(fill-lines-as! cx 0 0 \"sentences\" 8 \"//\")";
    Context::join_undo => "join-undo!", "editing", "cx on",
        "With on true, have the changes of this command and of those after it in this buffer undone as one step, until a command calls this with #f, whose changes are the last of the step.",
        "(join-undo! cx #t)";
    Context::buffer_major_mode => "buffer-major-mode", "modes", "cx id",
        "Return the name of the major mode of the buffer of a number, or #f if it has none or is not open.",
        "(buffer-major-mode cx (buffer-id cx \"*scratch*\"))";
    Context::set_minor_mode_of => "set-minor-mode-of!", "modes", "cx id name on",
        "As set-minor-mode!, in the buffer of a number, whether it is shown or not.",
        "(begin\n  (define-minor-mode 'focus-mode \"Focus\" \"Keep to the task.\")\n  (set-minor-mode-of! cx (buffer-id cx \"*scratch*\") \"focus-mode\" #t))";
    Context::set_state_of => "set-buffer-state-of!", "buffers", "cx id read-only major",
        "In the buffer of a number, whether it is shown or not, make it read-only or not, and edit it in the major mode of a name, from when the command returns. *messages* cannot be changed so. For the buffer shown, give (buffer-id cx (buffer-name cx)).",
        "(set-buffer-state-of! cx (buffer-id cx \"*scratch*\") #f \"text-mode\")";
    Context::message => "message!", "messages", "cx text",
        "Show a line in the message area when the command returns.",
        "(message! cx \"Done\")";
    Context::open_board => "board-open!", "session", "cx project",
        "Show the board's goals, when the command returns, as C-c b t does. The project, whose id is given or \"\" for none in particular, is kept for a link's sake: every project's goals are shown.",
        "(board-open! cx \"\")";
    Context::dock_board => "board-dock!", "session", "cx panel",
        "The Board's docked panels have been removed with the old Board: panel is \"board\", \"needs-you\", \"knowledge\", \"deliverables\" or \"settings\", and the call fails saying the board comes back as buffers in the editor.",
        "(with-handler (lambda (removed) (message! cx (to-string removed)))\n  (board-dock! cx \"needs-you\"))";
    Context::disconnect => "disconnect!", "session", "cx",
        "End the connection of the client that ran the command. A server left with no client then quits, unless the setting keep-server-running is on. Where it would quit with files unsaved, the user is asked first; saves under way are waited for.",
        "(disconnect! cx)";
    Context::disconnect_saved => "disconnect-saved!", "session", "cx",
        "As disconnect!, after saving: leave once the saves under way are done, and stay if a file is still unsaved, such as one whose save failed.",
        "(disconnect-saved! cx)";
    Context::disconnect_anyway => "disconnect-anyway!", "session", "cx",
        "As disconnect!, without asking about unsaved files. Their recovery copies keep the changes.",
        "(disconnect-anyway! cx)";
}
