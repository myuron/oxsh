//! Abstract syntax tree for the POSIX shell grammar (XCU 2.10.2).
//!
//! Words are kept as raw strings; quoting and expansion are handled by later
//! stages.

/// A sequence of and-or lists separated by `;`, `&` or newlines.
pub type List = Vec<ListItem>;

/// One element of a [`List`]: an and-or list and how it is terminated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub and_or: AndOr,
    /// `true` when terminated by `&` (run asynchronously).
    pub is_async: bool,
}

/// `pipeline [ (&& | ||) pipeline ]...`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndOr {
    pub first: Pipeline,
    pub rest: Vec<(AndOrOp, Pipeline)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AndOrOp {
    /// `&&`
    And,
    /// `||`
    Or,
}

/// `[!] command [ | command ]...`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipeline {
    pub negated: bool,
    pub commands: Vec<Command>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Simple(SimpleCommand),
    Compound(CompoundCommand, Vec<Redirect>),
    FunctionDef(FunctionDef),
}

/// `fname ( ) linebreak compound_command [redirect_list]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionDef {
    pub name: String,
    pub body: Box<CompoundCommand>,
    pub redirects: Vec<Redirect>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimpleCommand {
    pub assignments: Vec<Assignment>,
    /// Command name followed by its arguments.
    pub words: Vec<String>,
    pub redirects: Vec<Redirect>,
}

/// `name=value` in the prefix of a simple command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// Explicit file descriptor (IO_NUMBER), if any.
    pub fd: Option<u32>,
    pub kind: RedirectKind,
    /// Target word (file name, fd word, or here-document delimiter).
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectKind {
    /// `<`
    Input,
    /// `>`
    Output,
    /// `>|`
    Clobber,
    /// `>>`
    Append,
    /// `<&`
    DupInput,
    /// `>&`
    DupOutput,
    /// `<>`
    ReadWrite,
    /// `<<`
    HereDoc,
    /// `<<-`
    HereDocStrip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompoundCommand {
    /// `{ list ; }`
    BraceGroup(List),
    /// `( list )`
    Subshell(List),
    /// `for name [in words...] do list done`. `words` is `None` without `in`.
    For {
        var: String,
        words: Option<Vec<String>>,
        body: List,
    },
    /// `case word in [(]pattern[|pattern]...) list ;; ... esac`
    Case { word: String, items: Vec<CaseItem> },
    /// `if list then list [elif list then list]... [else list] fi`
    If {
        cond: List,
        then: List,
        elifs: Vec<(List, List)>,
        else_part: Option<List>,
    },
    /// `while list do list done`
    While { cond: List, body: List },
    /// `until list do list done`
    Until { cond: List, body: List },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseItem {
    pub patterns: Vec<String>,
    pub body: List,
}
