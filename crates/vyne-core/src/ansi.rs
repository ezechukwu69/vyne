//! What a program prints, as it would to a terminal, read into text and the faces of
//! it. Colours and bold are kept; every other escape sequence is left out.

use std::ops::Range;

use crate::markdown::Faces;

/// The faces of the eight colours, in the order terminals number them. The bright
/// ones are drawn like the others.
// shortcut: backgrounds, and colours beyond the sixteen, are not shown; add faces
// for them if a tool's output needs them to be read.
const COLOURS: [&str; 8] = [
    "terminal-black",
    "terminal-red",
    "terminal-green",
    "terminal-yellow",
    "terminal-blue",
    "terminal-magenta",
    "terminal-cyan",
    "terminal-white",
];
const BOLD: &str = "terminal-bold";
/// The most bytes kept of one colour sequence.
const SEQUENCE: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
enum Reading {
    #[default]
    Text,
    /// Just after an escape.
    Escape,
    /// Within a control sequence, which a letter ends.
    Control,
    /// Within a string for the terminal, such as a title, and whether an escape that
    /// may end it has just come.
    String(bool),
}

/// Reads a program's output a part at a time: a sequence may be cut anywhere.
#[derive(Debug, Default)]
pub struct Ansi {
    reading: Reading,
    sequence: String,
    colour: Option<usize>,
    bold: bool,
    /// Whether the line is to be written again from its start: a carriage return
    /// came, and not yet what follows it.
    returned: bool,
}

/// A part of the output, as it is to be shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    pub text: String,
    /// The faces of stretches of the text, counted from its start.
    pub faces: Faces,
    /// Whether the unfinished line before this is to be taken away first, as the
    /// program wrote over it.
    pub rewind: bool,
}

impl Printed {
    fn print(&mut self, c: char, faces: impl Iterator<Item = &'static str>) {
        let start = self.text.len();
        self.text.push(c);
        let end = self.text.len();
        for face in faces {
            // A stretch that goes on is one stretch, among the last two of a kind
            // each.
            let mut last = self.faces.iter_mut().rev().take(2);
            match last.find(|(range, held)| *held == face && range.end == start) {
                Some((range, _)) => range.end = end,
                None => self.faces.push((start..end, face)),
            }
        }
    }

    /// Takes away the line being written.
    fn start_line_again(&mut self) {
        let start = match self.text.rfind('\n') {
            Some(at) => at + 1,
            None => {
                self.rewind = true;
                0
            }
        };
        self.text.truncate(start);
        self.faces.retain_mut(|(range, _): &mut (Range<usize>, _)| {
            range.end = range.end.min(start);
            range.start < range.end
        });
    }
}

impl Ansi {
    pub fn read(&mut self, input: &str) -> Printed {
        let mut out = Printed::default();
        for c in input.chars() {
            self.reading = match (self.reading, c) {
                (Reading::Text, '\x1b') => Reading::Escape,
                (Reading::Text, '\r') => {
                    self.returned = true;
                    Reading::Text
                }
                (Reading::Text, '\n') => {
                    self.returned = false;
                    out.print(c, std::iter::empty());
                    Reading::Text
                }
                (Reading::Text, _) if c.is_control() && c != '\t' => Reading::Text,
                (Reading::Text, _) => {
                    if std::mem::take(&mut self.returned) {
                        out.start_line_again();
                    }
                    let colour = self.colour.map(|at| COLOURS[at]);
                    let bold = self.bold.then_some(BOLD);
                    out.print(c, colour.into_iter().chain(bold));
                    Reading::Text
                }
                (Reading::Escape, '[') => {
                    self.sequence.clear();
                    Reading::Control
                }
                (Reading::Escape, ']' | 'P' | '_' | '^' | 'X') => Reading::String(false),
                // Something between the escape and what ends it.
                (Reading::Escape, ' '..='/') => Reading::Escape,
                (Reading::Escape, _) => Reading::Text,
                (Reading::Control, ' '..='?') => {
                    if self.sequence.len() < SEQUENCE {
                        self.sequence.push(c);
                    }
                    Reading::Control
                }
                (Reading::Control, _) => {
                    if c == 'm' {
                        self.paint();
                    }
                    Reading::Text
                }
                // A line break ends one that nothing else does, so that no output is
                // swallowed for good.
                (Reading::String(_), '\n') => {
                    out.print(c, std::iter::empty());
                    Reading::Text
                }
                (Reading::String(_), '\x07') | (Reading::String(true), '\\') => Reading::Text,
                (Reading::String(_), _) => Reading::String(c == '\x1b'),
            };
        }
        out
    }

    /// Takes up what a colour sequence says.
    fn paint(&mut self) {
        let said = self.sequence.split([';', ':']);
        let mut said = said.map(|one| one.parse::<usize>().unwrap_or(0));
        while let Some(code) = said.next() {
            match code {
                0 => (self.colour, self.bold) = (None, false),
                1 => self.bold = true,
                22 => self.bold = false,
                30..=37 => self.colour = Some(code - 30),
                90..=97 => self.colour = Some(code - 90),
                39 => self.colour = None,
                // A colour given by number or by its parts, whose numbers are not
                // codes.
                38 | 48 => match said.next() {
                    Some(5) => {
                        let number = said.next();
                        if let (38, Some(number @ 0..16)) = (code, number) {
                            self.colour = Some(number % 8);
                        }
                    }
                    Some(2) => {
                        said.nth(2);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_however_the_output_is_cut() {
        let output = "\x1b]0;title\x07\x1b[1;31merror\x1b[0m: é \x1b[38;2;1;31;1mx\x1b(B\n";
        let whole = Ansi::default().read(output);
        assert_eq!(whole.text, "error: é x\n");
        assert_eq!(
            whole.faces,
            [(0..5, "terminal-red"), (0..5, "terminal-bold")]
        );
        let mut ansi = Ansi::default();
        let parts = output.chars().map(|c| ansi.read(&c.to_string()).text);
        assert_eq!(parts.collect::<String>(), whole.text);
    }

    #[test]
    fn a_line_written_over_is_taken_away() {
        let mut ansi = Ansi::default();
        let first = ansi.read("a\n10%\r20%");
        assert_eq!((first.text.as_str(), first.rewind), ("a\n20%", false));
        let next = ansi.read("\rdone\r\n");
        assert_eq!((next.text.as_str(), next.rewind), ("done\n", true));
    }
}
