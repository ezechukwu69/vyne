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
        "Ask the user to choose among candidates, each a list of a text and perhaps a note. See prompt!.",
        "(%prompt! cx \"Colour: \" \"pick-colour\" (list (list \"red\")))";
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
        "Answer the prompt the command was run in as minibuffer-accept does, after the command's edits, its other requests and any select-candidate!: with the selected candidate, going into it if it is a directory of a file prompt. The candidates are those matching the input as the command leaves it, and an edit of the input selects the first. With none selected, a file prompt and a prompt for text take the input, and others take it only if it is a candidate, saying No match otherwise. If a directory listing arrives while the command runs, the first of it is taken, though the command saw no candidates. Only run-command! comes later; a prompt! the same command asks for is refused, as this prompt is still open when it is asked. Of this and accept-input!, the last asked counts. Running outside a prompt is an error.",
        "(if (prompt-candidates cx) (accept-candidate! cx) #f)";
    Context::accept_input => "accept-input!", "prompts", "cx",
        "Answer the prompt the command was run in with its input as it is, whatever is selected, as minibuffer-accept-input does, after the command's edits and its other requests. A prompt that requires one of its candidates says No match unless the input is one. Of this and accept-candidate!, the last asked counts. Running outside a prompt is an error.",
        "(if (prompt-candidates cx) (accept-input! cx) #f)";
    Context::command_data => "command-data", "prompts", "cx",
        "Return the strings the command was run with: those a prompt-with-data! kept, for a command receiving its answer, or the path in the way, for a command that write-file! runs. Otherwise the list is empty.",
        "(command-data cx)";
    Context::keep_with_prompt => "%prompt-keep!", "internal", "cx data",
        "Hand these strings back with the answer to the prompt the same command asks for. See prompt-with-data!.",
        "(%prompt-keep! cx (list \"notes.txt\"))";
    Context::open_file => "open-file!", "files", "cx path",
        "Show the file at an absolute path in the window, after the command's edits and its other requests. If a command asks twice, the last one counts.",
        "(open-file! cx \"/etc/hosts\")";
    Context::buffer_directory => "buffer-directory", "files", "cx",
        "Return the directory of the buffer's file, ending with /, or / if it has no file.",
        "(buffer-directory cx)";
    Context::commands => "command-list", "commands", "cx",
        "Return the commands offered to users, each as a list of its name and description.",
        "(message! cx (car (car (command-list cx))))";
    Context::run_command => "run-command!", "commands", "cx name",
        "Run a command by name after this one, as if the user had run it. If a command asks twice, the last one counts.",
        "(run-command! cx \"end-of-buffer\")";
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
    Context::message => "message!", "messages", "cx text",
        "Show a line in the message area when the command returns.",
        "(message! cx \"Done\")";
    Context::disconnect => "disconnect!", "session", "cx",
        "End the connection of the client that ran the command. The server keeps running.",
        "(disconnect! cx)";
}
