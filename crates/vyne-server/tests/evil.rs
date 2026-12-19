//! Evil, Vim's way of editing, through a running server: a script of keys and what
//! they leave behind.

use crate::common;

use std::fs;
use std::time::Duration;

use common::*;
use vyne_protocol::{
    Attach, BELOW, Capabilities, DIVIDE, Element, FLOAT, Node, RIGHT, Request, SPLIT, Value,
};
use vyne_server::{Options, Recovery};

/// What a text holds, the keys pressed with the cursor at its start, and what it
/// holds then, with `|` where the cursor is.
const SCRIPT: &[(&str, &str, &str)] = &[
    // Motions, with counts.
    ("one two three four", "3 w", "one two three |four"),
    ("0123456789abc", "1 0 l", "0123456789|abc"),
    (
        "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl",
        "1 0 j",
        "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n|k\nl",
    ),
    ("one two", "w 0", "|one two"),
    ("one two", "$", "one tw|o"),
    ("abc", "l l h", "a|bc"),
    ("abc", "9 l", "ab|c"),
    (
        "long line\na\nlong line",
        "$ j j",
        "long line\na\nlong lin|e",
    ),
    ("a\nb\nc", "j j k", "a\n|b\nc"),
    ("one two.x end", "e e", "one tw|o.x end"),
    ("one two.x end", "w E", "one two.|x end"),
    ("one two three", "w w b", "one |two three"),
    ("one two", "e w g e", "on|e two"),
    ("  indented", "^", "  |indented"),
    ("one\ntwo\nthree", "G", "one\ntwo\n|three"),
    // The marker lines of a merge conflict, in each state; with none, the cursor stays.
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "] n",
        "a\n|<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
    ),
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "] n ] n",
        "a\n<<<<<<< ours\nb\n|=======\nc\n>>>>>>> theirs\nd",
    ),
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "3 ] n",
        "a\n<<<<<<< ours\nb\n=======\nc\n|>>>>>>> theirs\nd",
    ),
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "G [ n",
        "a\n<<<<<<< ours\nb\n=======\nc\n|>>>>>>> theirs\nd",
    ),
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "d ] n",
        "|<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
    ),
    (
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
        "v ] n d",
        "|<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\nd",
    ),
    ("x\ny", "] n", "|x\ny"),
    ("a\n=======x", "] n", "|a\n=======x"),
    ("one\ntwo\nthree", "G g g", "|one\ntwo\nthree"),
    ("one\ntwo\nthree", "2 G", "one\n|two\nthree"),
    ("one\ntwo\n\nthree", "}", "one\ntwo\n|\nthree"),
    ("f(a, (b), c) x", "%", "f(a, (b), c|) x"),
    ("f(a, (b), c) x", "% %", "f|(a, (b), c) x"),
    ("a.b.c.d", "f .", "a|.b.c.d"),
    ("a.b.c.d", "f . ;", "a.b|.c.d"),
    ("a.b.c.d", "f . ; ,", "a|.b.c.d"),
    ("a.b.c.d", "2 f .", "a.b|.c.d"),
    ("a.b.c.d", "t d", "a.b.c|.d"),
    (
        "alpha beta alpha beta",
        "/ b e t a RET",
        "alpha |beta alpha beta",
    ),
    (
        "alpha beta alpha beta",
        "/ b e t a RET n",
        "alpha beta alpha |beta",
    ),
    (
        "alpha beta alpha beta",
        "/ b e t a RET n N",
        "alpha |beta alpha beta",
    ),
    ("alpha beta alpha beta", "*", "alpha beta |alpha beta"),
    ("alpha beta alpha beta", "#", "alpha beta |alpha beta"),
    // Operators over motions.
    ("one two three", "d w", "|two three"),
    ("one two three four", "d 3 w", "|four"),
    ("one two three four", "3 d w", "|four"),
    ("one two three four five six seven", "2 d 3 w", "|seven"),
    ("one two\nthree", "w d w", "one| \nthree"),
    ("one two", "d $", "|"),
    ("one two", "w D", "one| "),
    ("one two", "w d 0", "|two"),
    ("a.b.c", "d f .", "|b.c"),
    ("a.b.c", "d t .", "|.b.c"),
    ("one\ntwo\nthree\n", "j d d", "one\n|three\n"),
    ("one\ntwo\nthree", "G d d", "one\n|two"),
    ("a\nb\nc\nd", "2 d d", "|c\nd"),
    ("a\nb\nc\nd", "d j", "|c\nd"),
    ("a\nb\nc", "j d G", "|a"),
    ("one two", "c w X Y ESC", "X|Y two"),
    ("one two", "w c w X ESC", "one |X"),
    ("  one\n  two", "c c n e w ESC", "  ne|w\n  two"),
    ("one two", "w C X ESC", "one |X"),
    ("abc", "s Z ESC", "|Zbc"),
    ("  abc\nd", "S x y ESC", "  x|y\nd"),
    ("one two", "y y p", "one two\n|one two"),
    ("a\nb", "j y y P", "a\n|b\nb"),
    ("one two", "y w $ p", "one twoone| "),
    ("ab", "x p", "b|a"),
    ("abc", "3 x", "|"),
    ("abc", "l l X", "a|c"),
    ("abc", "r z", "|zbc"),
    ("abc", "3 r z", "zz|z"),
    ("abc", "~ ~", "AB|c"),
    ("one\n  two\nthree", "J", "one| two\nthree"),
    ("one\ntwo", "> >", "    |one\ntwo"),
    ("one\ntwo\nthree", "2 > >", "    |one\n    two\nthree"),
    ("    one", "< <", "|one"),
    ("one\ntwo\nthree", "> j", "    |one\n    two\nthree"),
    ("One Two", "g U w", "|ONE Two"),
    ("One Two", "g u $", "|one two"),
    ("One Two", "g ~ w", "|oNE Two"),
    ("abc def", "g U U", "|ABC DEF"),
    // Insert state.
    ("one", "i X ESC", "|Xone"),
    ("one two", "$ a ! ESC", "one two|!"),
    ("  one", "I X ESC", "  |Xone"),
    ("one", "A ! ESC", "one|!"),
    ("one\nthree", "o t w o ESC", "one\ntw|o\nthree"),
    ("two", "O o n e ESC", "on|e\ntwo"),
    // Text objects.
    ("one two three", "w d i w", "one | three"),
    ("one two three", "w d a w", "one |three"),
    ("say \"hi there\" now", "d i \"", "say \"|\" now"),
    ("say \"hi\" now", "d a \"", "say | now"),
    ("f(one, two) x", "f o d i (", "f(|) x"),
    ("f(one) x", "f o d a )", "f| x"),
    ("[a [b] c]", "f b d i [", "[a [|] c]"),
    ("{\n    a\n    b\n}", "j d i {", "{\n|}"),
    ("one\ntwo\n\nthree", "d a p", "|three"),
    ("one two", "w c i w X ESC", "one |X"),
    // Visual state.
    ("one two", "v e d", "| two"),
    ("one two", "w v $ y 0 P", "tw|oone two"),
    ("a\nb\nc", "V j d", "|c"),
    ("one two", "v l U", "|ONe two"),
    ("abcdef", "l l v l o h d", "a|ef"),
    ("one two", "w v i w d", "one| "),
    ("one two", "v l ESC x", "o|e two"),
    // Registers.
    ("one two", "\" a y w $ \" a p", "one twoone| "),
    ("one two", "\" a y w w \" A y w \" a P", "one one tw|otwo"),
    ("a\nb", "y y j \" _ d d p", "a\n|a"),
    // The last change again.
    ("abc", "x .", "|c"),
    ("one two three", "d w .", "|three"),
    ("a b c d e", "d w 2 .", "|d e"),
    ("one two", "c w X ESC w .", "X |X"),
    ("x", "i a b ESC .", "aa|bbx"),
    ("abc", "r z l .", "z|zc"),
    ("a", "o b ESC .", "a\nb\n|b"),
    ("one two three", "d i w .", "|two three"),
    // Macros.
    ("a\nb\nc\nd", "q q I - ESC j q 2 @ q", "-a\n-b\n-c\n|d"),
    ("a\nb\nc", "q q x j q @ q @ @", "\n\n|"),
    // Undo: a change with what was typed is one step.
    ("one two", "c w X Y Z ESC u", "|one two"),
    ("one", "o a b c ESC u", "|one"),
    ("abc", "x x u", "|bc"),
    ("one two", "d w u C-r", "|two"),
    // An operator given up leaves the keys as they were.
    ("one two", "d ESC x", "|ne two"),
    ("one two", "d q x", "|ne two"),
    ("one two", "d Q x", "|ne two"),
    ("one two", "d C-g x", "|ne two"),
    ("one two", "v l C-g x", "o|e two"),
    // Selecting lines keeps the column.
    ("abc\ndef", "l V j ESC", "abc\nd|ef"),
    ("abc\ndef\nghi", "l V j j o ESC", "a|bc\ndef\nghi"),
    // More of Neovim's motions.
    ("a\n  b\n  c", "j j -", "a\n  |b\n  c"),
    ("a\n  b", "+", "a\n  |b"),
    ("abcdef", "4 |", "abc|def"),
    ("one two  ", "g _", "one tw|o  "),
    ("One. Two. Three.", ") )", "One. Two. |Three."),
    ("One. Two.", "$ (", "One. |Two."),
    ("f(a, [b], {c})", "f c [ {", "f(a, [b], |{c})"),
    ("foo foobar foo", "g *", "foo |foobar foo"),
    ("a.b a.b", "v l l *", "a.b |a.b"),
    // Marks.
    ("one\ntwo\nthree", "j l m a G ' a", "one\n|two\nthree"),
    ("one\ntwo\nthree", "j l m a G ` a", "one\nt|wo\nthree"),
    ("one two three", "w m a 0 d ` a", "|two three"),
    ("a\nb\nc", "G g g ` `", "a\nb\n|c"),
    ("a\nb\nc", "G C-o", "|a\nb\nc"),
    ("a\nb\nc", "G C-o C-i", "a\nb\n|c"),
    // Changes.
    ("one two", "w Y 0 P", "tw|oone two"),
    ("one\ntwo", "g J", "one|two"),
    ("ab", "y l g p", "aa|b"),
    ("abcdef", "l R X Y ESC", "aX|Ydef"),
    ("abc", "R X Y DEL ESC", "|Xbc"),
    ("a 9 b", "C-a", "a 1|0 b"),
    ("a", "] SPC", "|a\n"),
    ("a", "[ SPC", "\n|a"),
    ("one\ntwo", "v j r x", "|xxx\nxwo"),
    ("one two", "v e S X ESC", "|X"),
    ("abc def", "v e ESC w g v d", "| def"),
    ("one two", "A ! ESC 0 g i ? ESC", "one two!|?"),
    ("one two", "i X C-w ESC", "|one two"),
    ("  one two", "$ a C-u ESC", " | "),
    ("abc\nxy", "j i C-y ESC", "abc\n|axy"),
    ("one", "y w $ a C-r \" ESC", "oneon|e"),
    ("x = 1\ny", "g c c", "|x = 1\ny"),
    ("q", "q a A ! ESC q Q", "q!|!"),
    // The command line.
    ("a\nb\nc", ": 2 RET", "a\n|b\nc"),
    ("aaa\naaa", ": s / a / b / RET", "|baa\naaa"),
    ("aaa\naaa", ": % s / a / b / g RET", "bbb\n|bbb"),
    ("a b\na b", ": s / a / x RET j &", "x b\n|x b"),
    // g& is for every line, those replaced on already too.
    ("aa\naa", ": s / a / x RET j g &", "xx\n|xa"),
    ("a\nb\nc", "V j : d RET", "|c"),
    ("a\nb\nc", ": 1 , 2 d RET", "|c"),
    ("a\nb\nc", ": 1 j RET", "a| b\nc"),
    ("abc", "x : u RET", "|abc"),
    ("a\nb\nc", "V j : u p c a s e - r e g i o n RET", "|A\nB\nc"),
    ("a\nb\nc", "V j C X ESC", "|X\nc"),
    ("a\nb", ": % s / b / z RET : 1 RET @ :", "|a\nz"),
    // ROT13, U, changes, matches, counts before typing and C-a and C-o.
    ("Abc xyz", "g ? w", "|Nop xyz"),
    ("abc\ndef", "g ? ?", "|nop\ndef"),
    ("abc", "g ? g ?", "|nop"),
    ("abc\ndef", "x x U", "|abc\ndef"),
    ("abc\ndef", "x x U U", "|c\ndef"),
    ("abc\ndef\nghi", "x j j x g ;", "bc\ndef\n|hi"),
    ("abc\ndef\nghi", "x j j x g ; g ;", "|bc\ndef\nhi"),
    ("abc\ndef\nghi", "x j j x g ; g ; g ,", "bc\ndef\n|hi"),
    ("a xx b xx", "/ x x RET g n d", "a | b xx"),
    ("a xx b xx", "/ x x RET c g n Y ESC .", "a Y b |Y"),
    ("a xx b xx", "/ x x RET $ d g N", "a xx b| "),
    ("", "3 i a b ESC", "ababa|b"),
    ("x", "2 a - ESC", "x-|-"),
    ("a", "2 o b ESC", "a\nb\n|b"),
    ("a", "3 O b ESC", "b\nb\n|b\na"),
    ("x", "i a b ESC A C-a ESC", "abxa|b"),
    ("one two", "i C-o w X ESC", "one |Xtwo"),
    ("one two", "i C-o d w X ESC", "|Xtwo"),
    ("one", "i C-o x X ESC", "|Xne"),
    // Filling, rows, tags and indenting without rules.
    ("one\ntwo\n\nthree\nfour", "g q G", "one two\n\n|three four"),
    ("  one\ntwo", "g q j", "  |one two"),
    ("one\ntwo", "j l g w k", "one t|wo"),
    ("abc\ndef", "l g j", "abc\nd|ef"),
    ("abc\ndef", "j l g k", "a|bc\ndef"),
    ("<a><b>one</b> two</a>", "f o d i t", "<a><b>|</b> two</a>"),
    ("<a><b>one</b> two</a>", "f w d a t", "|"),
    ("x\n  y", "= = x", "|\n  y"),
    ("abc", ": DEL x", "|bc"),
    ("abc", ": w ESC x", "|bc"),
    // :g, :v, :normal, a macro over lines and the command-line window.
    ("a1\nb\na2", ": g / a / d RET", "|b"),
    ("a1\nb\na2", ": v / a / d RET", "a1\n|a2"),
    ("a1\na2\nb\nc\n", ": g / a / d RET", "|b\nc\n"),
    ("aa\nb\naa", ": g / a / s / / x / g RET", "xx\nb\n|xx"),
    (
        "a\nb\nc",
        ": g / . / n o r m a l SPC A ! RET",
        "a|!\nb!\nc!",
    ),
    ("a\nb\nc", "V j : n o r m a l SPC x RET", "|\n\nc"),
    ("a\nb\nc", "q a I - ESC q j V j @ a", "-a\n|-b\n-c"),
    ("a\nb\nc", ": 3 RET g g q : RET", "a\nb\n|c"),
    ("x ab ab", "/ a b RET 0 q / RET", "x |ab ab"),
    // Blocks.
    ("abc\ndef\nghi", "C-v j l d", "|c\nf\nghi"),
    ("abc\ndef\nghi", "l C-v j j d", "a|c\ndf\ngi"),
    ("abc\nx\nghi", "l C-v j j d", "a|c\nx\ngi"),
    ("abc\ndef", "C-v j I - ESC", "|-abc\n-def"),
    ("abc\ndef", "C-v j A - ESC", "a|-bc\nd-ef"),
    ("abc\ndef", "l C-v j c X ESC", "a|Xc\ndXf"),
    ("abc\ndef", "C-v j l U", "|ABc\nDEf"),
    ("abc\ndef", "C-v j r x", "|xbc\nxef"),
    ("abc\ndef", "C-v j y $ p", "abc|a\ndefd"),
    ("ab\ncd", "C-v j y G $ p", "ab\ncd|a\n  c"),
    ("abc\ndef", "y l l C-v j p", "a|ac\ndaf"),
    ("abc\ndef", "C-v j >", "    |abc\n    def"),
    ("abc\ndef", "C-v j l O d", "|c\nf"),
    ("abc\ndef", "C-v j ESC g v d", "|bc\nef"),
    ("abc\ndef\ng", "C-v j V d", "|g"),
    ("abc\ndef", "C-v j v d", "|ef"),
    // Emacs's registers, rectangles and macros are the ones Evil has.
    ("ab cd", "\" a y w $ C-x r i a", "ab cab |d"),
    ("ab cd", "v l C-x r s b $ \" b p", "ab cda|b"),
    ("abc\ndef", "C-v j l C-x r k", "c\n|f"),
    ("abc\ndef", "C-v j l d C-x r y", "abc\nde|f"),
    ("abc\ndef", "v j l C-x r t X RET", "Xc\nX|f"),
    ("abcdef", "C-x ( x C-x ) C-x e e Q", "|ef"),
    ("abcdef", "q a x q C-x e", "|cdef"),
    ("one\ntwo\n\nthree", "M-q", "|one two\n\nthree"),
    ("b\na\nc", "V j M-x s o r t - l i n e s RET", "a\n|b\nc"),
    // States typed over after an undo are gone back to in the order they were made.
    ("a b c d", "x u $ x g -", "| b c d"),
    ("a b c d", "x u $ x 2 g -", "a b c |d"),
    ("a b c d", "x u $ x g - g - g +", "| b c d"),
    ("a b c d", "x u $ x : e a r l i e r SPC 2 RET", "a b c |d"),
    ("a b c d", "x x u : l a t e r RET", "|b c d"),
    ("a b c d", "x x : e a r l i e r SPC 1 h RET", "|a b c d"),
];

/// The text of the window, with `|` where the cursor is.
fn shown(client: &TestClient) -> String {
    let window = client.window();
    let mut text = client.text();
    let before: usize = window
        .lines
        .iter()
        .take((window.cursor.line - window.first_line) as usize)
        .map(|line| line.text.len() + 1)
        .sum();
    text.insert(before + window.cursor.column as usize, '|');
    text
}

fn in_state(client: &TestClient, state: &str) -> bool {
    let state = state.to_uppercase();
    let segments = client.window().status.iter();
    segments
        .filter(|segment| segment.name == "state")
        .any(|segment| segment.text == state)
}

const TOGGLE: &str = "M-x e v i l - m o d e RET";

#[test]
fn the_script_of_edits_leaves_what_vim_would() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");

    let mut wrong = Vec::new();
    for (number, (text, keys, expected)) in SCRIPT.iter().enumerate() {
        client.show(&d.file(&format!("case{number}"), text));
        client.said.clear();
        // C-g stops a command still running, so it is sent once the others are done.
        for (part, keys) in keys.split("C-g").enumerate() {
            if part > 0 {
                client.run("C-g");
            }
            client.run(keys);
        }
        let found = shown(&client);
        if found != *expected || !in_state(&client, "Normal") {
            wrong.push(format!(
                "{number}: {text:?} {keys:?}\n  expected {expected:?}\n  found    {found:?} {:?} {:?}",
                client.window().modes,
                client.said,
            ));
            // So that the next case starts afresh.
            client.run("ESC ESC");
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    server.stop().unwrap();
}

/// As [`SCRIPT`], with a `|` at each of several cursors.
const SEVERAL: &[(&str, &str, &str)] = &[
    // Motions, each cursor keeping to its own column.
    ("one two\none two", "C-M-n w", "one |two\none |two"),
    (
        "one two\nx\none two",
        "C-M-n C-M-n $ j",
        "one two\n|x\n|one tw|o",
    ),
    ("a b c\na b c", "C-M-n f c", "a b |c\na b |c"),
    ("a b c\na b c", "C-M-n 2 l ESC", "a b c\na |b c"),
    // Operators, with motions and objects.
    ("one two\none two", "C-M-n d w", "|two\n|two"),
    ("a\nb\nc\nd", "C-M-n d d", "|c\nd"),
    ("a\nb\nc\nd", "j C-M-n J", "a\nb| c| d"),
    ("x (a)\nx (bc)", "f a C-M-n d i (", "x (|)\nx (|)"),
    ("one\ntwo", "C-M-n x", "|ne\n|wo"),
    ("one\ntwo", "C-M-n r z", "|zne\n|zwo"),
    ("a1\na7", "C-M-n C-a", "a|2\na|8"),
    ("a\nb", "C-M-n > >", "    |a\n    |b"),
    ("One\nTwo", "C-M-n g U i w", "|ONE\n|TWO"),
    // Typing, to the one undo step that a command and it are.
    ("one\ntwo", "C-M-n A ! ? ESC", "one!|?\ntwo!|?"),
    ("one\ntwo", "C-M-n 3 i a ESC", "aa|aone\naa|atwo"),
    ("one\ntwo", "C-M-n o x y ESC", "one\nx|y\ntwo\nx|y"),
    ("one\ntwo", "C-M-n O x ESC", "|x\none\n|x\ntwo"),
    ("one\ntwo", "C-M-n c w a b ESC u", "|one\n|two"),
    (
        "one two\none two",
        "C-M-n i a b c C-w ESC",
        "|one two\n|one two",
    ),
    // Each gets its own piece back, and one cursor alone gets them all.
    ("one 1\ntwo 2", "C-M-n d i w $ p", " 1on|e\n 2tw|o"),
    (
        "one 1\ntwo 2",
        "C-M-n \" a d i w $ \" a p",
        " 1on|e\n 2tw|o",
    ),
    ("a\nb\nc", "C-M-n y y ESC G p", "a\nb\nc\n|a\nb"),
    // Visual state.
    ("one two\none two", "C-M-n v e d", "| two\n| two"),
    ("one two\none two", "C-M-n v e o ESC", "|one two\n|one two"),
    ("a\nb\nc\nd\ne", "C-M-n V d", "|c\nd\ne"),
    ("id x id y id", "M-n M-n c n e w ESC", "ne|w x ne|w y ne|w"),
    ("id x id y id", "M-n M-' d", "| x id y| "),
    ("id x id y id", "C-x c a A s ESC", "id|s x id|s y id|s"),
    ("a b a", "M-n d", "| b| "),
    ("a b a", "M-n c x ESC u", "|a b |a"),
    ("ab\ncd\nef", "l V j j C-x c l x", "|a\n|c\n|e"),
    // Again, macros, and back to one cursor.
    ("abc\nabc", "x C-M-n .", "|c\n|bc"),
    ("a b\na b", "q a x q C-M-n @ a", "|b\n| b"),
    ("a\nb", "C-M-n ESC", "a\n|b"),
    ("a\nb\nc", "C-M-n R x ESC", "a\n|x\nc"),
];

#[test]
fn evils_commands_act_at_every_cursor() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");
    let mut wrong = Vec::new();
    for (number, (text, keys, expected)) in SEVERAL.iter().enumerate() {
        client.show(&d.file(&format!("case{number}"), text));
        client.said.clear();
        client.run(keys);
        let window = client.window();
        let lines = client.text();
        let start = |line: u64| {
            let before = lines.split_inclusive('\n').take(line as usize);
            before.map(str::len).sum::<usize>()
        };
        let heads = window.selections.iter().map(|one| one.head);
        let heads = heads.map(|head| start(head.line) + head.column as usize);
        let mut found = lines.clone();
        let mut heads: Vec<usize> = heads.collect();
        heads.sort_unstable();
        heads.iter().rev().for_each(|&at| found.insert(at, '|'));
        if found != *expected || !in_state(&client, "Normal") {
            wrong.push(format!(
                "{number}: {text:?} {keys:?}\n  expected {expected:?}\n  found    {found:?} {:?} {:?}",
                client.window().modes,
                client.said,
            ));
        }
        client.run("ESC");
        client.run("ESC");
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    server.stop().unwrap();
}

#[test]
fn lines_go_through_commands_and_the_argument_list_opens_files() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");
    client.show(&d.file("sorted", "c\nb\na\n"));
    client.run("! G s o r t RET");
    client.hear("3 lines filtered");
    client.until(|client| shown(client) == "|a\nb\nc\n");
    client.run(": 2 , 3 ! t r SPC a - z SPC A - Z RET");
    client.hear("2 lines filtered");
    client.until(|client| shown(client) == "a\n|B\nC\n");
    client.run("! ! f a l s e RET");
    client.hear("The command failed");
    assert_eq!(client.text(), "a\nB\nC\n");
    client.run("G : r SPC ! p r i n t f SPC h i RET");
    client.hear("Lines read");
    client.until(|client| shown(client) == "a\nB\nC\n|hi\n");
    d.file("more", "m\n");
    client.said.clear();
    client.run("g g : 0 r SPC m o r e RET");
    client.hear("Lines read");
    client.until(|client| shown(client) == "|m\na\nB\nC\nhi\n");
    d.file("first", "1");
    d.file("second", "2");
    client.run(": a r g s SPC f i r s t SPC s e c o n d RET");
    client.until(|client| client.text() == "1");
    client.run("] a");
    client.until(|client| client.text() == "2");
    client.run("] a");
    client.hear("There is no file after the last");
    client.run("[ a");
    client.until(|client| client.text() == "1");
    server.stop().unwrap();
}

#[test]
fn location_lists_and_the_tag_stack_go_to_places() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");
    d.file("code.c", "int x;\nint go(void)\n{}\n");
    d.file(
        "tags",
        "go\tcode.c\t/^int go(void)$/;\"\tf\ngo\tcode.c\t1\n",
    );
    client.show(&d.file("use", "go here\n"));
    client.run("C-]");
    client.until(|client| shown(client) == "int x;\n|int go(void)\n{}\n");
    client.run("] t");
    client.until(|client| shown(client) == "|int x;\nint go(void)\n{}\n");
    client.run("] t");
    client.hear("There is no further matching tag");
    client.run("C-t");
    client.until(|client| shown(client) == "|go here\n");
    client.run("C-t");
    client.hear("At bottom of tag stack");

    d.file("out", "code.c:2:5: one\ncode.c:3: two\n");
    client.show(&d.path("out"));
    client.run(": l b u f f e r RET");
    client.until(|client| client.text().contains("code.c:2:5"));
    client.run("RET");
    client.until(|client| shown(client) == "int x;\nint |go(void)\n{}\n");
    client.run("] l");
    client.until(|client| shown(client) == "int x;\nint go(void)\n|{}\n");
    client.run("] l");
    client.hear("No more items");
    client.run("[ L");
    client.until(|client| shown(client) == "int x;\nint |go(void)\n{}\n");
    server.stop().unwrap();
}

#[test]
fn writing_and_quitting_waits_for_the_file() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");
    let file = d.file("first", "abc");
    client.show(&file);
    client.run("x : s p RET : q ! RET x : s p RET : w q RET");
    client.hear("Wrote ");
    assert_eq!(fs::read_to_string(&file).unwrap(), "c");
    server.stop().unwrap();
}

#[test]
fn every_vim_way_out_saves_first_asks_or_is_forced() {
    let d = Directory::new();
    let paths = [d.file("first", "abc"), d.file("second", "abc")];
    let left = |keys: &str, answer: Option<&str>| {
        let options = Options {
            quit_when_alone: true,
            scheme: Some("(set-setting! 'evil #t)".to_owned()),
            // Without copies a server stays rather than lose the text.
            recovery: Some(Recovery {
                directory: d.path("recovery").into(),
                every: Duration::from_secs(3600),
            }),
            ..Options::default()
        };
        let server = common::isolated(options).unwrap();
        let mut client = TestClient::new(&server);
        for path in &paths {
            fs::write(path, "abc").unwrap();
            client.show(path);
            client.run("x");
        }
        client.press(keys);
        if let Some(answer) = answer {
            client.until(|client| {
                let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
                prompt.is_some_and(|prompt| prompt.label.contains("unsaved changes"))
            });
            client.press(answer);
        }
        client.ends();
        server.wait().unwrap();
        paths
            .each_ref()
            .map(|path| fs::read_to_string(path).unwrap())
    };
    // Both are saved before the server goes.
    assert_eq!(left(": w q a RET", None), ["bc", "bc"]);
    for forced in [": q a ! RET", ": q ! RET", "Z Q"] {
        assert_eq!(left(forced, None), ["abc", "abc"], "{forced}");
    }
    // The others ask first; after ZZ only about the file it did not write.
    for asks in [": q RET", ": q a RET"] {
        let kept = left(asks, Some("w i t h o u t RET"));
        assert_eq!(kept, ["abc", "abc"], "{asks}");
    }
    assert_eq!(left("Z Z", Some("w i t h o u t RET")), ["abc", "bc"]);
}

#[test]
fn the_command_line_completes_what_a_command_names() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");
    client.show(&d.file("first", "abc"));
    d.file("second", "xyz");
    client.said.clear();
    client.run(":");
    client.settle();
    assert!(client.said.is_empty(), "{:?}", client.said);
    client.run("e SPC s e c TAB RET");
    client.until(|client| client.text() == "xyz");
    // A command line given up leaves no lines for the one run again.
    let third = d.file("third", "a\nb\nc");
    client.show(&third);
    client.run(": s / ^ / - / RET V j : ESC j j @ :");
    client.settle();
    assert_eq!(shown(&client), "-a\nb\n|-c");
    server.stop().unwrap();
}

#[test]
fn the_leader_keys_begin_what_the_user_binds() {
    let d = Directory::new();
    let init = d.file(
        "init.scm",
        "(set-setting! 'evil #t)
(evil-leader-bind \"d l\" \"evil-delete-lines\")
(evil-leader-bind \"w\" \"save-buffer\")
(evil-local-leader-bind \"fundamental-mode\" \"x\" \"evil-delete-char\")
",
    );
    let server = common::isolated(Options {
        init: Some(init.into()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.until(|client| in_state(client, "Normal"));
    let file = d.file("first", "abc");
    client.show(&file);
    // The space no longer moves by itself.
    client.run("M-SPC x");
    assert_eq!(shown(&client), "|bc");
    // A key of your own takes the place of the defaults it overlaps.
    client.run("SPC w");
    client.hear("Wrote ");
    assert_eq!(fs::read_to_string(&file).unwrap(), "bc");
    client.run("v SPC d l");
    assert_eq!(shown(&client), "|");
    // The other defaults are still there.
    client.run("SPC f s");
    client.hear("Wrote ");
    assert_eq!(fs::read_to_string(&file).unwrap(), "");
    server.stop().unwrap();
}

#[test]
fn the_default_leader_keys_move_to_the_leader_you_name() {
    let d = Directory::new();
    let init = d.file(
        "init.scm",
        "(set-setting! 'evil #t)
(set-setting! 'evil-leader \",\")
(evil-leader-bind \"d l\" \"evil-delete-lines\")
",
    );
    let server = common::isolated(Options {
        init: Some(init.into()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.until(|client| in_state(client, "Normal"));
    let file = d.file("first", "abc");
    client.show(&file);
    // The space moves again.
    client.run("SPC x");
    assert_eq!(shown(&client), "a|c");
    client.run(", f s");
    client.hear("Wrote ");
    assert_eq!(fs::read_to_string(&file).unwrap(), "ac");
    client.run("v , d l");
    assert_eq!(shown(&client), "|");
    server.stop().unwrap();
}

#[test]
fn evil_set_in_the_init_file_is_on_from_the_start() {
    let d = Directory::new();
    let init = d.file("init.scm", "(set-setting! 'evil #t)\n");
    let server = common::isolated(Options {
        init: Some(init.into()),
        ..Options::default()
    })
    .unwrap();
    let mut client = TestClient::new(&server);
    client.until(|client| in_state(client, "Normal"));
    client.show(&d.file("first", "abc"));
    client.run("x");
    assert_eq!(shown(&client), "|bc");
    server.stop().unwrap();
}

#[test]
fn evil_switches_on_and_off_while_the_editor_runs() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    let first = d.file("first", "abc");
    client.show(&first);
    assert!(!in_state(&client, "Normal"));
    client.run(TOGGLE);
    client.hear("Evil on");
    assert!(in_state(&client, "Normal"), "{:?}", client.window().modes);

    // Nothing is typed in normal state, and Emacs's prefixes still work.
    client.run("Q x C-x C-s");
    client.hear("Wrote ");
    assert_eq!(fs::read_to_string(&first).unwrap(), "bc");
    let cursor = |client: &TestClient| client.window().settings.get("cursor-shape").cloned();
    client.run("i");
    assert!(in_state(&client, "Insert"));
    assert_eq!(cursor(&client), Some(Value::Text("bar".to_owned())));
    client.run("y ESC");
    assert_eq!(shown(&client), "|ybc");
    assert_ne!(cursor(&client), Some(Value::Text("bar".to_owned())));

    // A character that comes as text, as a dead key's does, is its key.
    client.send(Request::Text {
        text: "x".to_owned(),
    });
    client.settle();
    assert_eq!(shown(&client), "|bc");
    client.run("i y ESC");

    // Who attaches later is in normal state too.
    let other = TestClient::new(&server);
    other.window();
    assert!(in_state(&other, "Normal"), "{:?}", other.window().modes);

    // C-z gives one buffer Emacs's keys, and gives Evil's back.
    client.run("C-z j C-f");
    assert!(in_state(&client, "Emacs"));
    assert_eq!(shown(&client), "jy|bc");
    client.run("C-z x");
    assert_eq!(shown(&client), "jy|c");

    // Off: every key is Emacs's again, in this buffer and the others.
    client.run(TOGGLE);
    client.hear("Evil off");
    assert!(!in_state(&client, "Normal"));
    client.run("C-a j C-f x");
    assert_eq!(shown(&client), "jjx|yc");
    client.show(&d.file("second", "ab"));
    client.run("j");
    assert_eq!(shown(&client), "j|ab");

    // And on again, in the buffer at hand and in one visited before.
    client.run(TOGGLE);
    client.hear("Evil on");
    client.run("0 x");
    assert_eq!(shown(&client), "|ab");
    client.show(&first);
    client.run("0 x");
    assert_eq!(shown(&client), "|jxyc");

    // A macro that plays itself is stopped.
    client.show(&d.file("loop", "ab"));
    // It is stopped after 10,000 keys, each a trip through Scheme: about half a minute in
    // a debug build, more on a slow runner.
    client.press("q a @ a q @ a");
    client.until_within(std::time::Duration::from_secs(180), |client| {
        client
            .said
            .iter()
            .any(|said| said.contains("Stopped replaying keys"))
    });
    client.hear("Stopped replaying keys");
    client.settle();

    // Text objects of the syntax come from the grammar.
    client.show(&d.file("one.rs", "fn a() {\n    1\n}\n"));
    // Faces are sent once the file is parsed; a busy runner may not have parsed it yet.
    client.until(|client| !client.window().font_lock.is_empty());
    client.run("j d a f");
    assert_eq!(shown(&client), "|\n");

    // Help keeps its own keys, l among them, beside Vim's motions.
    client.run("C-h f e v i l - m o d e RET");
    client.until(|client| in_state(client, "Motion"));
    client.settle();

    // A directory listing keeps its own keys beside Vim's motions.
    client.run("C-x d RET");
    client.until(|client| in_state(client, "Motion"));
    // The listing is read in a task: wait for more than its heading.
    client.until(|client| client.window().lines.len() > 2);
    client.settle();
    let line = client.window().cursor.line;
    client.run("j");
    assert_eq!(client.window().cursor.line, line + 1);
    server.stop().unwrap();
}

#[test]
fn capital_marks_and_bookmarks_are_kept_between_runs() {
    let d = Directory::new();
    let state = d.path("state");
    let init = d.file(
        "init.scm",
        &format!("(set-setting! 'evil #t)\n(set-setting! 'project-state-directory \"{state}\")\n"),
    );
    let file = d.file("first", "one\ntwo\nthree\n");
    let other = d.file("other", "x");
    let start = || {
        let options = Options {
            init: Some(init.clone().into()),
            ..Options::default()
        };
        let server = common::isolated(options).unwrap();
        let mut client = TestClient::new(&server);
        client.until(|client| in_state(client, "Normal"));
        (server, client)
    };
    let at = |client: &mut TestClient, expected: &str| {
        client.until(|client| client.window().name == "first" && shown(client) == expected);
    };

    let (server, mut client) = start();
    client.show(&file);
    client.run("C-x r m RET");
    client.hear("Bookmark first set");
    client.run("j l m A g g O n e w ESC");
    // Away and back within the run, following the edit.
    client.show(&other);
    client.run("` A");
    at(&mut client, "new\none\nt|wo\nthree\n");
    client.run(": w RET");
    client.hear("Wrote ");
    // Saving keeps where the mark has got to.
    let marks = format!("{state}/bookmarks-evil-marks");
    let moved = format!("\u{1}2\0A\0{file}\x003\x001\0one\ntwo\nthree\0");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while fs::read_to_string(&marks).unwrap() != moved {
        assert!(std::time::Instant::now() < until, "the mark was not moved");
        client.run("ESC");
    }
    server.stop().unwrap();

    let (server, mut client) = start();
    client.show(&other);
    client.run("` A");
    at(&mut client, "new\none\nt|wo\nthree\n");
    // It moves with the edits of this run too.
    client.run("g g O t o p ESC : w RET");
    client.hear("Wrote ");
    let moved = format!("\u{1}2\0A\0{file}\x004\x001\0one\ntwo\nthree\0");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while fs::read_to_string(&marks).unwrap() != moved {
        assert!(
            std::time::Instant::now() < until,
            "the mark was not moved again"
        );
        client.run("ESC");
    }
    // A bookmark follows its line, which two have come above.
    client.show(&other);
    client.run("C-x r b RET");
    at(&mut client, "top\nnew\n|one\ntwo\nthree\n");
    // A file that has gone is said to have.
    client.show(&other);
    fs::remove_file(&file).unwrap();
    client.run("C-x r b RET");
    client.hear("The file of that bookmark is gone");
    server.stop().unwrap();
}

#[test]
fn a_search_counts_its_matches_as_it_is_typed() {
    let d = Directory::new();
    let init = d.file("init.scm", "(set-setting! 'evil #t)\n");
    let options = Options {
        init: Some(init.into()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let mut client = TestClient::new(&server);
    client.show(&d.file("text", "ab\nab Ab\nab (\n"));
    client.until(|client| in_state(client, "Normal"));
    /// What the prompt holds, and the numbers it shows.
    #[track_caller]
    fn then(client: &mut TestClient, keys: &str, input: &str, at: Option<u64>, matches: u64) {
        client.run(keys);
        client.until(|client| {
            let prompt = client.view.as_ref().and_then(|view| view.prompt.as_ref());
            prompt.is_some_and(|prompt| {
                prompt.input == input && prompt.selected == at && prompt.matches == matches
            })
        });
    }
    // From the first line, onward goes to the second match. Capitals count.
    then(&mut client, "/", "", None, 0);
    then(&mut client, "a b", "ab", Some(1), 3);
    // Half of a pattern counts nothing, quietly.
    then(&mut client, "SPC (", "ab (", None, 0);
    then(&mut client, "DEL DEL DEL DEL A", "A", Some(0), 1);
    // Back from the first line goes round to the last.
    client.run("ESC");
    client.until(|client| {
        client
            .view
            .as_ref()
            .is_some_and(|view| view.prompt.is_none())
    });
    then(&mut client, "? a b", "ab", Some(2), 3);
    server.stop().unwrap();
}

#[test]
fn control_w_pops_a_window_out_moves_it_and_docks_it() {
    let d = Directory::new();
    let init = d.file("init.scm", "(set-setting! 'evil #t)\n");
    let options = Options {
        init: Some(init.into()),
        ..Options::default()
    };
    let server = common::isolated(options).unwrap();
    let capabilities = Capabilities {
        elements: vec![SPLIT.to_owned(), FLOAT.to_owned()],
        ..Capabilities::default()
    };
    let mut client = TestClient::declaring(&server, Attach::New, capabilities).unwrap();
    client.send(Request::Resize { rows: 20 });
    /// What divides the room, and whether one window floats over it.
    fn laid(client: &TestClient) -> Option<(String, Option<String>)> {
        let said = |node: &Node| match node.attributes.get(DIVIDE) {
            Some(Value::Text(divide)) => divide.clone(),
            _ => node.kind.clone(),
        };
        Some(match &client.view.as_ref()?.root {
            Element::Window(_) => ("one".to_owned(), None),
            Element::Node(node) if node.kind == FLOAT => {
                let under = match node.children.first()? {
                    Element::Window(_) => "one".to_owned(),
                    Element::Node(under) => said(under),
                };
                (under, Some(FLOAT.to_owned()))
            }
            Element::Node(node) => (said(node), None),
        })
    }
    #[track_caller]
    fn then(client: &mut TestClient, keys: &str, divide: &str, floats: bool) {
        client.run(keys);
        let wanted = (divide.to_owned(), floats.then(|| FLOAT.to_owned()));
        client.until(|client| laid(client).as_ref() == Some(&wanted));
    }
    then(&mut client, "C-w s", BELOW, false);
    then(&mut client, "C-w u", "one", true);
    then(&mut client, "C-w H", RIGHT, false);
    then(&mut client, "C-w J", BELOW, false);
    then(&mut client, "C-w u", "one", true);
    then(&mut client, "C-w D", BELOW, false);
    client.run("C-w D");
    client.hear("No popup is up");
    server.stop().unwrap();
}

/// The lines shown, each with how many are folded under it if any are.
fn folded(client: &TestClient) -> String {
    let lines = client.window().lines.iter().map(|line| match line.folded {
        0 => line.text.clone(),
        under => format!("{}+{under}", line.text),
    });
    lines.collect::<Vec<_>>().join(" ")
}

/// The keys pressed in "a", "b", "", "c", "d", "e", a line each, from the start, what
/// shows then, and the line the cursor is on.
const FOLDING: &[(&str, &str, u64)] = &[
    // Motions with counts on either side, up, to a place, and past a paragraph.
    ("z f j", "a+1  c d e", 0),
    ("2 z f j", "a+2 c d e", 0),
    ("z f 3 j", "a+3 d e", 0),
    ("G z f k", "a b  c d+1", 4),
    ("j z f G", "a b+4", 1),
    ("z f / d RET", "a+3 d e", 0),
    ("z f }", "a+1  c d e", 0),
    // Text objects.
    ("z f a p", "a+2 c d e", 0),
    ("G z f i p", "a b  c+2", 3),
    // What is selected, of each kind; the state ends.
    ("v j z f", "a+1  c d e", 0),
    ("j V j j z f", "a b+2 d e", 1),
    ("G V k z f", "a b  c d+1", 4),
    ("C-v j z f", "a+1  c d e", 0),
    // So many lines, and no more than there are.
    ("3 z F", "a+2 c d e", 0),
    ("G k 9 z F", "a b  c d+1", 4),
    // Opened and closed again, from a line within it.
    ("3 z F z o", "a b  c d e", 0),
    ("3 z F z a j z a", "a+2 c d e", 0),
    ("3 z F z o j j z c", "a+2 c d e", 0),
    // A search that ends within, and then again.
    ("3 z F G / b RET", "a b  c d e", 1),
    ("3 z F G / b RET z c", "a+2 c d e", 0),
    // Within another, which keeps it closed; and all of them at once.
    ("j z f j k z f 3 j z o", "a b+1 c d e", 0),
    ("j z f j k z f 3 j z R", "a b  c d e", 0),
    ("j z f j k z f 3 j z R z M", "a+3 d e", 0),
    ("j z f j k z f 3 j z R z M z o", "a b+1 c d e", 0),
    // Forgotten: one, with the other left, or all of them.
    ("3 z F z d", "a b  c d e", 0),
    ("3 z F z d z a", "a b  c d e", 0),
    ("j z f j k z f 3 j z d", "a b+1 c d e", 0),
    ("j z f j k z f 3 j z E", "a b  c d e", 0),
    ("3 z F z o z E z a", "a b  c d e", 0),
    // With lines added and taken away.
    ("3 z F z o o x ESC z c", "a+3 c d e", 0),
    ("3 z F z o j j d d k z c", "a+1 c d e", 0),
    ("3 z F z o d d z c", "b+1 c d e", 0),
    ("3 z F O x ESC", "x a+2 c d e", 0),
    ("3 z F d d z a", "b  c d e", 0),
    // Folding is neither undone nor what . does again.
    ("x 3 z F u", "a+2 c d e", 0),
    ("x j 2 z F .", " +1 c d e", 1),
    // Nothing to fold.
    ("z F", "a b  c d e", 0),
    ("z f l", "a b  c d e", 0),
    ("z d", "a b  c d e", 0),
];

#[test]
fn folds_are_made_by_motions_and_selections() {
    let d = Directory::new();
    let server = common::isolated(Default::default()).unwrap();
    let mut client = TestClient::new(&server);
    client.run(TOGGLE);
    client.hear("Evil on");

    let mut wrong = Vec::new();
    for (number, (keys, expected, line)) in FOLDING.iter().enumerate() {
        client.show(&d.file(&format!("fold{number}"), "a\nb\n\nc\nd\ne"));
        client.run(keys);
        let found = (folded(&client), client.window().cursor.line);
        if found != (expected.to_string(), *line) || !in_state(&client, "Normal") {
            wrong.push(format!(
                "{keys:?}\n  expected {expected:?} {line}\n  found    {found:?} {:?}",
                client.window().modes
            ));
            client.run("ESC ESC");
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );

    // Each of several cursors makes its own.
    client.show(&d.file("several", "x\na\nb\nx\nc\nd"));
    client.run("M-n ESC z f j");
    assert_eq!(folded(&client), "x+1 b x+1 d");
    server.stop().unwrap();
}
