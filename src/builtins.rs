//! The single source of truth for XE's built-in functions: names, arities and types.
//! The linker, the semantic analyzer and the code generator all read from here.

use crate::ast::XeType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builtin {
    Print,
    Input,
    Length,
    Type,
    Convert,
    Append,
    Pop,
    Insert,
    Remove,
    Keys,
    Values,
    HasKey,
    Contains,
    Split,
    Join,
    Range,
    Upper,
    Lower,
    Trim,
    Replace,
    StartsWith,
    EndsWith,
    Find,
    Abs,
    Round,
    Floor,
    Ceil,
    Sqrt,
    Min,
    Max,
    Sum,
    Sort,
    Reverse,
    Copy,
    Set,
    Add,
    Union,
    Intersection,
    Difference,
    Random,
    Args,
    Flags,
    LogDebug,
    LogInfo,
    LogWarn,
    LogError,
    LogLevel,
    LogTo,
    Exit,
    ReadFile,
    WriteFile,
    AppendFile,
    FileExists,
    Error,
    ErrorIs,
    Rethrow,
    Items,
    Enumerate,
    Zip,
    Write,
    Eprint,
    ReadLine,
    ReadAll,
    Env,
    Run,
    Shell,
    Cwd,
    Platform,
    Time,
    Clock,
    Sleep,
    Date,
    FormatDate,
    Timestamp,
    ReadLines,
    ReadBytes,
    WriteBytes,
    AppendBytes,
    ListDir,
    MakeDir,
    RemoveFile,
    RemoveDir,
    Rename,
    CopyFile,
    IsFile,
    IsDir,
    FileSize,
    FileModified,
    PathJoin,
    PathName,
    PathParent,
    PathStem,
    PathExtension,
    AbsolutePath,
    TempDir,
    Ord,
    Chr,
    PadLeft,
    PadRight,
    Format,
    IsDigit,
    IsAlpha,
    IsSpace,
    TrimStart,
    TrimEnd,
    Count,
    ParseInt,
    ToBytes,
    FromBytes,
    ToJson,
    FromJson,
    ToCsv,
    FromCsv,
    HttpGet,
    HttpPost,
    HttpRequest,
    UrlEncode,
    UrlDecode,
    HtmlEscape,
    TcpConnect,
    TcpListen,
    TcpAccept,
    TcpSend,
    TcpReceive,
    TcpReceiveLine,
    TcpClose,
    HttpServe,
    Spawn,
    Wait,
    Parallel,
    Channel,
    Send,
    Receive,
    Close,
    RegexTest,
    RegexFind,
    RegexFindAll,
    RegexReplace,
    RegexSplit,
    Get,
    Any,
    All,
    Gcd,
    Lcm,
    Pow,
    Divmod,
    Isqrt,
    Fraction,
    Numerator,
    Denominator,
    Permutations,
    Combinations,
    Product,
    Hex,
    Oct,
    Bin,
    Log,
    Exp,
    Sin,
    Cos,
    Setdefault,
    Sorted,
    ToList,
    IndexOf,
    HeapPush,
    HeapPop,
    MinBy,
    MaxBy,
    Sha256,
    Sha384,
    Md5,
    Base64Encode,
    Base64Decode,
    SecureRandom,
    RandomBytes,
    Assert,
    AssertEqual,
}

/// Optional parts of the runtime. A module's source is added to a compiled program only
/// when the program uses one of its builtins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StdModule {
    Io,
    Sys,
    Fs,
    Text,
    Json,
    Csv,
    Net,
    Server,
    Task,
    Debug,
    Regex,
    Crypto,
    Math,
    Rust,
}

impl StdModule {
    pub fn needs(self) -> &'static [StdModule] {
        match self {
            StdModule::Server => &[StdModule::Net, StdModule::Json],
            _ => &[],
        }
    }

    pub fn source(self) -> &'static str {
        match self {
            StdModule::Io => include_str!("runtime/std_io.rs"),
            StdModule::Sys => include_str!("runtime/std_sys.rs"),
            StdModule::Fs => include_str!("runtime/std_fs.rs"),
            StdModule::Text => include_str!("runtime/std_text.rs"),
            StdModule::Json => include_str!("runtime/std_json.rs"),
            StdModule::Csv => include_str!("runtime/std_csv.rs"),
            StdModule::Net => include_str!("runtime/std_net.rs"),
            StdModule::Server => include_str!("runtime/std_server.rs"),
            StdModule::Task => include_str!("runtime/std_task.rs"),
            StdModule::Debug => include_str!("runtime/std_debug.rs"),
            StdModule::Regex => include_str!("runtime/std_regex.rs"),
            StdModule::Crypto => include_str!("runtime/std_crypto.rs"),
            StdModule::Math => include_str!("runtime/std_math.rs"),
            StdModule::Rust => include_str!("runtime/std_rust.rs"),
        }
    }
}

pub struct Signature {
    pub min_args: usize,
    /// `None` means the function accepts any number of arguments.
    pub max_args: Option<usize>,
    /// Expected type of each parameter; variadic arguments use the last entry.
    pub params: Vec<XeType>,
    pub return_type: XeType,
}

impl Signature {
    pub fn param_type(&self, index: usize) -> XeType {
        self.params
            .get(index)
            .or(self.params.last())
            .cloned()
            .unwrap_or(XeType::Unknown)
    }

    pub fn accepts(&self, count: usize) -> bool {
        count >= self.min_args
            && match self.max_args {
                Some(max) => count <= max,
                None => true,
            }
    }

    pub fn describe_arity(&self) -> String {
        match self.max_args {
            Some(max) if max == self.min_args => max.to_string(),
            Some(max) => format!("{} to {}", self.min_args, max),
            None => format!("at least {}", self.min_args),
        }
    }
}

impl Builtin {
    pub const ALL: &'static [Builtin] = &[
        Builtin::Print,
        Builtin::Input,
        Builtin::Length,
        Builtin::Type,
        Builtin::Convert,
        Builtin::Append,
        Builtin::Pop,
        Builtin::Insert,
        Builtin::Remove,
        Builtin::Keys,
        Builtin::Values,
        Builtin::HasKey,
        Builtin::Contains,
        Builtin::Split,
        Builtin::Join,
        Builtin::Range,
        Builtin::Upper,
        Builtin::Lower,
        Builtin::Trim,
        Builtin::Replace,
        Builtin::StartsWith,
        Builtin::EndsWith,
        Builtin::Find,
        Builtin::Abs,
        Builtin::Round,
        Builtin::Floor,
        Builtin::Ceil,
        Builtin::Sqrt,
        Builtin::Min,
        Builtin::Max,
        Builtin::Sum,
        Builtin::Sort,
        Builtin::Reverse,
        Builtin::Copy,
        Builtin::Set,
        Builtin::Add,
        Builtin::Union,
        Builtin::Intersection,
        Builtin::Difference,
        Builtin::Random,
        Builtin::Args,
        Builtin::Flags,
        Builtin::LogDebug,
        Builtin::LogInfo,
        Builtin::LogWarn,
        Builtin::LogError,
        Builtin::LogLevel,
        Builtin::LogTo,
        Builtin::Exit,
        Builtin::ReadFile,
        Builtin::WriteFile,
        Builtin::AppendFile,
        Builtin::FileExists,
        Builtin::Error,
        Builtin::ErrorIs,
        Builtin::Rethrow,
        Builtin::Items,
        Builtin::Enumerate,
        Builtin::Zip,
        Builtin::Write,
        Builtin::Eprint,
        Builtin::ReadLine,
        Builtin::ReadAll,
        Builtin::Env,
        Builtin::Run,
        Builtin::Shell,
        Builtin::Cwd,
        Builtin::Platform,
        Builtin::Time,
        Builtin::Clock,
        Builtin::Sleep,
        Builtin::Date,
        Builtin::FormatDate,
        Builtin::Timestamp,
        Builtin::ReadLines,
        Builtin::ReadBytes,
        Builtin::WriteBytes,
        Builtin::AppendBytes,
        Builtin::ListDir,
        Builtin::MakeDir,
        Builtin::RemoveFile,
        Builtin::RemoveDir,
        Builtin::Rename,
        Builtin::CopyFile,
        Builtin::IsFile,
        Builtin::IsDir,
        Builtin::FileSize,
        Builtin::FileModified,
        Builtin::PathJoin,
        Builtin::PathName,
        Builtin::PathParent,
        Builtin::PathStem,
        Builtin::PathExtension,
        Builtin::AbsolutePath,
        Builtin::TempDir,
        Builtin::Ord,
        Builtin::Chr,
        Builtin::PadLeft,
        Builtin::PadRight,
        Builtin::Format,
        Builtin::IsDigit,
        Builtin::IsAlpha,
        Builtin::IsSpace,
        Builtin::TrimStart,
        Builtin::TrimEnd,
        Builtin::Count,
        Builtin::ParseInt,
        Builtin::ToBytes,
        Builtin::FromBytes,
        Builtin::ToJson,
        Builtin::FromJson,
        Builtin::ToCsv,
        Builtin::FromCsv,
        Builtin::HttpGet,
        Builtin::HttpPost,
        Builtin::HttpRequest,
        Builtin::UrlEncode,
        Builtin::UrlDecode,
        Builtin::HtmlEscape,
        Builtin::TcpConnect,
        Builtin::TcpListen,
        Builtin::TcpAccept,
        Builtin::TcpSend,
        Builtin::TcpReceive,
        Builtin::TcpReceiveLine,
        Builtin::TcpClose,
        Builtin::HttpServe,
        Builtin::Spawn,
        Builtin::Wait,
        Builtin::Parallel,
        Builtin::Channel,
        Builtin::Send,
        Builtin::Receive,
        Builtin::Close,
        Builtin::RegexTest,
        Builtin::RegexFind,
        Builtin::RegexFindAll,
        Builtin::RegexReplace,
        Builtin::RegexSplit,
        Builtin::Get,
        Builtin::Any,
        Builtin::All,
        Builtin::Gcd,
        Builtin::Lcm,
        Builtin::Pow,
        Builtin::Divmod,
        Builtin::Isqrt,
        Builtin::Fraction,
        Builtin::Numerator,
        Builtin::Denominator,
        Builtin::Permutations,
        Builtin::Combinations,
        Builtin::Product,
        Builtin::Hex,
        Builtin::Oct,
        Builtin::Bin,
        Builtin::Log,
        Builtin::Exp,
        Builtin::Sin,
        Builtin::Cos,
        Builtin::Setdefault,
        Builtin::Sorted,
        Builtin::ToList,
        Builtin::IndexOf,
        Builtin::HeapPush,
        Builtin::HeapPop,
        Builtin::Sha256,
        Builtin::Sha384,
        Builtin::Md5,
        Builtin::Base64Encode,
        Builtin::Base64Decode,
        Builtin::SecureRandom,
        Builtin::RandomBytes,
        Builtin::Assert,
        Builtin::AssertEqual,
    ];

    pub fn from_name(name: &str) -> Option<Builtin> {
        Self::ALL.iter().copied().find(|builtin| builtin.name() == name)
    }

    pub fn takes_key(self) -> bool {
        matches!(self, Builtin::Sort | Builtin::Sorted | Builtin::Min | Builtin::Max)
    }

    pub fn is_builtin(name: &str) -> bool {
        Self::from_name(name).is_some()
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Print => "print",
            Builtin::Input => "input",
            Builtin::Length => "length",
            Builtin::Type => "type",
            Builtin::Convert => "convert",
            Builtin::Append => "append",
            Builtin::Pop => "pop",
            Builtin::Insert => "insert",
            Builtin::Remove => "remove",
            Builtin::Keys => "keys",
            Builtin::Values => "values",
            Builtin::HasKey => "has_key",
            Builtin::Contains => "contains",
            Builtin::Split => "split",
            Builtin::Join => "join",
            Builtin::Range => "range",
            Builtin::Upper => "upper",
            Builtin::Lower => "lower",
            Builtin::Trim => "trim",
            Builtin::Replace => "replace",
            Builtin::StartsWith => "starts_with",
            Builtin::EndsWith => "ends_with",
            Builtin::Find => "find",
            Builtin::Abs => "abs",
            Builtin::Round => "round",
            Builtin::Floor => "floor",
            Builtin::Ceil => "ceil",
            Builtin::Sqrt => "sqrt",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Sum => "sum",
            Builtin::Sort => "sort",
            Builtin::Reverse => "reverse",
            Builtin::Copy => "copy",
            Builtin::Set => "set",
            Builtin::Add => "add",
            Builtin::Union => "union",
            Builtin::Intersection => "intersection",
            Builtin::Difference => "difference",
            Builtin::Random => "random",
            Builtin::Args => "args",
            Builtin::Flags => "flags",
            Builtin::LogDebug => "log_debug",
            Builtin::LogInfo => "log_info",
            Builtin::LogWarn => "log_warn",
            Builtin::LogError => "log_error",
            Builtin::LogLevel => "log_level",
            Builtin::LogTo => "log_to",
            Builtin::Exit => "exit",
            Builtin::ReadFile => "read_file",
            Builtin::WriteFile => "write_file",
            Builtin::AppendFile => "append_file",
            Builtin::FileExists => "file_exists",
            Builtin::Error => "error",
            Builtin::ErrorIs => "0error_is",
            Builtin::Rethrow => "0rethrow",
            Builtin::Items => "items",
            Builtin::Enumerate => "enumerate",
            Builtin::Zip => "zip",
            Builtin::Write => "write",
            Builtin::Eprint => "eprint",
            Builtin::ReadLine => "read_line",
            Builtin::ReadAll => "read_all",
            Builtin::Env => "env",
            Builtin::Run => "run",
            Builtin::Shell => "shell",
            Builtin::Cwd => "cwd",
            Builtin::Platform => "platform",
            Builtin::Time => "time",
            Builtin::Clock => "clock",
            Builtin::Sleep => "sleep",
            Builtin::Date => "date",
            Builtin::FormatDate => "format_date",
            Builtin::Timestamp => "timestamp",
            Builtin::ReadLines => "read_lines",
            Builtin::ReadBytes => "read_bytes",
            Builtin::WriteBytes => "write_bytes",
            Builtin::AppendBytes => "append_bytes",
            Builtin::ListDir => "list_dir",
            Builtin::MakeDir => "make_dir",
            Builtin::RemoveFile => "remove_file",
            Builtin::RemoveDir => "remove_dir",
            Builtin::Rename => "rename",
            Builtin::CopyFile => "copy_file",
            Builtin::IsFile => "is_file",
            Builtin::IsDir => "is_dir",
            Builtin::FileSize => "file_size",
            Builtin::FileModified => "file_modified",
            Builtin::PathJoin => "path_join",
            Builtin::PathName => "path_name",
            Builtin::PathParent => "path_parent",
            Builtin::PathStem => "path_stem",
            Builtin::PathExtension => "path_extension",
            Builtin::AbsolutePath => "absolute_path",
            Builtin::TempDir => "temp_dir",
            Builtin::Ord => "ord",
            Builtin::Chr => "chr",
            Builtin::PadLeft => "pad_left",
            Builtin::PadRight => "pad_right",
            Builtin::Format => "format",
            Builtin::IsDigit => "is_digit",
            Builtin::IsAlpha => "is_alpha",
            Builtin::IsSpace => "is_space",
            Builtin::TrimStart => "trim_start",
            Builtin::TrimEnd => "trim_end",
            Builtin::Count => "count",
            Builtin::ParseInt => "parse_int",
            Builtin::ToBytes => "to_bytes",
            Builtin::FromBytes => "from_bytes",
            Builtin::ToJson => "to_json",
            Builtin::FromJson => "from_json",
            Builtin::ToCsv => "to_csv",
            Builtin::FromCsv => "from_csv",
            Builtin::HttpGet => "http_get",
            Builtin::HttpPost => "http_post",
            Builtin::HttpRequest => "http_request",
            Builtin::UrlEncode => "url_encode",
            Builtin::UrlDecode => "url_decode",
            Builtin::HtmlEscape => "html_escape",
            Builtin::TcpConnect => "tcp_connect",
            Builtin::TcpListen => "tcp_listen",
            Builtin::TcpAccept => "tcp_accept",
            Builtin::TcpSend => "tcp_send",
            Builtin::TcpReceive => "tcp_receive",
            Builtin::TcpReceiveLine => "tcp_receive_line",
            Builtin::TcpClose => "tcp_close",
            Builtin::HttpServe => "http_serve",
            Builtin::Spawn => "spawn",
            Builtin::Wait => "wait",
            Builtin::Parallel => "parallel",
            Builtin::Channel => "channel",
            Builtin::Send => "send",
            Builtin::Receive => "receive",
            Builtin::Close => "close",
            Builtin::RegexTest => "regex_test",
            Builtin::RegexFind => "regex_find",
            Builtin::RegexFindAll => "regex_find_all",
            Builtin::RegexReplace => "regex_replace",
            Builtin::RegexSplit => "regex_split",
            Builtin::Get => "get",
            Builtin::Any => "any",
            Builtin::All => "all",
            Builtin::Gcd => "gcd",
            Builtin::Lcm => "lcm",
            Builtin::Pow => "pow",
            Builtin::Divmod => "divmod",
            Builtin::Isqrt => "isqrt",
            Builtin::Fraction => "fraction",
            Builtin::Numerator => "numerator",
            Builtin::Denominator => "denominator",
            Builtin::Permutations => "permutations",
            Builtin::Combinations => "combinations",
            Builtin::Product => "product",
            Builtin::Hex => "hex",
            Builtin::Oct => "oct",
            Builtin::Bin => "bin",
            Builtin::Log => "log",
            Builtin::Exp => "exp",
            Builtin::Sin => "sin",
            Builtin::Cos => "cos",
            Builtin::Setdefault => "setdefault",
            Builtin::Sorted => "sorted",
            Builtin::ToList => "list",
            Builtin::IndexOf => "index_of",
            Builtin::HeapPush => "heap_push",
            Builtin::HeapPop => "heap_pop",
            Builtin::MinBy => "min_by",
            Builtin::MaxBy => "max_by",
            Builtin::Sha256 => "sha256",
            Builtin::Sha384 => "sha384",
            Builtin::Md5 => "md5",
            Builtin::Base64Encode => "base64_encode",
            Builtin::Base64Decode => "base64_decode",
            Builtin::SecureRandom => "secure_random",
            Builtin::RandomBytes => "random_bytes",
            Builtin::Assert => "assert",
            Builtin::AssertEqual => "assert_equal",
        }
    }

    /// The optional runtime module that implements this builtin, if it is not in the core prelude.
    pub fn module(self) -> Option<StdModule> {
        match self {
            Builtin::Write
            | Builtin::Eprint
            | Builtin::ReadLine
            | Builtin::ReadAll => Some(StdModule::Io),
            Builtin::Env
            | Builtin::Flags
            | Builtin::LogDebug
            | Builtin::LogInfo
            | Builtin::LogWarn
            | Builtin::LogError
            | Builtin::LogLevel
            | Builtin::LogTo
            | Builtin::Run
            | Builtin::Shell
            | Builtin::Cwd
            | Builtin::Platform
            | Builtin::Time
            | Builtin::Clock
            | Builtin::Sleep
            | Builtin::Date
            | Builtin::FormatDate
            | Builtin::Timestamp => Some(StdModule::Sys),
            Builtin::ReadLines
            | Builtin::ReadBytes
            | Builtin::WriteBytes
            | Builtin::AppendBytes
            | Builtin::ListDir
            | Builtin::MakeDir
            | Builtin::RemoveFile
            | Builtin::RemoveDir
            | Builtin::Rename
            | Builtin::CopyFile
            | Builtin::IsFile
            | Builtin::IsDir
            | Builtin::FileSize
            | Builtin::FileModified
            | Builtin::PathJoin
            | Builtin::PathName
            | Builtin::PathParent
            | Builtin::PathStem
            | Builtin::PathExtension
            | Builtin::AbsolutePath
            | Builtin::TempDir => Some(StdModule::Fs),
            Builtin::Ord
            | Builtin::Chr
            | Builtin::PadLeft
            | Builtin::PadRight
            | Builtin::Format
            | Builtin::IsDigit
            | Builtin::IsAlpha
            | Builtin::IsSpace
            | Builtin::TrimStart
            | Builtin::TrimEnd
            | Builtin::Count
            | Builtin::ParseInt
            | Builtin::ToBytes
            | Builtin::FromBytes => Some(StdModule::Text),
            Builtin::ToJson
            | Builtin::FromJson => Some(StdModule::Json),
            Builtin::ToCsv | Builtin::FromCsv => Some(StdModule::Csv),
            Builtin::HttpGet
            | Builtin::HttpPost
            | Builtin::HttpRequest
            | Builtin::UrlEncode
            | Builtin::UrlDecode
            | Builtin::HtmlEscape
            | Builtin::TcpConnect
            | Builtin::TcpListen
            | Builtin::TcpAccept
            | Builtin::TcpSend
            | Builtin::TcpReceive
            | Builtin::TcpReceiveLine
            | Builtin::TcpClose => Some(StdModule::Net),
            Builtin::HttpServe => Some(StdModule::Server),
            Builtin::Spawn
            | Builtin::Wait
            | Builtin::Parallel
            | Builtin::Channel
            | Builtin::Send
            | Builtin::Receive
            | Builtin::Close => Some(StdModule::Task),
            Builtin::RegexTest
            | Builtin::RegexFind
            | Builtin::RegexFindAll
            | Builtin::RegexReplace
            | Builtin::RegexSplit => Some(StdModule::Regex),
            Builtin::Sha256
            | Builtin::Sha384
            | Builtin::Md5
            | Builtin::Base64Encode
            | Builtin::Base64Decode
            | Builtin::SecureRandom
            | Builtin::RandomBytes => Some(StdModule::Crypto),
            Builtin::Pow
            | Builtin::Divmod
            | Builtin::Isqrt
            | Builtin::Fraction
            | Builtin::Numerator
            | Builtin::Denominator
            | Builtin::Permutations
            | Builtin::Combinations
            | Builtin::Product
            | Builtin::Hex
            | Builtin::Oct
            | Builtin::Bin
            | Builtin::Log
            | Builtin::Exp
            | Builtin::Sin
            | Builtin::Cos => Some(StdModule::Math),
            _ => None,
        }
    }

    pub fn signature(self) -> Signature {
        use XeType::{Boolean, List, Map, Number, Text, Unknown, Void};
        let sig = |min_args: usize, max_args: Option<usize>, params: Vec<XeType>, return_type: XeType| {
            Signature {
                min_args,
                max_args,
                params,
                return_type,
            }
        };
        match self {
            Builtin::Print => sig(0, None, vec![Unknown], Void),
            Builtin::Input => sig(0, Some(1), vec![Text], Text),
            Builtin::Length => sig(1, Some(1), vec![Unknown], Number),
            Builtin::Type => sig(1, Some(1), vec![Unknown], Text),
            Builtin::Convert => sig(2, Some(2), vec![Unknown, Text], Unknown),
            Builtin::Append => sig(2, Some(2), vec![List, Unknown], List),
            Builtin::Pop => sig(1, Some(2), vec![List, Number], Unknown),
            Builtin::Insert => sig(3, Some(3), vec![List, Number, Unknown], Void),
            Builtin::Remove => sig(2, Some(2), vec![Unknown, Unknown], Unknown),
            Builtin::Keys => sig(1, Some(1), vec![Unknown], List),
            Builtin::Values => sig(1, Some(1), vec![Unknown], List),
            Builtin::HasKey => sig(2, Some(2), vec![Unknown, Unknown], Boolean),
            Builtin::Contains => sig(2, Some(2), vec![Unknown, Unknown], Boolean),
            Builtin::Split => sig(1, Some(2), vec![Text, Text], List),
            Builtin::Join => sig(2, Some(2), vec![List, Text], Text),
            Builtin::Range => sig(1, Some(3), vec![Number, Number, Number], List),
            Builtin::Upper | Builtin::Lower | Builtin::Trim => sig(1, Some(1), vec![Text], Text),
            Builtin::Replace => sig(3, Some(3), vec![Text, Text, Text], Text),
            Builtin::StartsWith | Builtin::EndsWith => sig(2, Some(2), vec![Text, Text], Boolean),
            Builtin::Find => sig(2, Some(2), vec![Text, Text], Number),
            Builtin::Abs | Builtin::Floor | Builtin::Ceil | Builtin::Sqrt => {
                sig(1, Some(1), vec![Number], Number)
            }
            Builtin::Round => sig(1, Some(2), vec![Number, Number], Number),
            Builtin::Min | Builtin::Max => sig(1, None, vec![Unknown], Unknown),
            Builtin::Sum => sig(1, Some(1), vec![Unknown], Number),
            Builtin::Sort | Builtin::Reverse => sig(1, Some(1), vec![List], List),
            Builtin::Copy => sig(1, Some(1), vec![Unknown], Unknown),
            Builtin::Set => sig(0, Some(1), vec![Unknown], Unknown),
            Builtin::Add => sig(2, Some(2), vec![Unknown, Unknown], Boolean),
            Builtin::Union | Builtin::Intersection | Builtin::Difference => {
                sig(2, Some(2), vec![Unknown, Unknown], Unknown)
            }
            Builtin::Random => sig(0, Some(0), vec![], Number),
            Builtin::Args => sig(0, Some(0), vec![], List),
            Builtin::Flags => sig(1, Some(2), vec![Unknown, Unknown], List),
            Builtin::LogDebug | Builtin::LogInfo | Builtin::LogWarn | Builtin::LogError => {
                sig(0, None, vec![Unknown], Void)
            }
            Builtin::LogLevel => sig(1, Some(1), vec![Text], Void),
            Builtin::LogTo => sig(1, Some(1), vec![Unknown], Void),
            Builtin::Exit => sig(0, Some(1), vec![Number], Void),
            Builtin::ReadFile => sig(1, Some(1), vec![Text], Text),
            Builtin::WriteFile | Builtin::AppendFile => sig(2, Some(2), vec![Text, Text], Void),
            Builtin::FileExists => sig(1, Some(1), vec![Text], Boolean),
            Builtin::Error => sig(1, Some(2), vec![Unknown, Unknown], Void),
            Builtin::ErrorIs => sig(1, Some(1), vec![Unknown], Boolean),
            Builtin::Rethrow => sig(1, Some(1), vec![Unknown], Void),
            Builtin::Items => sig(1, Some(1), vec![Unknown], List),
            Builtin::Enumerate => sig(1, Some(2), vec![Unknown, Number], List),
            Builtin::Zip => sig(1, None, vec![Unknown], List),
            Builtin::Write => sig(0, None, vec![Unknown], Void),
            Builtin::Eprint => sig(0, None, vec![Unknown], Void),
            Builtin::ReadLine => sig(0, Some(0), vec![], Unknown),
            Builtin::ReadAll => sig(0, Some(0), vec![], Text),
            Builtin::Env => sig(0, Some(2), vec![Text, Unknown], Unknown),
            Builtin::Run => sig(1, Some(3), vec![Text, List, Text], Map),
            Builtin::Shell => sig(1, Some(2), vec![Text, Text], Map),
            Builtin::Cwd => sig(0, Some(0), vec![], Text),
            Builtin::Platform => sig(0, Some(0), vec![], Text),
            Builtin::Time => sig(0, Some(0), vec![], Number),
            Builtin::Clock => sig(0, Some(0), vec![], Number),
            Builtin::Sleep => sig(1, Some(1), vec![Number], Void),
            Builtin::Date => sig(0, Some(2), vec![Number, Text], Map),
            Builtin::FormatDate => sig(2, Some(3), vec![Number, Text, Text], Text),
            Builtin::Timestamp => sig(3, Some(7), vec![Number, Number, Number, Number, Number, Number, Text], Number),
            Builtin::ReadLines => sig(1, Some(1), vec![Text], List),
            Builtin::ReadBytes => sig(1, Some(1), vec![Text], List),
            Builtin::WriteBytes => sig(2, Some(2), vec![Text, List], Void),
            Builtin::AppendBytes => sig(2, Some(2), vec![Text, List], Void),
            Builtin::ListDir => sig(1, Some(1), vec![Text], List),
            Builtin::MakeDir => sig(1, Some(1), vec![Text], Void),
            Builtin::RemoveFile => sig(1, Some(1), vec![Text], Void),
            Builtin::RemoveDir => sig(1, Some(2), vec![Text, Boolean], Void),
            Builtin::Rename => sig(2, Some(2), vec![Text, Text], Void),
            Builtin::CopyFile => sig(2, Some(2), vec![Text, Text], Void),
            Builtin::IsFile => sig(1, Some(1), vec![Text], Boolean),
            Builtin::IsDir => sig(1, Some(1), vec![Text], Boolean),
            Builtin::FileSize => sig(1, Some(1), vec![Text], Number),
            Builtin::FileModified => sig(1, Some(1), vec![Text], Number),
            Builtin::PathJoin => sig(1, None, vec![Unknown], Text),
            Builtin::PathName => sig(1, Some(1), vec![Text], Text),
            Builtin::PathParent => sig(1, Some(1), vec![Text], Text),
            Builtin::PathStem => sig(1, Some(1), vec![Text], Text),
            Builtin::PathExtension => sig(1, Some(1), vec![Text], Text),
            Builtin::AbsolutePath => sig(1, Some(1), vec![Text], Text),
            Builtin::TempDir => sig(0, Some(0), vec![], Text),
            Builtin::Ord => sig(1, Some(1), vec![Text], Number),
            Builtin::Chr => sig(1, Some(1), vec![Number], Text),
            Builtin::PadLeft => sig(2, Some(3), vec![Text, Number, Text], Text),
            Builtin::PadRight => sig(2, Some(3), vec![Text, Number, Text], Text),
            Builtin::Format => sig(2, Some(2), vec![Unknown, Text], Text),
            Builtin::IsDigit => sig(1, Some(1), vec![Text], Boolean),
            Builtin::IsAlpha => sig(1, Some(1), vec![Text], Boolean),
            Builtin::IsSpace => sig(1, Some(1), vec![Text], Boolean),
            Builtin::TrimStart => sig(1, Some(1), vec![Text], Text),
            Builtin::TrimEnd => sig(1, Some(1), vec![Text], Text),
            Builtin::Count => sig(2, Some(2), vec![Unknown, Unknown], Number),
            Builtin::ParseInt => sig(1, Some(2), vec![Text, Number], Number),
            Builtin::ToBytes => sig(1, Some(1), vec![Text], List),
            Builtin::FromBytes => sig(1, Some(1), vec![List], Text),
            Builtin::ToJson => sig(1, Some(2), vec![Unknown, Number], Text),
            Builtin::FromJson => sig(1, Some(1), vec![Text], Unknown),
            Builtin::ToCsv => sig(1, Some(1), vec![Unknown], Text),
            Builtin::FromCsv => sig(1, Some(2), vec![Text, Boolean], List),
            Builtin::HttpGet => sig(1, Some(2), vec![Text, Map], Map),
            Builtin::HttpPost => sig(2, Some(3), vec![Text, Text, Map], Map),
            Builtin::HttpRequest => sig(2, Some(4), vec![Text, Text, Map, Text], Map),
            Builtin::UrlEncode => sig(1, Some(1), vec![Text], Text),
            Builtin::UrlDecode => sig(1, Some(1), vec![Text], Text),
            Builtin::HtmlEscape => sig(1, Some(1), vec![Text], Text),
            Builtin::TcpConnect => sig(2, Some(2), vec![Text, Number], Number),
            Builtin::TcpListen => sig(1, Some(2), vec![Number, Text], Number),
            Builtin::TcpAccept => sig(1, Some(1), vec![Number], Number),
            Builtin::TcpSend => sig(2, Some(2), vec![Number, Text], Void),
            Builtin::TcpReceive => sig(1, Some(2), vec![Number, Number], Unknown),
            Builtin::TcpReceiveLine => sig(1, Some(1), vec![Number], Unknown),
            Builtin::TcpClose => sig(1, Some(1), vec![Number], Void),
            Builtin::HttpServe => sig(2, Some(3), vec![Number, Unknown, Text], Void),
            Builtin::Spawn => sig(1, None, vec![Unknown], Number),
            Builtin::Wait => sig(1, Some(1), vec![Unknown], Unknown),
            Builtin::Parallel => sig(2, Some(3), vec![Unknown, Unknown, Number], List),
            Builtin::Channel => sig(0, Some(1), vec![Number], Number),
            Builtin::Send => sig(2, Some(2), vec![Number, Unknown], Void),
            Builtin::Receive => sig(1, Some(1), vec![Number], Unknown),
            Builtin::Close => sig(1, Some(1), vec![Number], Void),
            Builtin::RegexTest => sig(2, Some(2), vec![Text, Text], Boolean),
            Builtin::RegexFind => sig(2, Some(2), vec![Text, Text], Unknown),
            Builtin::RegexFindAll => sig(2, Some(2), vec![Text, Text], List),
            Builtin::RegexReplace => sig(3, Some(3), vec![Text, Text, Text], Text),
            Builtin::RegexSplit => sig(2, Some(2), vec![Text, Text], List),
            Builtin::Get => sig(2, Some(3), vec![Unknown, Unknown, Unknown], Unknown),
            Builtin::Any | Builtin::All => sig(1, Some(1), vec![Unknown], Boolean),
            Builtin::Gcd | Builtin::Lcm => sig(1, None, vec![Unknown], Number),
            Builtin::Pow => sig(2, Some(3), vec![Number, Number, Number], Number),
            Builtin::Divmod => sig(2, Some(2), vec![Number, Number], List),
            Builtin::Permutations => sig(1, Some(2), vec![Unknown, Number], List),
            Builtin::Combinations => sig(2, Some(2), vec![Unknown, Number], List),
            Builtin::Product => sig(1, None, vec![Unknown], List),
            Builtin::Hex | Builtin::Oct | Builtin::Bin => sig(1, Some(1), vec![Number], Text),
            Builtin::Log => sig(1, Some(2), vec![Number, Number], Number),
            Builtin::Isqrt | Builtin::Exp | Builtin::Sin | Builtin::Cos => sig(1, Some(1), vec![Number], Number),
            Builtin::Fraction => sig(1, Some(2), vec![Unknown, Number], Number),
            Builtin::Numerator | Builtin::Denominator => sig(1, Some(1), vec![Number], Number),
            Builtin::Setdefault => sig(3, Some(3), vec![Map, Unknown, Unknown], Unknown),
            Builtin::Sorted => sig(1, Some(1), vec![Unknown], List),
            Builtin::ToList => sig(0, Some(1), vec![Unknown], List),
            Builtin::IndexOf => sig(2, Some(2), vec![Unknown, Unknown], Number),
            Builtin::HeapPush => sig(2, Some(2), vec![List, Unknown], Void),
            Builtin::HeapPop => sig(1, Some(1), vec![List], Unknown),
            Builtin::MinBy | Builtin::MaxBy => sig(1, None, vec![Unknown], Unknown),
            Builtin::Sha256 | Builtin::Sha384 | Builtin::Md5 | Builtin::Base64Encode => {
                sig(1, Some(1), vec![Unknown], Text)
            }
            Builtin::Base64Decode => sig(1, Some(1), vec![Text], Text),
            Builtin::SecureRandom => sig(0, Some(0), vec![], Number),
            Builtin::RandomBytes => sig(1, Some(1), vec![Number], List),
            Builtin::Assert => sig(1, Some(2), vec![Unknown, Unknown], Void),
            Builtin::AssertEqual => sig(2, Some(3), vec![Unknown, Unknown, Unknown], Void),
        }
    }
}
