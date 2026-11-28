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

(%document! "%define-theme!"
            "internal"
            "name appearance faces"
            "Give the core a theme: see define-theme."
            "(%define-theme! \"plain\" \"dark\" (list (list \"text\" \"foreground\" \"#ffffff\")))")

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

(%document! "%fore"
            "internal"
            "name colour attribute ..."
            "Return a theme's face that gives a foreground colour, with any of \"bold\", \"italic\" and \"underline\"."
            "(%fore \"text\" \"#ffffff\" \"bold\")")

(%document! "%back"
            "internal"
            "name colour attribute ..."
            "Return a theme's face that gives a background colour, with any of \"bold\", \"italic\" and \"underline\"."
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
