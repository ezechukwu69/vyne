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
    Context::show_buffer => "show-buffer!", "buffers", "cx name",
        "Show the buffer of a name in the window, after the command's edits and its other requests. If a command asks twice, the last one counts. A name no buffer had when the command began is an error.",
        "(show-buffer! cx \"*messages*\")";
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
    Context::prompt => "%prompt!", "prompts", "cx label command candidates",
        "Ask the user to choose among candidates, each a list of a text and perhaps a note. See prompt!.",
        "(%prompt! cx \"Colour: \" \"pick-colour\" (list (list \"red\")))";
    Context::prompt_file => "prompt-file!", "prompts", "cx label command initial",
        "Ask the user for a file, beginning with an input such as a directory ending with /, and completing the names in the directory it has reached. The command named is then run, and prompt-answer gives it the path, which need not exist.",
        "(prompt-file! cx \"Find file: \" \"find-file\" (buffer-directory cx))";
    Context::prompt_answer => "prompt-answer", "prompts", "cx",
        "Return what the user answered if the command was run to receive the answer to a prompt, and #f otherwise.",
        "(prompt-answer cx)";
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
    Context::message => "message!", "messages", "cx text",
        "Show a line in the message area when the command returns.",
        "(message! cx \"Done\")";
    Context::disconnect => "disconnect!", "session", "cx",
        "End the connection of the client that ran the command. The server keeps running.",
        "(disconnect! cx)";
}
