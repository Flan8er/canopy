//! Turning commands into argv: the word list, and how each kind of field renders.

use crate::command::OptionKind;

/// The words of one command, in order: its fixed words and flags, then positionals, then any
/// pathspecs after `--`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArgList {
    words: Vec<String>,
    positionals: Vec<String>,
    pathspecs: Vec<String>,
}

impl ArgList {
    pub fn words(&mut self, words: &[&str]) {
        self.words.extend(words.iter().map(|w| (*w).to_owned()));
    }

    pub fn word(&mut self, word: impl Into<String>) {
        self.words.push(word.into());
    }

    pub fn positional(&mut self, value: impl Into<String>) {
        self.positionals.push(value.into());
    }

    pub fn pathspec(&mut self, value: impl Into<String>) {
        self.pathspecs.push(value.into());
    }

    /// The argv after `git` and its global options. Flags always come before positionals, and
    /// pathspecs after `--`, so no value can be read as something else.
    pub fn to_argv(&self) -> Vec<String> {
        let mut argv = self.words.clone();
        argv.extend(self.positionals.iter().cloned());
        if !self.pathspecs.is_empty() {
            argv.push("--".to_owned());
            argv.extend(self.pathspecs.iter().cloned());
        }
        argv
    }
}

/// Something that renders as words in an [`ArgList`]: every command implements it.
pub trait ToArgs {
    fn write_args(&self, out: &mut ArgList);
}

/// One value as one word.
pub trait ArgValue {
    fn to_arg(&self) -> String;
}

impl ArgValue for String {
    fn to_arg(&self) -> String {
        self.clone()
    }
}

macro_rules! display_arg {
    ($($t:ty),*) => {$(
        impl ArgValue for $t {
            fn to_arg(&self) -> String { self.to_string() }
        }
    )*};
}
display_arg!(u8, u16, u32, u64, usize, i32, i64);

impl ArgValue for std::path::PathBuf {
    fn to_arg(&self) -> String {
        self.display().to_string()
    }
}

/// A field behind a flag. `bool` is a switch, `Option` renders when set, `Vec` repeats.
pub trait Flag {
    const KIND: OptionKind;
    fn write_flag(&self, flag: &str, out: &mut ArgList);
}

/// `--long=value`, or `-s value` for a short flag.
fn flag_with_value(flag: &str, value: String, out: &mut ArgList) {
    if flag.starts_with("--") {
        out.word(format!("{flag}={value}"));
    } else {
        out.word(flag);
        out.word(value);
    }
}

impl Flag for bool {
    const KIND: OptionKind = OptionKind::Switch;
    fn write_flag(&self, flag: &str, out: &mut ArgList) {
        if *self {
            out.word(flag);
        }
    }
}

impl<T: ArgValue> Flag for Option<T> {
    const KIND: OptionKind = OptionKind::Value;
    fn write_flag(&self, flag: &str, out: &mut ArgList) {
        if let Some(v) = self {
            flag_with_value(flag, v.to_arg(), out);
        }
    }
}

impl<T: ArgValue> Flag for Vec<T> {
    const KIND: OptionKind = OptionKind::Repeated;
    fn write_flag(&self, flag: &str, out: &mut ArgList) {
        for v in self {
            flag_with_value(flag, v.to_arg(), out);
        }
    }
}

/// A field without a flag: a positional (after the flags) or a pathspec (after `--`).
pub trait Positional {
    fn values(&self) -> Vec<String>;

    fn write_positional(&self, out: &mut ArgList) {
        for v in self.values() {
            out.positional(v);
        }
    }

    fn write_pathspec(&self, out: &mut ArgList) {
        for v in self.values() {
            out.pathspec(v);
        }
    }
}

impl<T: ArgValue> Positional for Option<T> {
    fn values(&self) -> Vec<String> {
        self.iter().map(ArgValue::to_arg).collect()
    }
}

impl<T: ArgValue> Positional for Vec<T> {
    fn values(&self) -> Vec<String> {
        self.iter().map(ArgValue::to_arg).collect()
    }
}

/// Quotes one word for a shell, only when it needs it.
pub fn shell_quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,^~".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_never_look_like_flags() {
        let mut out = ArgList::default();
        Some("x".to_owned()).write_flag("--message", &mut out);
        Some("-x".to_owned()).write_flag("--message", &mut out);
        vec!["-rf".to_owned()].write_pathspec(&mut out);
        assert_eq!(out.to_argv(), ["--message=x", "--message=-x", "--", "-rf"]);
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(shell_quote("main"), "main");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote(""), "''");
    }
}
