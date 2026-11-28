//! The universal argument: what `C-u` and the digits after it say about the next
//! command.

/// The keymap consulted first while an argument may still be added to.
pub const ARGUMENT_KEYS: &str = "universal-argument";

/// The largest size of an argument. More digits leave it there.
pub const LIMIT: u32 = 1_000_000;

/// An argument for the next command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Argument {
    /// `C-u` alone, so many times over, each counting four times the last.
    Universal(u32),
    /// A minus sign with no digits yet.
    Minus,
    /// Digits, with a sign. Another `C-u` closes it, so that digits type again.
    Number {
        negative: bool,
        size: u32,
        closed: bool,
    },
}

impl Argument {
    /// The number the argument stands for.
    pub fn value(self) -> i64 {
        match self {
            Self::Universal(times) => i64::from(4u32.saturating_pow(times).min(LIMIT)),
            Self::Minus => -1,
            Self::Number { negative, size, .. } => {
                let size = i64::from(size);
                if negative { -size } else { size }
            }
        }
    }

    /// Whether it is `C-u` alone, which some commands treat differently from the
    /// number it stands for.
    pub fn is_bare(self) -> bool {
        matches!(self, Self::Universal(_))
    }

    /// Whether more may be typed into it.
    pub(crate) fn is_open(self) -> bool {
        !matches!(self, Self::Number { closed: true, .. })
    }

    /// What `C-u` makes of the argument there is.
    pub(crate) fn universal(before: Option<Self>) -> Self {
        match before {
            None => Self::Universal(1),
            Some(Self::Universal(times)) => Self::Universal(times.saturating_add(1)),
            Some(Self::Minus) => Self::Number {
                negative: true,
                size: 1,
                closed: true,
            },
            Some(Self::Number { negative, size, .. }) => Self::Number {
                negative,
                size,
                closed: true,
            },
        }
    }

    /// What a digit makes of the argument there is.
    pub(crate) fn digit(before: Option<Self>, digit: u32) -> Self {
        let (negative, size) = match before {
            None | Some(Self::Universal(_)) => (false, 0),
            Some(Self::Minus) => (true, 0),
            Some(Self::Number { negative, size, .. }) => (negative, size),
        };
        Self::Number {
            negative,
            size: size.saturating_mul(10).saturating_add(digit).min(LIMIT),
            closed: false,
        }
    }

    /// What `M--` makes of the argument there is.
    pub(crate) fn negate(before: Option<Self>) -> Option<Self> {
        match before {
            None | Some(Self::Universal(_)) => Some(Self::Minus),
            Some(Self::Minus) => None,
            Some(Self::Number {
                negative,
                size,
                closed,
            }) => Some(Self::Number {
                negative: !negative,
                size,
                closed,
            }),
        }
    }
}

impl std::fmt::Display for Argument {
    /// As it is shown while the command it is for is awaited.
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Universal(times) => {
                // However often `C-u` was pressed, a few say enough.
                for at in 0..times.min(8) {
                    let gap = if at == 0 { "" } else { " " };
                    write!(to, "{gap}C-u")?;
                }
                Ok(())
            }
            Self::Minus => write!(to, "C-u -"),
            Self::Number { negative, size, .. } => {
                let sign = if negative { "-" } else { "" };
                write!(to, "C-u {sign}{size}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits(typed: &[u32]) -> Argument {
        let first = Argument::digit(None, typed[0]);
        typed[1..]
            .iter()
            .fold(first, |before, &digit| Argument::digit(Some(before), digit))
    }

    #[test]
    fn each_universal_argument_counts_four_times_the_last() {
        let once = Argument::universal(None);
        let twice = Argument::universal(Some(once));
        assert_eq!((once.value(), twice.value()), (4, 16));
        assert_eq!(twice.to_string(), "C-u C-u");
        assert!(once.is_bare() && once.is_open());
    }

    #[test]
    fn digits_make_a_number_which_another_universal_argument_closes() {
        let twelve = Argument::digit(Some(Argument::universal(None)), 1);
        let twelve = Argument::digit(Some(twelve), 2);
        assert_eq!(twelve.value(), 12);
        assert_eq!(twelve.to_string(), "C-u 12");
        let closed = Argument::universal(Some(twelve));
        assert_eq!(closed.value(), 12);
        assert!(!closed.is_open() && !closed.is_bare());
    }

    #[test]
    fn a_minus_sign_goes_before_or_after_the_digits() {
        let minus = Argument::negate(None);
        assert_eq!(minus.map(Argument::value), Some(-1));
        assert_eq!(Argument::negate(minus), None);
        let before = Argument::digit(Argument::negate(None), 0);
        assert_eq!(Argument::digit(Some(before), 5).value(), -5);
        let after = Argument::negate(Some(digits(&[3])));
        assert_eq!(after.map(Argument::value), Some(-3));
    }

    #[test]
    fn an_argument_stops_growing() {
        assert_eq!(digits(&[9; 20]).value(), i64::from(LIMIT));
        let often = (0..40).fold(None, |before, _| Some(Argument::universal(before)));
        assert_eq!(often.map(Argument::value), Some(i64::from(LIMIT)));
        let shown = often.expect("pressed").to_string();
        assert_eq!(shown.matches("C-u").count(), 8);
    }
}
