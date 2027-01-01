//! The marks of a comment: what TLA+ cannot say, on comment lines that start with `@`.

/// The marks there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarkKind {
    Code,
    Test,
    Invariant,
    Assumption,
    Checking,
    ComputedOnly,
    ExpectedToFail,
    StateFunction,
    Action,
    Reads,
    Changes,
    BuiltFrom,
    Precondition,
    Guard,
    CoveredBy,
    OneStep,
    Eventually,
    Actor,
    Person,
    Service,
    Program,
    Served,
}

/// What follows a mark on its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkContent {
    Nothing,
    /// `path::Item`.
    Reference,
    /// Names between commas.
    Names,
    Sentence,
    /// One name, or nothing.
    OptionalName,
    /// One name, then a sentence.
    NameAndReason,
    /// The name of an actor, or several between spaces: what is wrong with them is told with the
    /// declared actors.
    ActorNames,
}

impl MarkKind {
    const ALL: [MarkKind; 22] = [
        MarkKind::Code,
        MarkKind::Test,
        MarkKind::Invariant,
        MarkKind::Assumption,
        MarkKind::Checking,
        MarkKind::ComputedOnly,
        MarkKind::ExpectedToFail,
        MarkKind::StateFunction,
        MarkKind::Action,
        MarkKind::Reads,
        MarkKind::Changes,
        MarkKind::BuiltFrom,
        MarkKind::Precondition,
        MarkKind::Guard,
        MarkKind::CoveredBy,
        MarkKind::OneStep,
        MarkKind::Eventually,
        MarkKind::Actor,
        MarkKind::Person,
        MarkKind::Service,
        MarkKind::Program,
        MarkKind::Served,
    ];

    pub fn written(self) -> &'static str {
        match self {
            MarkKind::Code => "@code",
            MarkKind::Test => "@test",
            MarkKind::Invariant => "@invariant",
            MarkKind::Assumption => "@assumption",
            MarkKind::Checking => "@checking",
            MarkKind::ComputedOnly => "@computed_only",
            MarkKind::ExpectedToFail => "@expected_to_fail",
            MarkKind::StateFunction => "@state_function",
            MarkKind::Action => "@action",
            MarkKind::Reads => "@reads",
            MarkKind::Changes => "@changes",
            MarkKind::BuiltFrom => "@built_from",
            MarkKind::Precondition => "@precondition",
            MarkKind::Guard => "@guard",
            MarkKind::CoveredBy => "@covered_by",
            MarkKind::OneStep => "@one_step",
            MarkKind::Eventually => "@eventually",
            MarkKind::Actor => "@actor",
            MarkKind::Person => "@person",
            MarkKind::Service => "@service",
            MarkKind::Program => "@program",
            MarkKind::Served => "@served",
        }
    }

    fn content(self) -> MarkContent {
        match self {
            MarkKind::Code | MarkKind::Test => MarkContent::Reference,
            MarkKind::Invariant
            | MarkKind::Eventually
            | MarkKind::Guard
            | MarkKind::Checking
            | MarkKind::ComputedOnly
            | MarkKind::ExpectedToFail
            | MarkKind::StateFunction
            | MarkKind::Action => MarkContent::Nothing,
            MarkKind::Reads | MarkKind::Changes | MarkKind::BuiltFrom => MarkContent::Names,
            MarkKind::Precondition | MarkKind::OneStep => MarkContent::Sentence,
            MarkKind::Assumption => MarkContent::OptionalName,
            MarkKind::CoveredBy | MarkKind::Person | MarkKind::Service | MarkKind::Program => {
                MarkContent::NameAndReason
            }
            MarkKind::Actor | MarkKind::Served => MarkContent::ActorNames,
        }
    }

    /// Whether a comment line after the mark goes on with it.
    pub fn goes_on(self) -> bool {
        matches!(
            self.content(),
            MarkContent::Names | MarkContent::Sentence | MarkContent::NameAndReason
        )
    }
}

/// A mark as written, with what follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mark {
    pub kind: MarkKind,
    /// What follows the mark on its line, and on the lines that go on with it.
    pub content: String,
    pub line: usize,
}

impl Mark {
    /// Reads a comment line that starts with `@`; the error says what is wrong with it.
    pub fn read(text: &str, line: usize) -> Result<Mark, String> {
        let (written, content): (&str, &str) =
            text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let Some(kind) = MarkKind::ALL
            .into_iter()
            .find(|kind: &MarkKind| kind.written() == written)
        else {
            return Err(format!("the mark {written} does not exist"));
        };
        Ok(Mark {
            kind,
            content: content.trim().to_string(),
            line,
        })
    }

    /// What is wrong with what follows the mark, if something is.
    pub fn wrong_content(&self) -> Option<String> {
        let written: &str = self.kind.written();
        let is_right: bool = match self.kind.content() {
            MarkContent::Nothing => self.content.is_empty(),
            MarkContent::ActorNames => true,
            MarkContent::Names | MarkContent::Sentence => !self.content.is_empty(),
            MarkContent::OptionalName => !self.content.contains(char::is_whitespace),
            MarkContent::NameAndReason => self.name_and_reason().is_some(),
            MarkContent::Reference => {
                self.content
                    .split_once("::")
                    .is_some_and(|(path, item_name): (&str, &str)| {
                        !path.is_empty() && !item_name.is_empty()
                    })
            }
        };
        if is_right {
            return None;
        }
        Some(match self.kind.content() {
            MarkContent::ActorNames => return None,
            MarkContent::Nothing => format!(
                "{written} is followed by \"{}\", and nothing may follow it",
                self.content
            ),
            MarkContent::Names => format!("{written} names nothing"),
            MarkContent::Sentence => format!("{written} has no sentence"),
            MarkContent::OptionalName => {
                format!("what follows {written} is a name, one word")
            }
            MarkContent::NameAndReason => {
                format!("{written} is not followed by a name and a reason")
            }
            MarkContent::Reference => {
                format!("{written} {} is not written path::name", self.content)
            }
        })
    }

    /// The name the mark gives and the reason after it.
    pub fn name_and_reason(&self) -> Option<(&str, &str)> {
        self.content.split_once(char::is_whitespace)
    }

    /// The names the mark lists.
    pub fn names(&self) -> Vec<&str> {
        self.content
            .split(',')
            .map(str::trim)
            .filter(|name: &&str| !name.is_empty())
            .collect()
    }
}
