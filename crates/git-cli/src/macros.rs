//! The declarations every command and value type is made from.
//!
//! | Macro | You write | It generates |
//! |---|---|---|
//! | `newtype!` | names, with doc comments and a validator | the `String` newtypes, `new`, `FromStr`, `Display`, `AsRef<str>`, `ArgValue` |
//! | `value_enum!` | an enum, `Variant = "word"` | `ALL`, `as_str`, `Display`, `FromStr`, `ArgValue` |
//! | `git_args!` | a struct of flags, with its access and fixed words | the struct (`Default`), `ToArgs`, `Describe` (its schema) |
//! | `git_commands!` | the root enum, `Variant(Leaf)` | `From<Leaf>` for each leaf, `args`, `access`, `schema`, `defaults` |

/// `String` newtypes. Each names a function `fn(&str) -> bool` that says whether text is valid;
/// `FromStr` refuses anything it rejects, while `new` trusts its caller (for values git itself
/// printed).
macro_rules! newtype {
    ($( $(#[$m:meta])* $name:ident: $valid:path; )*) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(transparent))]
        pub struct $name(String);

        impl $name {
            /// Wraps text git itself printed, or that is already known to be valid.
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::str::FromStr for $name {
            type Err = $crate::types::ParseValueError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                if $valid(s) {
                    Ok(Self(s.to_owned()))
                } else {
                    Err($crate::types::ParseValueError::new(stringify!($name), s))
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl $crate::args::ArgValue for $name {
            fn to_arg(&self) -> String {
                self.0.clone()
            }
        }
    )*};
}

/// Closed sets of words git accepts or prints.
macro_rules! value_enum {
    (
        $(#[$m:meta])*
        pub enum $name:ident { $( $(#[$vm:meta])* $variant:ident = $word:literal ),* $(,)? }
    ) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $( $(#[$vm])* $variant ),* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),*];
            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $word),* }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = $crate::types::ParseValueError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($word => Ok($name::$variant),)*
                    _ => Err($crate::types::ParseValueError::new(stringify!($name), s)),
                }
            }
        }

        impl $crate::args::ArgValue for $name {
            fn to_arg(&self) -> String {
                self.as_str().to_owned()
            }
        }
    };
}

/// One git command: its access (`read` or `write`), the words it always has, and its options.
///
/// ```ignore
/// git_args! {
///     /// `git fetch`: update remote-tracking branches.
///     pub struct Fetch: write ["fetch", "--no-write-fetch-head"] {
///         pub prune: bool = "--prune",
///         pub remote: Option<RemoteName> = positional,
///     }
/// }
/// ```
///
/// A field's type decides how it renders: `bool` is a switch, `Option<T>` renders when set,
/// `Vec<T>` repeats, and `T` always renders. Long flags take their value after `=`
/// (`--format=x`), so a value can never be read as another flag. `positional` fields follow the
/// flags in field order; `pathspec` fields come last, after `--`.
macro_rules! git_args {
    (
        $(#[$m:meta])*
        pub struct $name:ident: $access:ident [$($word:expr),* $(,)?] {
            $( $(#[$fm:meta])* pub $field:ident: $ty:ty = $kind:tt ),* $(,)?
        }
    ) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name { $( $(#[$fm])* pub $field: $ty, )* }

        impl $crate::args::ToArgs for $name {
            #[allow(unused_variables)]
            fn write_args(&self, out: &mut $crate::args::ArgList) {
                out.words(&[$($word),*]);
                $( git_args!(@write out, self.$field, $kind); )*
            }
        }

        impl $crate::command::Describe for $name {
            const ACCESS: $crate::command::Access = git_args!(@access $access);
            const WORDS: &'static [&'static str] = &[$($word),*];
            fn options() -> Vec<$crate::command::OptionSpec> {
                vec![ $( git_args!(@spec $field, $ty, $kind) ),* ]
            }
        }
    };

    (@access read) => { $crate::command::Access::Read };
    (@access write) => { $crate::command::Access::Write };

    (@write $out:ident, $v:expr, positional) => { $crate::args::Positional::write_positional(&$v, $out) };
    (@write $out:ident, $v:expr, pathspec) => { $crate::args::Positional::write_pathspec(&$v, $out) };
    (@write $out:ident, $v:expr, $flag:literal) => { $crate::args::Flag::write_flag(&$v, $flag, $out) };

    (@spec $field:ident, $ty:ty, positional) => {
        $crate::command::OptionSpec { field: stringify!($field), flag: None, kind: $crate::command::OptionKind::Positional }
    };
    (@spec $field:ident, $ty:ty, pathspec) => {
        $crate::command::OptionSpec { field: stringify!($field), flag: None, kind: $crate::command::OptionKind::Pathspec }
    };
    (@spec $field:ident, $ty:ty, $flag:literal) => {
        $crate::command::OptionSpec { field: stringify!($field), flag: Some($flag), kind: <$ty as $crate::args::Flag>::KIND }
    };
}

/// The root of the command tree: one variant per command, each wrapping its leaf.
macro_rules! git_commands {
    (
        $(#[$m:meta])*
        pub enum $name:ident { $( $(#[$vm:meta])* $variant:ident($leaf:ty) ),* $(,)? }
    ) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum $name { $( $(#[$vm])* $variant($leaf) ),* }

        $( impl From<$leaf> for $name {
            fn from(command: $leaf) -> Self { Self::$variant(command) }
        } )*

        impl $name {
            /// The words after `git` (and its global options).
            pub fn args(&self) -> $crate::args::ArgList {
                let mut out = $crate::args::ArgList::default();
                match self { $( Self::$variant(c) => $crate::args::ToArgs::write_args(c, &mut out) ),* }
                out
            }

            /// Whether it only reads the repository, or may change it.
            pub fn access(&self) -> $crate::command::Access {
                match self { $( Self::$variant(_) => <$leaf as $crate::command::Describe>::ACCESS ),* }
            }

            /// Every command the model can produce, with every option it may emit.
            pub fn schema() -> Vec<$crate::command::CommandSchema> {
                vec![ $( $crate::command::CommandSchema::of::<$leaf>(stringify!($variant)) ),* ]
            }

            /// Every command with its default options: for tests that go through all of them.
            pub fn defaults() -> Vec<Self> {
                vec![ $( Self::$variant(<$leaf>::default()) ),* ]
            }
        }
    };
}
