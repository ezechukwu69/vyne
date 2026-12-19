;; What help says about the functions whose names begin with %, which are Vyne's own
;; parts: users can call them, but they may change. A test keeps this list complete.
;; See docs/features/scheme-runtime.md.

(%document! "%document!"
            "internal"
            "name category arguments description example"
            "Keep what help and the reference say about a function. Only the arguments may be empty; anything else missing is an error."
            "(%document! \"my-helper\" \"editing\" \"cx\" \"Do something.\" \"(my-helper cx)\")")

(%document! "%declare-command!"
            "internal"
            "name category description example"
            "Declare to the core a command that runs Scheme, without giving it a procedure: see define-command, which does both. A missing part is an error."
            "(%declare-command! \"shout\" \"editing\" \"Add an exclamation mark.\" \"(shout cx)\")")

(%document! "%declare-helper-command!"
            "internal"
            "name helper category description example interactive"
            "Declare to the core a command that runs one of its Rust helpers: see define-helper-command, which also returns the command."
            "(%declare-helper-command! \"forward-too\" \"forward-char\" \"movement\"\n  \"Move every cursor forward one character.\" \"a C-b M-x forward-too\" #t)")

(%document! "%bind-key!"
            "internal"
            "keys name"
            "Bind a key sequence to the command of a name: see bind-key."
            "(%bind-key! \"C-c u\" \"undo\")")

(%document! "%bind-key-in!"
            "internal"
            "keymap keys name"
            "Bind a key sequence in a keymap to the command of a name: see bind-key-in."
            "(%bind-key-in! \"minibuffer\" \"C-j\" \"minibuffer-accept\")")

(%document! "%declare-mode!"
            "internal"
            "name title description major"
            "Declare a mode to the core, a major one if major is true, without a command: see define-major-mode and define-minor-mode."
            "(%declare-mode! \"focus-mode\" \"Focus\" \"Keep to the task.\" #f)")

(%document! "%declare-mode-files!"
            "internal"
            "pattern mode"
            "Give files that match a pattern a major mode: see file-mode!."
            "(%declare-mode-files! \"*.conf\" \"text-mode\")")

(%document! "%declare-hook!"
            "internal"
            "hook"
            "Tell the core that something is to be run for a hook, which it otherwise would not ask for: see add-hook!."
            "(%declare-hook! \"file-opened-hook\")")

(%document! "%typed-command"
            "internal"
            "name"
            "Return the key sequence that runs the command of a name by typing it after M-x."
            "(%typed-command \"undo\")")

(%document! "%define-mode"
            "internal"
            "name title description major"
            "Declare a mode as %declare-mode! does: define-major-mode and define-minor-mode declare through it."
            "(%define-mode \"focus-mode\" \"Focus\" \"Keep to the task.\" #f)")

(%document! "%hooked"
            "internal"
            "hook"
            "Return what has been added to a hook, as lists of a name and a procedure."
            "(%hooked \"file-opened-hook\")")

(%document! "%hooked-but"
            "internal"
            "hook name"
            "Return what has been added to a hook under other names than this one."
            "(%hooked-but \"file-opened-hook\" \"greet\")")

(%document! "%run-hooks"
            "internal"
            "hooks context"
            "Run each of these hooks, each a list of its name and then what it is about, with a command's context. The core asks for this when hooks are due."
            "(%run-hooks (list (list \"buffer-killed-hook\" \"notes.txt\" \"\")) cx)")

(%document! "%help-show"
            "internal"
            "cx text"
            "Make the *help* buffer hold a text and display it, without keeping it among help's pages: see show-documentation!."
            "(%help-show cx \"Help\")")

(%document! "%indented"
            "internal"
            "text"
            "Return a text with each line indented by two spaces."
            "(%indented \"a\\nb\")")

(%document! "%first-sentence"
            "internal"
            "text"
            "Return a text up to the end of its first sentence."
            "(%first-sentence \"One. Two.\")")

(%document! "%command-page"
            "internal"
            "cx name"
            "Return help's page about the command of a name, or #f if there is none."
            "(%command-page cx \"undo\")")

(%document! "%function-page"
            "internal"
            "name"
            "Return help's page about the function of a name, or #f if it has no documentation."
            "(%function-page \"replace!\")")

(%document! "%describe-name"
            "internal"
            "cx name"
            "Show help about the command and function of a name, or say that there is none."
            "(%describe-name cx \"undo\")")

(%document! "%help-candidate"
            "internal"
            "cx name"
            "Return the candidate a help prompt offers for a name."
            "(%help-candidate cx \"undo\")")

(%document! "%help-names"
            "internal"
            "cx"
            "Return the names of the commands and functions, each once, in order."
            "(length (%help-names cx))")

(%document! "%mentions?"
            "internal"
            "text part"
            "Return whether a text holds another, whatever the case of letters."
            "(%mentions? \"Undo\" \"undo\")")

(%document! "%apropos-line"
            "internal"
            "name description"
            "Return the lines apropos shows for a name."
            "(%apropos-line \"undo\" \"Undo your latest change.\")")

(%document! "%apropos"
            "internal"
            "cx part"
            "Return the page of the commands and functions that mention a text."
            "(%apropos cx \"undo\")")

(%document! "%mode-lines"
            "internal"
            "cx name"
            "Return the lines describe-mode shows for a mode: its name, what it is and its keys."
            "(%mode-lines cx \"text-mode\")")

(%document! "%mode-keys"
            "internal"
            "cx name"
            "Return the lines for the keys that the keymap of a mode binds, or one saying there are none."
            "(%mode-keys cx \"help-mode\")")

(%document! "%open-place!"
            "internal"
            "cx place"
            "Show the file of a place that definition-place gave, at its line."
            "(%open-place! cx (definition-place \"display-buffer\"))")

(%document! "definition-place"
            "help"
            "name"
            "Return where the definition of a command or function can be gone to, as a list of \"file\" and the path of a file of yours, or \"vyne\" and the name of a file of Vyne's, and then the line, as text. Return #f where no file is known, as for code evaluated while Vyne runs. For a command the core runs itself, it is the Rust that runs."
            "(definition-place \"display-buffer\")")

(%document! "vyne-source"
            "help"
            "file"
            "Return the text of a file that Vyne is built from and carries with it, as definition-place names it, or #f for another name."
            "(vyne-source \"help.scm\")")

(%document! "%binding-line"
            "internal"
            "binding"
            "Return the line help shows for a binding, given as a list of keys and the command they run."
            "(%binding-line (list \"C-x C-s\" \"save-buffer\"))")

(%document! "%buffer-modes-page"
            "internal"
            "cx"
            "Return the page describe-mode shows of the modes on in the buffer."
            "(%buffer-modes-page cx)")

(%document! "%named-mode-page"
            "internal"
            "cx name"
            "Return the page describe-mode shows of a mode chosen by name."
            "(%named-mode-page cx \"help-mode\")")

(%document! "%mode-choices"
            "internal"
            ""
            "Return the modes there are, as candidates for a prompt."
            "(%mode-choices)")

(%document! "%padded"
            "internal"
            "text width"
            "Return a text with spaces after it up to a width."
            "(%padded \"C-f\" 8)")

(%document! "%written"
            "internal"
            "value"
            "Return a setting's value as Scheme writes it."
            "(%written \"bar\")")

(%document! "%in-name?"
            "internal"
            "text"
            "Return whether a character can be part of a name."
            "(%in-name? \"a\")")

(%document! "%name-start"
            "internal"
            "cx position limit"
            "Return where the name that reaches a position starts, no further back than the limit."
            "(%name-start cx (buffer-size cx) 0)")

(%document! "%name-end"
            "internal"
            "cx position limit"
            "Return where the name from a position ends, no further on than the limit."
            "(%name-end cx 0 (buffer-size cx))")

(%document! "%name-at-point"
            "internal"
            "cx"
            "Return the name around the cursor or just before it, or an empty string."
            "(%name-at-point cx)")

(%document! "%describe-at-point"
            "internal"
            "cx"
            "Show help about the name at the cursor, or say that there is none."
            "(%describe-at-point cx)")

(%document! "%ordered"
            "internal"
            "names"
            "Return names in order, with those that begin with % after the rest."
            "(%ordered (list \"%b\" \"a\"))")

(%document! "%lines"
            "internal"
            "words line lines width"
            "Return the lines given and the words after them, the line being made first, put in lines no longer than a width where the words allow."
            "(%lines (list \"one\" \"two\") \"\" (list) 5)")

(%document! "%filled"
            "internal"
            "text"
            "Return a text broken into lines of help's width between its words."
            "(%filled \"A long sentence.\")")

(%document! "%check-keys"
            "internal"
            "keys"
            "Return a key sequence written the one way keys are shown. One that cannot be read is an error."
            "(%check-keys \"C-c u\")")

(%document! "%make-entry"
            "internal"
            "kind keys description what"
            "Return a menu entry, once its keys and description are in order."
            "(%make-entry \"switch\" \"- v\" \"Say more\" \"verbose\")")

(%document! "%joined"
            "internal"
            "parts"
            "Return strings joined by tabs."
            "(%joined (list \"a\" \"b\"))")

(%document! "%parts"
            "internal"
            "text"
            "Return what tabs separate in a string."
            "(%parts \"a\")")

(%document! "%entries-of"
            "internal"
            "name"
            "Return the entries of the menu of a name, in order. A menu there is none of is an error."
            "(%entries-of \"help-menu\")")

(%document! "%value-of"
            "internal"
            "values name keys"
            "Return the value set for a menu entry, or #f."
            "(%value-of (list) \"help-menu\" \"- c\")")

(%document! "%without-value"
            "internal"
            "values name keys"
            "Return the values set without that of a menu entry."
            "(%without-value (list) \"help-menu\" \"- c\")")

(%document! "%argument"
            "internal"
            "values name entry"
            "Return what a menu entry passes to actions, or #f if it is not set."
            "(%argument (list) \"help-menu\" (car (%entries-of \"help-menu\")))")

(%document! "%shown"
            "internal"
            "values name heading entry"
            "Return a menu entry as %open-menu! takes it."
            "(%shown (list) \"help-menu\" \"Describe\" (car (%entries-of \"help-menu\")))")

(%document! "%menu-open"
            "internal"
            "cx command stack help values"
            "Show the menu first in the stack, for a command to go on with."
            "(%menu-open cx \"help-menu\" (list \"help-menu\") #f (list))")

(%document! "%flag"
            "internal"
            "entry"
            "Return a menu entry with its last part a string."
            "(%flag (list \"Menu\" \"?\" \"Help\" \"\" #f))")

(%document! "%entry-help"
            "internal"
            "entry"
            "Return the line that says what a menu entry is."
            "(%entry-help (car (%entries-of \"help-menu\")))")

(%document! "%menu-choose"
            "internal"
            "cx command keys stack help values"
            "Do what choosing the keys of an open menu does."
            "(%menu-choose cx \"help-menu\" \"?\" (list \"help-menu\") #f (list))")

(%document! "%menu-command"
            "internal"
            "cx name"
            "Open the menu of a name, or go on with it after a choice or a value typed."
            "(%menu-command cx \"help-menu\")")

(%document! "%apropos-commands"
            "internal"
            "cx part"
            "Return the page of the commands that mention a text."
            "(%apropos-commands cx \"undo\")")

(%document! "%runs"
            "internal"
            "name"
            "Return a menu action's procedure that runs the command of a name."
            "(%runs \"undo\")")

(%document! "%check-apart"
            "internal"
            "entries"
            "Report two menu entries whose keys are the same, or of which one starts the other, as an error."
            "(%check-apart (%entries-of \"help-menu\"))")

(%document! "%check-groups"
            "internal"
            "groups"
            "Report entries of a menu's groups whose keys get in each other's way as an error."
            "(%check-groups (list (list \"A\" (menu-switch \"- v\" \"Say more\" \"v\"))))")

(%document! "%ask"
            "internal"
            "cx name reader values"
            "Ask for the next argument of a command, keeping those typed."
            "(%ask cx \"greet\" (read-text \"Name: \") (list))")

(%document! "%read-value"
            "internal"
            "reader typed"
            "Return what was typed as the value a reader is for, or #f if it is none."
            "(%read-value (read-number \"Times: \") \"2\")")

(%document! "%read-arguments"
            "internal"
            "cx name readers procedure"
            "Ask for a command's arguments one after another, then call its procedure with them."
            "(%read-arguments cx \"greet\" (list (read-text \"Name: \")) message!)")

(%document! "%past-answers"
            "internal"
            "name"
            "Return the answers given to a command's prompts, the latest first."
            "(%past-answers \"find-file\")")

(%document! "%restore-answers!"
            "internal"
            "kept"
            "Take in the answers an earlier run kept: lists of a command's name followed by its answers, the latest first. Answers given since stay ahead of them."
            "(%restore-answers! (list (list \"find-file\" \"/tmp/a\")))")

(%document! "%keep-answer!"
            "internal"
            "name answer"
            "Keep an answer under a name as the latest of its answers, for recall."
            "(%keep-answer! \"find-file\" \"/tmp/a\")")

(%document! "%restore-menu-defaults!"
            "internal"
            "kept"
            "Take in the saved defaults of menus: lists of a menu's name followed by its keys and values, each joined by a tab."
            "(%restore-menu-defaults! (list (list \"greet-menu\" \"- l\\ton\")))")

(%document! "%default-values"
            "internal"
            ""
            "Return the values a menu starts with: the saved defaults of every menu."
            "(%default-values)")

(%document! "%set-in"
            "internal"
            "values name"
            "Return what is set in the menu of a name, as keys and values joined by tabs, in the order the menu lists them."
            "(%set-in (list) \"help-menu\")")

(%document! "%history-name"
            "internal"
            "name"
            "Return the name under which the arguments a menu has used are remembered."
            "(%history-name \"help-menu\")")

(%document! "%use-menu!"
            "internal"
            "cx name values"
            "Remember what is set in a menu as its actions are given it."
            "(%use-menu! cx \"help-menu\" (list))")

(%document! "%place-of"
            "internal"
            "item items"
            "Return where in a list an item first is, from zero, or #f."
            "(%place-of \"b\" (list \"a\" \"b\"))")

(%document! "%recalled"
            "internal"
            "values name older"
            "Return the values with a menu set as it was used one step further back, or with older -1 later, or #f where there is no further to go."
            "(%recalled (list) \"help-menu\" 1)")

(%document! "%save-menu-defaults!"
            "internal"
            "cx name values"
            "Make what is set in a menu its saved defaults, and say so."
            "(%save-menu-defaults! cx \"help-menu\" (list))")

(%document! "%forget-answers!"
            "internal"
            ""
            "Forget the answers the scripts recall."
            "(%forget-answers!)")

(%document! "%first-hundred"
            "internal"
            "answers"
            "Return the first hundred of a list, or all of a shorter one."
            "(%first-hundred (list \"a\" \"b\"))")

(%document! "%remember-answer!"
            "internal"
            "name context"
            "Keep the answer a command is given, if it is given one."
            "(%remember-answer! \"find-file\" cx)")

(%document! "%place"
            "internal"
            "past text"
            "Return where a text is among past answers, counting from zero, or -1."
            "(%place (list \"a\") \"a\")")

(%document! "%recall!"
            "internal"
            "cx older"
            "Put in a prompt's input the answer that many places older than the one it holds."
            "(%recall! cx 1)")

(%document! "%link"
            "internal"
            "name"
            "Return a name marked to be shown as a link in a page of help."
            "(%link \"undo\")")

(%document! "%unmarked"
            "internal"
            "page"
            "Return a page of help without its marks."
            "(%unmarked (%link \"undo\"))")

(%document! "%linked-parts"
            "internal"
            "page"
            "Return the text and links of a page of help, as parts for set-linked-text!."
            "(%linked-parts (%link \"undo\"))")

(%document! "%source-page"
            "internal"
            "name"
            "Return the page that shows the source of a name, or #f if there is none."
            "(%source-page \"display-buffer\")")

(%document! "%declare-hint!"
            "internal"
            "mode name line"
            "Tell the core the line to show for a name at the cursor in a mode: see documentation-source!."
            "(%declare-hint! \"toml-mode\" \"version\" \"version: text\")")

(%document! "%about-setting"
            "internal"
            "name"
            "Return what help says a setting is."
            "(%about-setting \"font-size\")")

(%document! "%command"
            "internal"
            "name"
            "Return the command of a name as a value, which bind-key takes. Nothing checks that there is a command of that name."
            "(%command \"undo\")")

(%document! "%command?"
            "internal"
            "value"
            "Return whether a value is a command."
            "(%command? undo)")

(%document! "%command-name"
            "internal"
            "command"
            "Return the name of a command given as a value. Anything else is an error."
            "(%command-name undo)")

(%document! "%name-of"
            "internal"
            "command"
            "Return the name of a command given as a value or as its name. Anything else is an error, which is what bind-key says."
            "(%name-of undo)")

(%document! "%run-command"
            "internal"
            "name cx"
            "Run the procedure of a command that runs Scheme, with a command's context. This is how the editor runs it. A name with no procedure is an error."
            "(%run-command \"undo\" cx)")

(%document! "%display"
            "internal"
            "cx name"
            "The procedure display-buffer calls: %show-buffer! until set-display-buffer-function! replaces it."
            "(%display cx \"*scratch*\")")

(%document! "%size-written"
            "internal"
            "size"
            "Return a display rule's size as the core reads it: empty for none, a percent, or lines or columns and a number."
            "(%size-written (list 'lines 10))")

(%document! "%declare-display-rule!"
            "internal"
            "name kind value places size focus"
            "Give the core a display rule: see display-rule!. The size is empty for none, a percent, or lines or columns and a number."
            "(%declare-display-rule! \"scratch\" \"name\" \"*scratch*\" (list \"this-window\") \"lines 10\" #t)")

(%document! "%remove-display-rule!"
            "internal"
            "name"
            "Take a display rule from the core: see remove-display-rule!."
            "(%remove-display-rule! \"scratch\")")

(%document! "%predicates"
            "internal"
            ""
            "The procedures of the display rules that match by one, by the rule's name."
            "(hash-keys->list %predicates)")

(%document! "%matching-rules"
            "internal"
            "cx name"
            "Return the names of the display rules whose procedures match the buffer of a name."
            "(%matching-rules cx \"*scratch*\")")

(%document! "%next-style"
            "internal"
            "style"
            "Return the way of matching that minibuffer-cycle-matching goes to after one."
            "(%next-style \"words\")")

(%document! "%task-work"
            "internal"
            ""
            "The procedures of the waiting and running tasks, by number."
            "(hash-keys->list %task-work)")

(%document! "%workers"
            "internal"
            ""
            "The threads that run tasks, by their numbers."
            "(hash-keys->list %workers)")

(%document! "%task-result"
            "internal"
            "value"
            "Return what a task's procedure returned as the strings its command gets, or raise an error."
            "(%task-result \"done\")")

(%document! "%task-run"
            "internal"
            "id procedure"
            "Run a task's procedure and report what it came to."
            "(%task-run 0 (lambda () \"done\"))")

(%document! "%task-work-loop"
            "internal"
            "worker"
            "Run tasks as the worker of a number until told to end."
            "(%task-work-loop 0)")

(%document! "%task-clear-dead!"
            "internal"
            ""
            "Forget the workers whose threads have ended, and report their tasks."
            "(%task-clear-dead!)")

(%document! "%task-fill!"
            "internal"
            ""
            "Start workers until there are as many as are wanted."
            "(%task-ids)")

(%document! "%task-kept"
            "internal"
            ""
            "Return the procedures of the tasks there still are."
            "(%task-kept)")

(%document! "%task-new!"
            "internal"
            "session name command"
            "Number a new task: see start-task!."
            "(%task-ids)")

(%document! "%task-ready!"
            "internal"
            "id"
            "Queue a task for a worker."
            "(%task-ready! 0)")

(%document! "%task-next!"
            "internal"
            "worker"
            "Wait for the number of a worker's next task, or #f once the worker is to end."
            "(%task-next! 0)")

(%document! "%task-done!"
            "internal"
            "id result"
            "Report what a task came to, as a list of strings."
            "(%task-done! 0 (list))")

(%document! "%task-failed!"
            "internal"
            "id error"
            "Report that a task failed."
            "(%task-failed! 0 \"no\")")

(%document! "%task-cancel!"
            "internal"
            "id"
            "Drop a task. Return #f if there is none, and otherwise the number of the worker running it, or 0."
            "(%task-cancel! 0)")

(%document! "%task-worker!"
            "internal"
            ""
            "Return the number of a new worker, or #f if no more are wanted."
            "(%task-ids)")

(%document! "%task-lost!"
            "internal"
            "worker"
            "Forget a worker whose thread has ended."
            "(%task-lost! 0)")

(%document! "%sources"
            "internal"
            ""
            "The sources of the prompts that are open or about to be, by number."
            "(hash-keys->list %sources)")

(%document! "%candidate-list"
            "internal"
            "candidates"
            "Return candidates with each that is a string made a list of it."
            "(%candidate-list (list \"red\" (list \"blue\" \"calm\")))")

(%document! "%task-stop!"
            "internal"
            "worker"
            "End the worker of a number that was at a task now dropped; #f and 0 are no worker."
            "(%task-stop! #f)")

(%document! "%source-ask!"
            "internal"
            "request source input"
            "Start a task that finds a source's candidates for an input."
            "(%source-ask! 0 0 \"\")")

(%document! "%completion-sources"
            "internal"
            ""
            "The procedures of the completion sources scripts have defined, by name."
            "(hash-keys->list %completion-sources)")

(%document! "%completion-source-names"
            "internal"
            ""
            "The names of those completion sources, in the order first defined."
            "(length %completion-source-names)")

(%document! "%completion-ask!"
            "internal"
            "request word mode"
            "Start a task that asks each completion source and snippet source about a word of a buffer in a major mode."
            "(%completion-ask! 0 \"ab\" \"text-mode\")")

(%document! "%snippet-sources"
            "internal"
            ""
            "The procedures of the snippet sources, by name."
            "(hash-keys->list %snippet-sources)")

(%document! "%snippet-source-names"
            "internal"
            ""
            "The names of the snippet sources, in the order first defined."
            "(length %snippet-source-names)")

(%document! "%snippet-candidate"
            "internal"
            "snippet"
            "Turn a snippet, as a source gives it, into the candidate the core takes."
            "(%snippet-candidate (list \"fn\" \"fn $0\"))")

(%document! "%declare-completion-source!"
            "internal"
            ""
            "Tell the core that there is a source of completions to ask: see define-completion-source!."
            "(%declare-completion-source!)")

(%document! "%in-completion"
            "internal"
            "name description example keys"
            "Define one of the commands of the list of completions, which a Rust helper of its name runs, and bind it to keys there."
            "(%in-completion \"completion-close\" \"Stop offering completions.\" \"a b c SPC a b C-g\" (list \"C-g\"))")

(%document! "%source-end!"
            "internal"
            "source request"
            "Forget the source of a closed prompt, and stop the task finding candidates for a request."
            "(%source-end! 0 0)")

(%document! "%source-number!"
            "internal"
            ""
            "Return a number for a new source."
            "(%source-number!)")

(%document! "%source-task-new!"
            "internal"
            "request"
            "Number a task that finds the candidates asked for."
            "(%task-ids)")

(%document! "%source-found!"
            "internal"
            "id candidates"
            "Report the candidates a task found, each a list."
            "(%source-found! 0 (list (list \"red\")))")

(%document! "%source-task-cancel!"
            "internal"
            "request"
            "Drop the task finding candidates for a request, as %task-cancel! does."
            "(%source-task-cancel! 0)")

(%document! "%task-ids"
            "internal"
            ""
            "Return the numbers of the waiting and running tasks."
            "(%task-ids)")

(%document! "%task-name"
            "internal"
            "id"
            "Return a task's name, or #f."
            "(%task-name 0)")

(%document! "%define-theme!"
            "internal"
            "name appearance faces"
            "Give the core a theme: see define-theme."
            "(%define-theme! \"plain\" \"dark\" (list (list \"text\" \"foreground\" \"#ffffff\")))")

(%document! "%set-face!"
            "internal"
            "name attributes"
            "Give the core a face's look in every theme, or with no attributes take it back: see set-face!."
            "(%set-face! \"current-line\" (list \"background\" \"#202830\"))")

(%document! "%define-face!"
            "internal"
            "name attributes"
            "Give the core a face's look in themes that give it none: see define-face."
            "(%define-face! \"todo\" (list \"bold\"))")

(%document! "%add-font-lock!"
            "internal"
            "name kind value pattern face group"
            "Give the core a rule of font lock: see font-lock!."
            "(%add-font-lock! \"todo\" \"any\" \"\" \"TODO\" \"prompt\" 0)")

(%document! "%add-font-lock-procedure!"
            "internal"
            "name kind value face"
            "Give the core a rule of font lock whose text a procedure picks out: see font-lock!."
            "(%add-font-lock-procedure! \"todo\" \"any\" \"\" \"prompt\")")

(%document! "%lock-procedures"
            "internal"
            ""
            "The procedures of the font lock rules that have one, by the rules' names."
            "(hash-keys->list %lock-procedures)")

(%document! "%stretches"
            "internal"
            "found"
            "Write the stretches a font lock procedure gave for a line as a string of numbers."
            "(%stretches (list (list 0 4) (list 6 9)))")

(%document! "%lock-match!"
            "internal"
            "id name lines"
            "Start the task of a number, which asks the procedure of a rule of font lock about some lines."
            "(function? %lock-match!)")

(%document! "%declare-matching-style!"
            "internal"
            "name"
            "Say that scripts have a matching style of a name, so that settings may take it."
            "(%declare-matching-style! \"ending\")")

(%document! "%matching-styles"
            "internal"
            ""
            "The procedures of the matching styles scripts define, by name."
            "(hash-keys->list %matching-styles)")

(%document! "%matching-style-names"
            "internal"
            ""
            "The names of the matching styles scripts define, in the order first defined."
            "(length %matching-style-names)")

(%document! "%task-start!"
            "internal"
            "id work"
            "Start the task of a number that has been added, to run a procedure."
            "(function? %task-start!)")

(%document! "%style-match!"
            "internal"
            "id name query candidates"
            "Start the task of a number, which asks a matching style which candidates a query matches."
            "(function? %style-match!)")

(%document! "%remove-font-lock!"
            "internal"
            "name"
            "Take a rule of font lock from the core: see remove-font-lock!."
            "(%remove-font-lock! \"todo\")")

(%document! "%set-local-setting!"
            "internal"
            "kind value name to"
            "Give the core a setting's value in some buffers: see set-setting-for!."
            "(%set-local-setting! \"mode\" \"help-mode\" \"line-numbers\" \"off\")")

(%document! "%unset-local-setting!"
            "internal"
            "kind value name"
            "Take a setting's value for some buffers from the core: see unset-setting-for!."
            "(%unset-local-setting! \"mode\" \"help-mode\" \"line-numbers\")")

(%document! "%local-kind"
            "internal"
            "where"
            "Return the kind of buffers a list names, as the core takes it."
            "(%local-kind (list \"mode\" \"help-mode\"))")

(%document! "%local-value"
            "internal"
            "where"
            "Return what a list of buffers names."
            "(%local-value (list \"mode\" \"help-mode\"))")

(%document! "%declare-input-mode!"
            "internal"
            "name title description"
            "Give the core one of its input modes: see %define-input-mode."
            "(%declare-input-mode! \"isearch\" \"Isearch\" \"Search as you type.\")")

(%document! "%define-input-mode"
            "internal"
            "name title description"
            "Declare one of the modes the core puts a session's keys in for a while: minibuffer, isearch, universal-argument or completion. No other name is taken."
            "(%define-input-mode \"isearch\" \"Isearch\" \"Search as you type.\")")

(%document! "%declare-pasting!"
            "internal"
            "command"
            "Tell the core that a command reads the clipboard: see command-reads-clipboard!."
            "(%declare-pasting! \"yank\")")

(%document! "%hook-beside!"
            "internal"
            "id hook cx"
            "Run what is added to a hook that follows typing, as the task of a number."
            "(%hook-beside! 1 \"idle-hook\" cx)")

(%document! "%name"
            "internal"
            "name"
            "Return a name given as a symbol or a string as a string."
            "(%name 'line-numbers)")

(%document! "%define-setting!"
            "internal"
            "name value"
            "Define a setting: see define-setting."
            "(%define-setting! \"gutter-columns\" 4)")

(%document! "%set-setting!"
            "internal"
            "name value"
            "Change a setting: see set-setting!."
            "(%set-setting! \"font-size\" 16)")

(%document! "%setting"
            "internal"
            "name"
            "Return a setting's value: see setting."
            "(%setting \"font-size\")")

(%document! "%buffer-setting"
            "internal"
            "cx name"
            "Return a setting's value in the command's buffer: see buffer-setting."
            "(%buffer-setting cx \"font-size\")")

(%document! "%blame"
            "internal"
            "tints hash who age pr new card muted info mark"
            "Return the faces of the blame margin (each piece of it over the tint of its group, 1 and 2), of the card under a line, and of the start screen's title, from the colours of a theme."
            "(%blame (list \"#151821\" \"#1a1f2b\") \"#ffab7a\" \"#e4e7ee\" \"#6f788a\" \"#74b8ff\" \"#f2c97d\" \"#151821\" \"#6f788a\" \"#74b8ff\" \"#6ee7a8\")")

(%document! "%fore"
            "internal"
            "name colour attribute ..."
            "Return a theme's face that gives a foreground colour, with any of \"bold\", \"italic\", \"underline\" and \"strikethrough\"."
            "(%fore \"text\" \"#ffffff\" \"bold\")")

(%document! "%back"
            "internal"
            "name colour attribute ..."
            "Return a theme's face that gives a background colour, with any of \"bold\", \"italic\", \"underline\" and \"strikethrough\"."
            "(%back \"bg\" \"#000000\")")

(%document! "%built-in"
            "internal"
            "name category description example"
            "Declare an interactive command that runs the Rust helper of the same name."
            "(%built-in \"newline\" \"editing\"\n  \"Break the line at every cursor.\"\n  \"a RET b\")")

(%document! "%in-prompt"
            "internal"
            "name description example"
            "Declare a prompt's command that runs the Rust helper of the same name. It is not offered in the command menu."
            "(%in-prompt \"minibuffer-accept\"\n  \"Answer the prompt with the selected candidate; on a directory, go into it.\"\n  \"C-x b RET\")")

(%document! "%argument-command"
            "internal"
            "name description example"
            "Declare a command of the universal argument that runs the Rust helper of the same name. It is not offered in the command menu."
            "(%argument-command \"universal-argument\"\n  \"Give the next command the argument four, four times more each time again; digits typed then give it a number instead.\"\n  \"C-u a\")")

(%document! "%in-search"
            "internal"
            "name description example"
            "Declare a command of incremental search that runs the Rust helper of the same name. It is not offered in the command menu."
            "(%in-search \"isearch-delete-char\"\n  \"Take back the latest change to the search: a character, or a move to a match.\"\n  \"a b M-< C-s a x DEL RET\")")

(%document! "%goto-line"
            "internal"
            "cx number"
            "Move to the start of a line, counted from one: below one is the first line, and past the last is the end of the buffer. The primary cursor is the only one left. While selecting, the selection reaches there; otherwise the mark is left where the cursor was."
            "(%goto-line cx 2)")

(%document! "%file-to-write"
            "internal"
            "cx answer"
            "Return the path to write to for an answer: the answer itself, or, if it ends in /, a file there with the name of the buffer's file, or of the buffer if it has none."
            "(%file-to-write cx (buffer-directory cx))")

(%document! "%show-neighbouring-buffer"
            "internal"
            "cx step"
            "Show the buffer that many places after this one in the list of buffers, wrapping around. In a prompt, say that it has no neighbour."
            "(%show-neighbouring-buffer cx 1)")

(%document! "%kill-buffer"
            "internal"
            "cx id"
            "Close the buffer of a number, first asking if it has a file and unsaved changes."
            "(let ([id (buffer-id cx \"notes.txt\")]) (if id (%kill-buffer cx id) #f))")

(%document! "%kill-answered"
            "internal"
            "cx answer id version"
            "Act on the answer to %kill-buffer's question: \"yes\" discards the buffer if its text still has that version, \"save and then kill\" does that, and anything else keeps it."
            "(%kill-answered cx \"no\" (buffer-id cx \"*scratch*\") 0)")

(%document! "%unsaved"
            "internal"
            "cx ids"
            "Return those of the buffers of these numbers that have a file and unsaved changes."
            "(%unsaved cx (list (buffer-id cx \"*scratch*\")))")

(%document! "%ask-to-save"
            "internal"
            "cx ids"
            "Ask whether to save the first of the buffers of these numbers; with none, return #f."
            "(%ask-to-save cx (%unsaved cx (list (buffer-id cx \"*scratch*\"))))")

(%document! "%save-answered"
            "internal"
            "cx answer ids"
            "Act on the answer to %ask-to-save's question about the first of these buffers, as save-some-buffers describes, and ask about the next."
            "(%save-answered cx \"q\" (list (buffer-id cx \"*scratch*\")))")

(%document! "%heads"
            "internal"
            "cx"
            "Return the position of every cursor."
            "(%heads cx)")

(%document! "%select-at"
            "internal"
            "cx positions"
            "Put a cursor at each of these positions, with nothing selected."
            "(%select-at cx (list 0))")

(%document! "%paired"
            "internal"
            "cx marks"
            "Return pairs of a mark and a cursor: all of them if there are as many marks as cursors, and otherwise the primary ones."
            "(%paired cx (list 0))")

(%document! "%in-order"
            "internal"
            "pair"
            "Return a pair of positions with the earlier one first."
            "(%in-order (list 5 2))")

(%document! "%merged-lines"
            "internal"
            "pairs"
            "Return pairs of a first and a last line in order, with those that share a line made one."
            "(%merged-lines (list (list 4 6) (list 0 2) (list 2 3)))")

(%document! "%region-lines"
            "internal"
            "cx"
            "Return the lines of the region as pairs of a first and a last line, or #f if there is none. A line that the region ends at the start of is not one of them."
            "(%region-lines cx)")

(%document! "%selected?"
            "internal"
            "cx"
            "Return whether something is selected, or lies between a cursor and a mark that is on."
            "(%selected? cx)")

(%document! "%region"
            "internal"
            "cx"
            "Return the region as pairs of a start and an end: what is selected, or else what lies between each cursor and its mark. Return #f if there is none."
            "(%region cx)")

(%document! "%merged"
            "internal"
            "ranges"
            "Return ranges, each a start and an end, in order, with those that overlap made one."
            "(%merged (list (list 2 3) (list 0 1)))")

(%document! "%texts"
            "internal"
            "cx ranges"
            "Return the text of each range."
            "(%texts cx (list (list 0 0)))")

(%document! "%after-removing"
            "internal"
            "ranges position"
            "Return where a position is once these ranges, which do not overlap, are removed."
            "(%after-removing (list (list 0 2)) 5)")

(%document! "%kill"
            "internal"
            "cx ranges direction"
            "Remove the ranges and keep their text as a kill, leaving cursors with nothing selected. After another kill, the text is added to it \"before\" or \"after\", as the direction says."
            "(%kill cx (list (list 0 (next-grapheme cx 0))) \"after\")")

(%document! "%backward?"
            "internal"
            "cx"
            "Return whether the primary cursor is at the start of its region."
            "(%backward? cx)")

(%document! "%no-region"
            "internal"
            "cx"
            "Say that the mark is not set, so there is no region."
            "(%no-region cx)")

(%document! "%blank?"
            "internal"
            "text"
            "Return whether a text is only white space."
            "(%blank? \"  \")")

(%document! "%kill-toward"
            "internal"
            "cx ranges forward"
            "Kill the ranges, going forward from the cursors if forward is true and back if not. With nothing in any of them, say which end of the text that is."
            "(%kill-toward cx (list (list 0 (next-grapheme cx 0))) #t)")

(%document! "%kill-words"
            "internal"
            "cx count"
            "Kill that many words from each cursor, back if the count is negative."
            "(%kill-words cx 1)")

(%document! "%character-end"
            "internal"
            "cx position"
            "Return where the character after a position ends, counting a carriage return before a line break as a character of its own."
            "(%character-end cx 0)")

(%document! "%characters"
            "internal"
            "cx position"
            "Return the two characters to swap at a position, as the start and end of each: those either side of it, or at the end of a line the two before it. At the start of the buffer, return the position the cursor goes to."
            "(%characters cx 0)")

(%document! "%words"
            "internal"
            "cx position"
            "Return the two words to swap at a position, as the start and end of each. Without two words, return the position."
            "(%words cx 0)")

(%document! "%transpose"
            "internal"
            "cx pieces complaint"
            "At each cursor swap the two ranges that the procedure pieces, such as %characters or %words, finds there, and put the cursor after the second. Say the complaint if one finds nothing and none swaps."
            "(%transpose cx %characters \"Nothing to swap\")")

(%document! "%upcase"
            "internal"
            "cx text"
            "Return a text in upper case."
            "(%upcase cx \"word\")")

(%document! "%downcase"
            "internal"
            "cx text"
            "Return a text in lower case."
            "(%downcase cx \"Word\")")

(%document! "%recase-words"
            "internal"
            "cx recase"
            "Change with the procedure recase, such as %upcase, the text from each cursor to the end of the word after it, and move the cursor there."
            "(%recase-words cx %upcase)")

(%document! "%after-recasing"
            "internal"
            "cx recase changes position"
            "Return where a position is once ranges have been changed by the procedure recase. Each change is a start, an end and how many bytes longer the range becomes, in order."
            "(%after-recasing cx %upcase (list (list 0 (next-grapheme cx 0) 0)) 0)")

(%document! "%recase-region"
            "internal"
            "cx recase"
            "Change the text of the region with the procedure recase, or say that there is no region."
            "(%recase-region cx %upcase)")

(%document! "%without"
            "internal"
            "name names"
            "Return a list of names without those equal to name."
            "(%without \"b\" (list \"a\" \"b\"))")

(%document! "%first-of"
            "internal"
            "names count"
            "Return the first count of a list, or all of it if it is shorter."
            "(%first-of (list \"a\" \"b\") 1)")

(%document! "%annotated"
            "internal"
            "cx command"
            "Return the candidate M-x offers for a command, given as command-list gives it."
            "(%annotated cx (list \"undo\" \"Undo.\"))")

(%document! "%command-menu"
            "internal"
            "cx"
            "Return the candidates M-x offers: the commands chosen lately first, those of what is off last."
            "(%command-menu cx)")

(%document! "%open-place-typed!"
            "internal"
            "cx text"
            "Open the remote name that a place typed stands for (ssh:user@host[:port], remote:NAME, or a file prompt's /ssh:user@host), in that machine's workspace (made the first time and named after the host kept, else user@host), or say why it names no machine, and return #t; return #f for any other text, which is a name of its own. M-x, find-file and project-switch-project use it."
            "(%open-place-typed! cx \"/tmp/not-a-machine\")")

(%document! "%workspace-for!"
            "internal"
            "cx name root"
            "Go to the workspace whose directory is root, or make one of the name for it, once the command ends. Return #t when one was made."
            "(%workspace-for! cx \"notes\" \"/tmp/\")")

(%document! "%remote-candidates"
            "internal"
            ""
            "Return the hosts kept by name as prompt candidates, remote:NAME with how each is reached."
            "(%remote-candidates)")

(%document! "%off?"
            "internal"
            "cx command"
            "Return whether a command, given as command-list gives it, is of a way of editing that is off."
            "(%off? cx (list \"evil-comment\" \"Comment.\"))")

(%document! "%scale-text!"
            "internal"
            "cx to"
            "Set the text scale to a number of steps, held within bounds, and say what it is."
            "(%scale-text! cx 0)")

(%document! "%ask-buffer"
            "internal"
            "cx label command"
            "Ask which buffer to show, offering the others first, and run the command of a name with the answer."
            "(%ask-buffer cx \"Switch to buffer: \" \"switch-to-buffer\")")

(%document! "%buffer-annotated"
            "internal"
            "cx name"
            "Return the candidate offered for a buffer of this name."
            "(%buffer-annotated cx \"*scratch*\")")

(%document! "%dired-want!"
            "internal"
            "cx"
            "Have the directory this session opens next shown as a listing, whatever the setting directory-view says."
            "(%dired-want! cx)")

(%document! "%dired-wanted?"
            "internal"
            "cx"
            "Return whether %dired-want! was called for this session, and forget that it was."
            "(%dired-wanted? cx)")

(%document! "%explorer-directory"
            "internal"
            "cx"
            "Return the folder at the cursor of the explorer, or #f in any other buffer."
            "(%explorer-directory cx)")

(%document! "%leave-explorer!"
            "internal"
            "cx"
            "Move to another window if the buffer is the explorer."
            "(%leave-explorer! cx)")

(%document! "%dired-put-away!"
            "internal"
            "cx"
            "Close *file changes*, once what it listed is done with."
            "(%dired-put-away! cx)")

(%document! "%explorer-set"
            "internal"
            "names"
            "Return a hash holding each of the names."
            "(%explorer-set (list \"a\"))")

(%document! "%forget-listing"
            "internal"
            "number"
            "Let go of a listing of a directory that will not be used. A number that is none does nothing."
            "(%forget-listing 0)")

(%document! "%zed-faces"
            "internal"
            ""
            "Which of Zed's colours each face takes when a theme is imported."
            "(length %zed-faces)")

(%document! "%zed-get"
            "internal"
            "object name"
            "Return the value under a name in an object read from JSON, or #f if there is none or it is null."
            "(%zed-get (string->jsexpr \"{}\") \"name\")")

(%document! "%zed-line"
            "internal"
            "text"
            "Write a text so that it fits in one line of a comment."
            "(%zed-line \"a\\nb\")")

(%document! "%zed-name"
            "internal"
            "text"
            "Write a theme's name from its letters and digits, with dashes between the words."
            "(%zed-name \"One Dark\")")

(%document! "%zed-hex-digits"
            "internal"
            "text"
            "Return the number each character stands for in base 16, or #f for one that stands for none."
            "(%zed-hex-digits \"1f\")")

(%document! "%zed-colour"
            "internal"
            "text"
            "Return the red, green, blue and opacity of a colour written #rrggbb or #rrggbbaa, or #f."
            "(%zed-colour \"#ff000080\")")

(%document! "%zed-two-digits"
            "internal"
            "number"
            "Write a number below 256 as two digits of base 16."
            "(%zed-two-digits 7)")

(%document! "%zed-over"
            "internal"
            "text under"
            "Return a colour mixed with the one under it as far as it is not opaque, or #f if it is none or cannot be seen."
            "(%zed-over \"#ffffff80\" \"#000000\")")

(%document! "%zed-lookup"
            "internal"
            "style name"
            "Return what a theme of Zed's says under a name of %zed-faces, and the syntax entry it came from."
            "(%zed-lookup (hash) \"syntax.keyword\")")

(%document! "%zed-face"
            "internal"
            "style background face"
            "Return the line of code for a face imported from a theme of Zed's, or #f."
            "(%zed-face (hash) \"#000000\" (car %zed-faces))")

(%document! "%zed-unused"
            "internal"
            "style"
            "Return the names in a theme of Zed's style that no face takes."
            "(%zed-unused (hash))")

(%document! "%zed-listed"
            "internal"
            "names"
            "Write names as comment lines."
            "(%zed-listed (list \"border.focused\"))")

(%document! "%zed-theme"
            "internal"
            "theme"
            "Write one theme of a Zed theme file as lines of Scheme."
            "(%zed-theme (string->jsexpr \"{\\\"name\\\": \\\"A\\\", \\\"style\\\": {}}\"))")

(%document! "%zed-import"
            "internal"
            "text"
            "Return the Scheme that defines the themes of a Zed theme file."
            "(%zed-import \"{\\\"themes\\\": [{\\\"name\\\": \\\"A\\\", \\\"style\\\": {}}]}\")")

(%document! "%comment-sides"
            "internal"
            "cx"
            "Return what comes before and after the %s of the buffer's comment-string, or #f if it has no comment syntax."
            "(%comment-sides cx)")

(%document! "%lines-between"
            "internal"
            "first last"
            "Return the numbers of the lines from the first to the last."
            "(%lines-between 0 2)")

(%document! "%comment-lines"
            "internal"
            "cx"
            "Return the numbers of the lines toggle-comment is for: those the argument counts, those of the region, or those of the cursors."
            "(%comment-lines cx)")

(%document! "%indentation-length"
            "internal"
            "text"
            "Return how many characters of white space a text begins with."
            "(%indentation-length \"  a\")")

(%document! "%toggle-comments"
            "internal"
            "cx lines before after"
            "Take the comment off the lines of those numbers if each is one, and otherwise make each one."
            "(%toggle-comments cx (list 0) \";; \" \"\")")

(%document! "%language-mode"
            "internal"
            "name title grammar comment files"
            "Define the major mode of a language, with its grammar, how its comments are written and the names of its files."
            "(%language-mode \"sql-mode\" \"SQL\" \"\" \"-- %s\" (list \"*.sql\"))")

(%document! "%note-origin!"
            "internal"
            "kind name"
            "Keep who declared a mode, server, debugger or grammar: vyne, helix or yours, as %origin then says."
            "(%note-origin! \"server\" \"zls\")")

(%document! "%health-facts"
            "internal"
            "servers choices"
            "Return the rows that vyne health and language-health are written from, given what language-servers and language-server-choices say."
            "(%health-facts (list) (list))")

(%document! "%health-grammar-names"
            "internal"
            "asked declared"
            "Return the names of the grammars the modes ask for and of those declared, each once."
            "(%health-grammar-names (list \"c\") (list \"zig\"))")

(%document! "%health-report"
            "internal"
            "rows"
            "Return the text of language-health for the rows %health-facts gives, looking for each program."
            "(%health-report (list))")

(%document! "%grammar-directory"
            "internal"
            ""
            "Return where grammars of your own are built."
            "(%grammar-directory)")

(%document! "%install-beside"
            "internal"
            "cx name source"
            "Build a grammar from its source in a task, which says when it is there."
            "(lambda () (%install-beside cx \"zig\" (list \"/tmp/tree-sitter-zig\" \"\" \"\")))")

(%document! "%install-wanted-grammars"
            "internal"
            "cx"
            "Build the declared grammars that have not been built, each once."
            "(%install-wanted-grammars cx)")

(%document! "%labelled-symbols"
            "internal"
            "symbols"
            "Return each symbol with the text that offers it in imenu."
            "(%labelled-symbols (list))")

(%document! "%symbol-preview"
            "internal"
            "cx symbol"
            "Return the first lines of a symbol and where they begin."
            "(%symbol-preview cx (list \"a\" \"fn\" 0 0 1 0))")

(%document! "%symbol-candidate"
            "internal"
            "cx entry grouped"
            "Return the candidate imenu offers for a symbol, narrowed to by its kind, and under a heading of it if grouped."
            "(%symbol-candidate cx (list \"a\" (list \"a\" \"fn\" 0 0 1 0)) #f)")

(%document! "%syntax-move"
            "internal"
            "cx position"
            "Move to a position, extending the selection if the mark is active."
            "(%syntax-move cx 0)")

(%document! "%buffer-symbols"
            "internal"
            "cx data"
            "Return the labelled symbols of the buffer, a language server's if the data holds any and else the grammar's, or #f if it has neither."
            "(%buffer-symbols cx (list))")

(%document! "%no-symbols"
            "internal"
            "data"
            "Return why a buffer has no symbols to choose among, given what a language server answered."
            "(%no-symbols (list \"failed\" \"no language server is running\"))")

(%document! "%project-place"
            "internal"
            "cx answer"
            "Return the place that a symbol found in the project reads as, a list of its path, line and column, or #f if the text does not read as one."
            "(%project-place cx \"main  src/a.rs:3:4\")")

(%document! "%told-symbols"
            "internal"
            "data"
            "Return the symbols in a language server's answer, as %syntax-symbols gives them but each starting where its name does, or none if it is not such an answer."
            "(%told-symbols (list \"symbols\" \"a\" \"function\" \"0\" \"0\" \"1\" \"0\"))")

(%document! "%choose-symbol"
            "internal"
            "cx answer data"
            "Go to the symbol named by the answer, or ask which of the symbols to go to."
            "(%choose-symbol cx #f (list))")

(%document! "%syntax-head"
            "internal"
            "cx"
            "Return where the primary cursor is."
            "(%syntax-head cx)")

(%document! "%syntax-go"
            "internal"
            "cx name backward"
            "Move to the next part of a name, or to the previous one."
            "(%syntax-go cx \"function\" #f)")

(%document! "%syntax-motion"
            "internal"
            "command name backward keys"
            "Define a command that moves between the parts of a name, and bind it."
            "(lambda () (%syntax-motion \"next-string\" \"string\" #f \"M-g s\"))")

(%document! "%with-name"
            "internal"
            "cx command label names use"
            "Ask for one of the names, then call a procedure with it."
            "(%with-name cx \"imenu\" \"Name: \" (list \"a\") (lambda (name) name))")

(%document! "%syntax-capture-motion"
            "internal"
            "command backward keys"
            "Define a command that moves between the parts of a chosen name, and bind it."
            "(lambda () (%syntax-capture-motion \"next-part\" #f \"M-g p\"))")

(%document! "%syntax-select"
            "internal"
            "cx name inner"
            "Select the part of a name at the cursor or else the next, or what is within it."
            "(%syntax-select cx \"function\" #f)")

(%document! "%syntax-selecting"
            "internal"
            "name inner keys"
            "Define a command that selects the part of a name, and bind it."
            "(lambda () (%syntax-selecting \"string\" #f \"M-s a s\"))")

(%document! "%syntax-selecting-named"
            "internal"
            "command inner keys"
            "Define a command that selects a part chosen by name, and bind it."
            "(lambda () (%syntax-selecting-named \"select-part\" #f \"M-s a p\"))")

(%document! "%expanded"
            "internal"
            "cx range"
            "Return a selection grown to the part of the syntax around it."
            "(%expanded cx (list 0 0))")

(%document! "%marked-root"
            "internal"
            "path markers added"
            "Return the nearest directory, from an absolute path up, that version control or a .vyne-project file is in or that is among the roots added, or else that holds one of the markers, or #f."
            "(%marked-root \"/home/ada/notes.txt\" (list \"Cargo.toml\") (list))")

(%document! "%new-listing!"
            "internal"
            ""
            "Return a number for a listing of a project that is yet to be made."
            "(%new-listing!)")

(%document! "%project-matches"
            "internal"
            "number root directories input style limit"
            "Return up to limit of a project's files, or its directories if so asked, that match an input in a style, then how many match and whether there were files not listed. The project is listed the first time its number is asked."
            "(lambda () (%project-matches (%new-listing!) \"/home/ada/work\" #f \"\" \"words\" 10))")

(%document! "%project-grep"
            "internal"
            "root text options limit"
            "Search the files of the project at a root for a text at once, as project-search! does, for up to limit matches or what is found in 400 milliseconds, and return them as lists of strings: the file's path from the root, its line counted from one, the bytes into the line that the match starts and ends at, and the line. Open buffers are not searched. For a prompt's source, which has no command to ask beside."
            "(lambda () (%project-grep \"/home/ada/work\" \"TODO\" (list) 50))")

(%document! "%reload-count"
            "internal"
            "n one many"
            "Say a number with the noun it counts, one for 1 and many for any other: (%reload-count 2 \"view\" \"views\") is \"2 views\". For the message reload-all-views ends with."
            "(%reload-count 2 \"view\" \"views\")")

(%document! "%reload-message"
            "internal"
            "cx"
            "Say what reload-all-views did, from the counts it kept: the views and files reloaded and the files left because they have unsaved changes."
            "(%reload-message cx)")

(%document! "%reload-here!"
            "internal"
            "cx"
            "Run the reload command of the buffer the window shows, if its mode has one, and count the view as reloaded."
            "(%reload-here! cx)")

(%document! "%git-directory"
            "internal"
            "path"
            "Return where the repository the directory at a full path is in keeps itself, or #f if it is in none."
            "(%git-directory \"/home/ada/work\")")

(%document! "%default-state-directory"
            "internal"
            ""
            "Return the directory of Vyne's state, or an empty string."
            "(%default-state-directory)")

(%document! "%kept-projects"
            "internal"
            "directory"
            "Return the roots kept in a directory, in order; none for a directory that is not a whole path."
            "(%kept-projects \"\")")

(%document! "%keep-projects!"
            "internal"
            "directory roots"
            "Keep these roots in a directory, in place of those kept there."
            "(lambda () (%keep-projects! \"/tmp/vyne\" (list \"/tmp\")))")

(%document! "%added-projects"
            "internal"
            "directory"
            "Return the roots added by hand that are kept in a directory; none for a directory that is not a whole path."
            "(%added-projects \"\")")

(%document! "%add-project!"
            "internal"
            "directory path"
            "Keep the directory at a whole path among the roots added by hand in a directory, and return it as a root, without a / at its end. A path that is not a directory there is an error."
            "(lambda () (%add-project! \"/tmp/vyne\" \"/tmp\"))")

(%document! "%drop-added-project!"
            "internal"
            "directory root"
            "Take a root out of those added by hand that are kept in a directory."
            "(lambda () (%drop-added-project! \"/tmp/vyne\" \"/tmp\"))")

(%document! "%kept-bookmarks"
            "internal"
            "directory list"
            "Return the bookmarks of a list kept in a directory, each a name, a path, a line, the bytes into it and the text that was about the line."
            "(%kept-bookmarks \"\" \"bookmarks\")")

(%document! "%change-bookmarks!"
            "internal"
            "directory list gone new"
            "Take from a list of bookmarks kept in a directory those of the names gone and of the names of the new, and put the new first, with no other server changing them meanwhile. Return #f, writing nothing, if that changes nothing."
            "(lambda () (%change-bookmarks! \"/tmp/vyne\" \"bookmarks\" (list) (list (list \"a\" \"/tmp/a\" \"1\" \"0\" \"\"))))")

(%document! "%follow-bookmarks!"
            "internal"
            "directory changes"
            "Have the bookmarks of every list kept in a directory follow files renamed, and those in a directory renamed. Each change is a list of the path that was and the path that is, either empty, as take-file-changes returns them."
            "(%follow-bookmarks! \"\" (list (list \"/tmp/a\" \"/tmp/b\")))")

(%document! "%files-changed!"
            "internal"
            "cx changes"
            "After files were changed, list again the open listings of their folders, tell the language servers of it and have bookmarks follow those renamed."
            "(%files-changed! cx (take-file-changes))")

(%document! "%rename-bookmark!"
            "internal"
            "directory list old new"
            "Give a bookmark of a list kept in a directory another name, in its place. Return #f, writing nothing, if there is none of the old name or one of the new."
            "(lambda () (%rename-bookmark! \"/tmp/vyne\" \"bookmarks\" \"a\" \"b\"))")

(%document! "%put-pieces!"
            "internal"
            "cx pieces"
            "Put a piece of text in place of what is selected at each cursor, with the marks where the pieces begin and the cursors after them. There are as many pieces as cursors."
            "(%put-pieces! cx (list \"one\"))")

(%document! "%yank-kill"
            "internal"
            "cx back"
            "Insert the kill so many before the latest at every cursor."
            "(%yank-kill cx 0)")

(%document! "%kill-whole"
            "internal"
            "cx back"
            "Return the whole of the kill so many before the latest, as one string."
            "(lambda (cx) (%kill-whole cx 0))")

(%document! "%kill-choices"
            "internal"
            "texts"
            "Return a prompt's candidates for some killed texts, each numbered, on one line, with the whole text as its preview."
            "(%kill-choices (list \"one\" \"two\"))")

(%document! "%file-there?"
            "internal"
            "path"
            "Return whether there is a file or a directory at a path."
            "(%file-there? \"/nowhere\")")

(%document! "%project-settings-text"
            "internal"
            "root"
            "Return what the .vyne-settings file of a root holds, or #f if there is none."
            "(%project-settings-text \"/nowhere\")")

(%document! "%read-settings"
            "internal"
            "text"
            "Return the settings a settings file's text names, each a list of a name and a value. Nothing in it is evaluated."
            "(%read-settings \"line-numbers off\")")

(%document! "%settings-trusted?"
            "internal"
            "directory root held"
            "Whether settings that hold this have been agreed to for the root."
            "(%settings-trusted? \"\" \"/tmp\" \"line-numbers off\")")

(%document! "%trust-settings!"
            "internal"
            "directory root held"
            "Agree to the settings of a root for as long as its file holds this."
            "(lambda () (%trust-settings! \"/tmp/vyne\" \"/tmp\" \"line-numbers off\"))")

(%document! "%tools-trusted?"
            "internal"
            "directory root"
            "Whether the tools a project configures may be run."
            "(%tools-trusted? \"\" \"/tmp\")")

(%document! "%trust-tools!"
            "internal"
            "directory root trusted"
            "Keep whether the tools a project configures may be run."
            "(lambda () (%trust-tools! \"/tmp/vyne\" \"/tmp\" #t))")

(%document! "%distrust-settings!"
            "internal"
            "directory root"
            "Agree no longer to any settings of a root."
            "(lambda () (%distrust-settings! \"/tmp/vyne\" \"/tmp\"))")

(%document! "%project-entry"
            "internal"
            "entries name"
            "Return the one of a list of lists that begins with a name, or #f."
            "(%project-entry (list (list \"a\" 1)) \"a\")")

(%document! "%project-markers"
            "internal"
            ""
            "Return the names the project-markers setting holds."
            "(%project-markers)")

(%document! "%without-slash"
            "internal"
            "path"
            "Return a directory's path without a / at its end, but for the root of all."
            "(%without-slash \"/tmp/\")")

(%document! "%project-path"
            "internal"
            "root name"
            "Return the path of a name within a directory; a whole path is itself."
            "(%project-path \"/tmp\" \"notes.txt\")")

(%document! "%buffer-place"
            "internal"
            "cx name"
            "Return the file of the buffer of a name, or the directory it lists, or #f."
            "(%buffer-place cx \"*scratch*\")")

(%document! "%popup-to"
            "internal"
            "name place where key"
            "Define the command that has the popup come up in a place, and bind it."
            "(lambda () (%popup-to \"popup-to-left\" \"left\" \"at the left edge\" \"C-x w H\"))")

(%document! "%project-data"
            "internal"
            "directory root name"
            "Return the text kept for a project under a name in the state directory, or #f."
            "(%project-data \"/tmp\" \"/p\" \"a\")")

(%document! "%project-data-keys"
            "internal"
            "directory root"
            "Return the names kept for a project in the state directory."
            "(%project-data-keys \"/tmp\" \"/p\")")

(%document! "%project-data-set!"
            "internal"
            "directory root name text"
            "Keep text for a project under a name in the state directory."
            "(%project-data-set! \"/tmp\" \"/p\" \"a\" \"b\")")

(%document! "%project-data-remove!"
            "internal"
            "directory root name"
            "Take away what is kept for a project under a name."
            "(%project-data-remove! \"/tmp\" \"/p\" \"a\")")

(%document! "%project-data-drop!"
            "internal"
            "directory root"
            "Take away everything kept for a project."
            "(%project-data-drop! \"/tmp\" \"/p\")")

(%document! "%project-key"
            "internal"
            "root"
            "Return a root as the key of what is kept for the project: without a / at its end."
            "(%project-key \"/p/\")")

(%document! "%project-state"
            "internal"
            ""
            "Return the directory known projects are kept in."
            "(%project-state)")

(%document! "%projects-but"
            "internal"
            "root known"
            "Return the roots but for one."
            "(%projects-but \"/tmp\" (list \"/tmp\" \"/srv\"))")

(%document! "%project-candidates"
            "internal"
            "found kind"
            "Return what %project-matches found as a prompt's candidates of a kind, the first saying if not all are shown."
            "(%project-candidates (list (list \"a\") 2 #f) \"file\")")

(%document! "%project-source"
            "internal"
            "cx root directories"
            "Return the source of a prompt for a project's files, or its directories."
            "(%project-source cx \"/home/ada/work\" #f)")

(%document! "%ask-project-path"
            "internal"
            "cx root label command directories"
            "Ask for a file or directory of a project, for a command that is given the root as its data."
            "(lambda () (%ask-project-path cx \"/tmp\" \"Find in \" \"project-find-file\" #f))")

(%document! "%ask-project-file"
            "internal"
            "cx root"
            "Ask for a file of a project to open."
            "(lambda () (%ask-project-file cx \"/tmp\"))")

(%document! "%ask-project-directory"
            "internal"
            "cx root"
            "Ask for a directory of a project to list."
            "(lambda () (%ask-project-directory cx \"/tmp\"))")

(%document! "%ask-project-buffer"
            "internal"
            "cx root"
            "Ask for a buffer of a project to show, or say there is none."
            "(lambda () (%ask-project-buffer cx \"/tmp\"))")

(%document! "%project-show-dired"
            "internal"
            "cx root"
            "List a directory, beside the explorer if you are in it."
            "(lambda () (%project-show-dired cx \"/tmp\"))")

(%document! "%ask-project-kill"
            "internal"
            "cx root"
            "Ask whether to close a project's buffers."
            "(lambda () (%ask-project-kill cx \"/tmp\"))")

(%document! "%project-kill"
            "internal"
            "cx root"
            "Close a project's buffers, keeping those with unsaved changes."
            "(lambda () (%project-kill cx \"/tmp\"))")

(%document! "%in-project"
            "internal"
            "cx procedure"
            "Call a procedure with the context and the current project's root, or say there is no project."
            "(lambda () (%in-project cx %ask-project-file))")

(%document! "%known-candidates"
            "internal"
            "known"
            "Return the known projects as a prompt's candidates."
            "(%known-candidates (list \"/tmp\"))")

(%document! "%project-settings-drop!"
            "internal"
            "root"
            "Take back the settings a project gave."
            "(%project-settings-drop! \"/nowhere\")")

(%document! "%project-set!"
            "internal"
            "cx root name value"
            "Give a setting a value in a project's files, and return whether it could be, saying why not."
            "(lambda () (%project-set! cx \"/tmp\" \"line-numbers\" \"off\"))")

(%document! "%project-settings-apply!"
            "internal"
            "cx root held"
            "Give the settings a settings file's text names to the files of a root, in place of those it gave before."
            "(lambda () (%project-settings-apply! cx \"/tmp\" \"line-numbers off\"))")

(%document! "%ask-project-settings"
            "internal"
            "cx root held"
            "Ask whether to apply a project's settings, showing the file."
            "(lambda () (%ask-project-settings cx \"/tmp\" \"line-numbers off\"))")

(%document! "%project-check-settings!"
            "internal"
            "cx root again"
            "Bring a project's settings to what its file holds, asking first unless that has been agreed to; with again true, ask about what was declined too."
            "(%project-check-settings! cx \"/nowhere\" #f)")

(%document! "%project-settings-answered"
            "internal"
            "cx answer root held"
            "Act on the answer to whether to apply a project's settings."
            "(%project-settings-answered cx \"no\" \"/tmp\" \"\")")

(%document! "%project-file-opened"
            "internal"
            "cx"
            "Remember the project of the file just opened and bring its settings."
            "(lambda () (%project-file-opened cx))")

(%document! "%ask-another-project"
            "internal"
            "cx"
            "Ask for the path of a project that is not among those known."
            "(lambda () (%ask-another-project cx))")

(%document! "%ask-project-command"
            "internal"
            "cx root"
            "Remember a project and ask what to do in it."
            "(lambda () (%ask-project-command cx \"/tmp\"))")

(%document! "%form-reached!"
            "internal"
            "number"
            "Note that the form of this number, counted from 0, of the user's file being run has begun, so that one that fails can be named."
            "(lambda () (%form-reached! 0))")

(%document! "%declare-segment!"
            "internal"
            "name line right priority"
            "Declare a segment of the \"status\", \"tab\" or \"workspace\" line, at the right end if right is #t."
            "(lambda () (%declare-segment! \"words\" \"status\" #t 5))")

(%document! "%segment-only!"
            "internal"
            "name style"
            "Keep one of Vyne's own segments to the status line of one style, \"nano\" or \"classic\". A segment a script declares stands in both."
            "(lambda () (%segment-only! \"project\" \"classic\"))")

(%document! "%define-segment!"
            "internal"
            "function line name side priority procedure"
            "Declare a segment of a line for define-status-segment! and its like. The procedure is a list of one, or empty."
            "(lambda () (%define-segment! \"define-tab-segment!\" \"tab\" \"words\" 'right 5 (list)))")

(%document! "%remove-segment!"
            "internal"
            "name"
            "Take a declared segment off its line."
            "(lambda () (%remove-segment! \"words\"))")

(%document! "%spans?"
            "internal"
            "said"
            "Return whether what a segment's procedure said is a list of spans: each a list of a string and perhaps the name of a face."
            "(%spans? (list (list \"3\" 'error) (list \" words\")))")

(%document! "%segment-text"
            "internal"
            "name procedure cx"
            "Return what the procedure of the segment of a name says, or words that it failed."
            "(lambda () (%segment-text \"words\" (lambda (cx) \"3 words\") cx))")

(%document! "%declare-language-server!"
            "internal"
            "name command modes roots files options"
            "Declare a language server: see define-language-server!."
            "(lambda () (%declare-language-server! \"zls\" (list \"zls\") (list (list \"zig-mode\" \"zig\")) (list) \"\" \"\"))")

(%document! "%override-language-server-settings!"
            "languages"
            "name settings"
            "Tell the core what is set over a declared language server's settings: see override-language-server-settings!."
            "(lambda () (%override-language-server-settings! \"gopls\" \"\"))")

(%document! "%set-language-server-trace!"
            "languages"
            "name level"
            "Tell the core how much a declared language server is to report of its working: see set-language-server-trace!."
            "(lambda () (%set-language-server-trace! \"gopls\" \"\"))")

(%document! "%disable-language-server-features!"
            "languages"
            "name features"
            "Tell the core what a declared language server goes without: see disable-language-server-features!."
            "(lambda () (%disable-language-server-features! \"gopls\" (list)))")

(%document! "%declare-language-server-group!"
            "languages"
            "name servers"
            "Tell the core which declared language servers are alternatives for one language: see define-language-server-group!."
            "(lambda () (%declare-language-server-group! \"python\" (list \"ty\" \"pyright\")))")

(%document! "%set-language-server-settings!"
            "languages"
            "name settings"
            "Tell the core what is set for a declared language server: see set-language-server-settings!."
            "(lambda () (%set-language-server-settings! \"gopls\" \"\"))")

(%document! "%forward-server-requests!"
            "internal"
            "name notification partner command reply"
            "Have another server answer what a declared one cannot: see forward-server-requests!."
            "(lambda () (%forward-server-requests! \"vue\" \"x/request\" \"typescript-vue\" \"run\" \"x/response\"))")

(%document! "%choose-lens"
            "internal"
            "cx data"
            "Run the code lens on the cursor's line, or on the line the data names, asking which if there are several."
            "(%choose-lens cx (list))")

(%document! "%choose-place"
            "internal"
            "cx command data none"
            "Go to the only place that the data of a language server's answer names, or ask the command to choose among several, or say none."
            "(%choose-place cx \"find-references\" (list \"places\") \"No references found\")")

(%document! "%to-diagnostic"
            "internal"
            "cx found later?"
            "Go to the first of these diagnostics that is past the cursor as later? has it, or round to the first, and show it."
            "(%to-diagnostic cx (diagnostics cx) >)")

(%document! "%diagnostic-line"
            "internal"
            "one"
            "Return a diagnostic on one line: how bad it is and the first line of what it says."
            "(%diagnostic-line (list 0 1 \"error\" \"no\" \"\" \"\"))")

(%document! "%show-told"
            "internal"
            "cx told"
            "Show what a language server says: all of it in the *documentation* buffer and its first line below the windows."
            "(%show-told cx \"a function\")")

(%document! "%here"
            "internal"
            "cx"
            "Return where the cursor is: the buffer's path or #f, the line counted from one and the bytes into it."
            "(%here cx)")

(%document! "%go-to-found"
            "internal"
            "cx place"
            "Go to a place a language server named, opening a library's file read-only if read-only-libraries says so."
            "(%go-to-found cx (list \"/etc/hosts\" 1 0))")

(%document! "%go-to-place"
            "internal"
            "cx place"
            "Go to a place, a list of a path, line and column, keeping where the cursor was for go-back."
            "(%go-to-place cx (list \"/etc/hosts\" 1 0))")

(%document! "%run-tool"
            "internal"
            "words directory file input seconds"
            "Run a program, without a shell, in a directory with the input given it, ending it and all it started after the seconds, and return its exit code, what it printed and the end of what it complained of, as strings. {file} in a word is the file and the word {edition} the Rust edition there. It waits, so call it in a task or beside typing."
            "(lambda () (%run-tool (list \"cat\") \"/tmp\" \"/tmp/a\" \"text\" 5))")

(%document! "%lint-lines"
            "internal"
            "pattern printed"
            "Return, for each line of what a linter printed that a regular expression fits, the line of the output from zero and the expression's first four groups."
            "(%lint-lines \"^(\\\\d+):(\\\\d+): (\\\\w+): (.*)$\" \"1:2: warning: odd\")")

(%document! "%tool-found?"
            "internal"
            "program"
            "Return whether a program is on the path, or for a name with a / is a file."
            "(%tool-found? \"sh\")")

(%document! "%outside-grant"
            "internal"
            "name permissions"
            "Return a list of token and the new token of a grant of the permissions, written as read edit run eval, to the program of the name, or of error and why not."
            "(%outside-grant \"agent\" \"read\")")

(%document! "%outside-revoke"
            "internal"
            "name"
            "Return what came of taking back the access of the program of the name."
            "(%outside-revoke \"agent\")")

(%document! "%outside-grants"
            "internal"
            ""
            "Return the programs granted access, each a list of its name and its permissions."
            "(%outside-grants)")

(%document! "%tags"
            "internal"
            "directory name"
            "Return the places the nearest tags file at or above a directory gives a name, as lists of strings: the file, its line counted from one and what the line reads. None if there is no tags file."
            "(%tags \"/tmp\" \"main\")")

(%document! "%show-place"
            "internal"
            "cx place"
            "Show a place, a list of a path, line and column."
            "(%show-place cx (list \"/etc/hosts\" 1 0))")

(%document! "%offers"
            "internal"
            "strings"
            "Return what is offered in the strings of a language server's answer, each a list of its title, number, kind and note."
            "(%offers (list \"3\" \"Fix it\" \"fix\" \"preferred\"))")

(%document! "%offer-candidate"
            "internal"
            "offer"
            "Return the candidate a menu lists an offer of a language server as: under a heading for its kind, with its note."
            "(%offer-candidate (list \"Fix it\" 3 \"fix\" \"preferred\"))")

(%document! "%places"
            "internal"
            "strings"
            "Return the places in the strings of a language server's answer, each a list of path, line, column and what the line reads."
            "(%places (list \"/etc/hosts\" \"1\" \"0\" \"x\"))")

(%document! "%place-label"
            "internal"
            "cx place"
            "Return what a place is offered as."
            "(%place-label cx (list \"/etc/hosts\" 1 0 \"x\"))")

(%document! "%place-where"
            "internal"
            "cx place"
            "Return where a place is, from the project's root if it is under that, with its line and column."
            "(%place-where cx (list \"/etc/hosts\" 1 0 \"x\"))")

(%document! "%place-labels"
            "internal"
            "cx places"
            "Return what each place is offered as when one of several is to be gone to: where it is, then what it reads there, the lines begun at one column."
            "(%place-labels cx (list (list \"/etc/hosts\" 1 0 \"x\")))")

(%document! "%going"
            "internal"
            "question command none"
            "Return what a command does that asks a language server for places, goes to the only one and has one chosen of several. None is said if there is none."
            "(%going \"definition\" \"go-to-definition\" \"No definition found\")")

(%document! "%package-safe?"
            "internal"
            ""
            "Return whether this is a safe start, in which no package is loaded."
            "(%package-safe?)")

(%document! "%packages-loaded"
            "internal"
            ""
            "Return the names of the packages loaded: see loaded-packages."
            "(%packages-loaded)")

(%document! "%package-lock"
            "internal"
            ""
            "Return the lines of packages.lock, each as a list of the name, on or off, the commit, the address and the branch or tag followed, with - for none. Empty where no packages are kept."
            "(%package-lock)")

(%document! "%package-status"
            "internal"
            ""
            "As %package-lock, with the packages that come with Vyne, and for each also how it stands and then the names it requires."
            "(%package-status)")

(%document! "%package-updates"
            "internal"
            ""
            "Fetch the branch or tag each locked package with an address follows, and return a line for each that has a newer commit, \"update\", the name and the commit, or that wants another API than this Vyne has, \"blocked\", the name and why. Nothing of a package is run. It can take minutes: call it in a task."
            "(lambda () (%package-updates))")

(%document! "%package-write-lock!"
            "internal"
            "rows"
            "Write packages.lock to hold the rows given, each as %package-lock returns them, keeping what it held for %package-rollback!, and remove the checkouts neither names. Writing what it holds already changes nothing."
            "(lambda () (%package-write-lock! (%package-lock)))")

(%document! "%package-rollback!"
            "internal"
            ""
            "Put packages.lock back as it was before its last change and keep what it held. Return #f if there is nothing to go back to."
            "(lambda () (%package-rollback!))")

(%document! "%package-fetch!"
            "internal"
            "name address track commit"
            "Fetch a package into the store: the commit given, else the newest of the branch or tag, else of the default branch, with - for none of either. Return the commit followed by each requirement as a name, an address and a branch. Nothing of the package is run. It can take minutes: call it in a task."
            "(lambda () (%package-fetch! \"words\" \"https://example.com/words.git\" \"-\" \"-\"))")

(%document! "%package-loading!"
            "internal"
            "name"
            "Say which package's file is being loaded, so that what it adds with define-command and add-hook! is noted, or #f for none."
            "(%package-loading! #f)")

(%document! "%package-note!"
            "internal"
            "undo"
            "While a package loads, keep a procedure of no arguments that takes back something it added. Otherwise do nothing."
            "(%package-note! (lambda () #f))")

(%document! "%package-take-back!"
            "internal"
            "name"
            "Take back the commands and hooks the package of a name added, the latest first."
            "(%package-take-back! \"words\")")

(%document! "%package-when"
            "internal"
            ""
            "Return what to say of when a change to packages.lock takes effect: nothing, or in safe start that it is at the next normal start."
            "(%package-when)")

(%document! "%package-needing"
            "internal"
            "name status"
            "Return the names of the packages that are on and require the one of a name, given what %package-status returns."
            "(%package-needing \"words\" (%package-status))")
