//! Slash-command catalogue.
//!
//! Used twice: to parse input and to drive inline completion in the input box.
//! Keeping one table means the help text, the completion list and the parser can
//! never drift apart.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Study(Option<u32>),
    Books,
    Book(String),
    Search(String),
    Root(String),
    Summary,
    Import(String),
    Quiet,
    Limit(Option<u32>),
    Add(String),
    Phrase(String),
    /// `/read <title | path>`：开始阅读。不带参数时续读上次那篇。
    Read(String),
    /// `/texts`：列出已导入的文本。
    Texts,
    /// `/library`：列出阅读书与每本书的进度。
    Library,
    /// `/news`：立刻抓一批 BBC 媒体英语（每天首次启动也会自动抓）。
    News,
    /// `/mode full|intensive`：切换阅读模式。
    Mode(String),
    /// `/mark <word>`：标记/取消标记当前段里的一个词。
    Mark(String),
    /// `/words`：列出当前段的所有候选词。
    Words,
    /// `/next` `/prev`：翻页（阅读中）。
    Next,
    Prev,
    /// `/translate`：显示/隐藏译文。
    Translate,
    /// `/apikey [list|set <name> <value>|clear [name]]`：配置翻译 API key。
    ApiKey(String),
    /// `/quiz [file]`：开始测验；给文件则先导入题目。
    Quiz(String),
    /// `/practice <url>`：从中文网页按段生成翻译练习（AI 生成英文参考）。
    Practice(String),
    /// `/model [reset]`：看模型候选顺序与封禁；reset 解封并重新探测。
    Model(String),
    /// `/proficiency`：单词熟练度分布 + 最难/最稳词。
    Proficiency,
    /// `/goto <n>`：跳到第 n 段。
    Goto(String),
    /// `/take <n>`：把当前段第 n 个候选词收进词书。
    Take(String),
    /// `/drop <title>`：删除一篇已导入的文本及其进度、标记、题目。
    Drop(String),
    /// `/db`：两个数据库文件的位置与体积。
    Db,
    Bury,
    Undo,
    Skip,
    Exit,
    Quit,
    Unknown(String),
}

/// One command as advertised in the UI.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub name: &'static str,
    /// 短写，`|` 分隔。补全与解析都认，`/help` 里也会列出来。
    pub alias: &'static str,
    pub args: &'static str,
    pub help: &'static str,
}

impl Spec {
    /// `["/read", "/r"]`，用于补全匹配。
    pub fn forms(&self) -> impl Iterator<Item = String> + '_ {
        std::iter::once(self.name.to_string()).chain(
            self.alias
                .split('|')
                .filter(|alias| !alias.is_empty())
                .map(|alias| format!("/{alias}")),
        )
    }

    /// `"/read (/r)"`，用于帮助列表里显示短写。
    pub fn label(&self) -> String {
        if self.alias.is_empty() {
            self.name.to_string()
        } else {
            let short: Vec<String> = self
                .alias
                .split('|')
                .filter(|alias| !alias.is_empty())
                .map(|alias| format!("/{alias}"))
                .collect();
            format!("{} ({})", self.name, short.join(" "))
        }
    }
}

pub const SPECS: &[Spec] = &[
    Spec {
        name: "/study",
        alias: "s|learn",
        args: " [n]",
        help: "start a session (n = new words)",
    },
    Spec {
        name: "/summary",
        alias: "stats|report",
        args: "",
        help: "today's stats and the week ahead",
    },
    Spec {
        name: "/books",
        alias: "b",
        args: "",
        help: "list decks with progress",
    },
    Spec {
        name: "/book",
        alias: "use",
        args: " <slug>",
        help: "switch deck",
    },
    Spec {
        name: "/search",
        alias: "find|lookup",
        args: " <query>",
        help: "search words, meanings or roots",
    },
    Spec {
        name: "/root",
        alias: "roots|affix",
        args: " <affix>",
        help: "look up a prefix, root or suffix",
    },
    Spec {
        name: "/import",
        alias: "",
        args: " <path>",
        help: "import csv / tsv / json / txt",
    },
    Spec {
        name: "/quiet",
        alias: "discreet",
        args: "",
        help: "toggle discreet mode",
    },
    Spec {
        name: "/limit",
        alias: "daily",
        args: " [n]",
        help: "show or set the daily new-word limit",
    },
    Spec {
        name: "/add",
        alias: "",
        args: " <word>",
        help: "add a word to the current deck",
    },
    Spec {
        name: "/phrase",
        alias: "collocation",
        args: " <word> <phrase> = <gloss>",
        help: "add a fixed expression to a word",
    },
    Spec {
        name: "/read",
        alias: "r",
        args: " [book|title|path]",
        help: "read a book (by slug), a text, or import a file",
    },
    Spec {
        name: "/texts",
        alias: "",
        args: "",
        help: "list books and loose texts with progress",
    },
    Spec {
        name: "/library",
        alias: "shelf",
        args: "",
        help: "reading books with their progress",
    },
    Spec {
        name: "/fetch",
        alias: "news",
        args: "",
        help: "fetch reading material from every source now",
    },
    Spec {
        name: "/drop",
        alias: "delete|forget",
        args: " <title>",
        help: "delete a text with its progress, marks and quizzes",
    },
    Spec {
        name: "/mode",
        alias: "",
        args: " [full|intensive]",
        help: "switch between full reading and close reading",
    },
    Spec {
        name: "/mark",
        alias: "m",
        args: " [word|all]",
        help: "mark a word, or every word in the paragraph",
    },
    Spec {
        name: "/words",
        alias: "",
        args: "",
        help: "list the words in the current paragraph",
    },
    Spec {
        name: "/next",
        alias: "n",
        args: "",
        help: "next paragraph",
    },
    Spec {
        name: "/prev",
        alias: "p",
        args: "",
        help: "previous paragraph",
    },
    Spec {
        name: "/goto",
        alias: "g",
        args: " <n>",
        help: "jump to paragraph n",
    },
    Spec {
        name: "/take",
        alias: "keep",
        args: " [n]",
        help: "add the nth word, or the selected word, to the deck",
    },
    Spec {
        name: "/translate",
        alias: "tr",
        args: "",
        help: "show or hide the translation (machine-translates this paragraph when the text has none)",
    },
    Spec {
        name: "/quiz",
        alias: "test",
        args: " [file]",
        help: "answer the questions for this text, or import a quiz file",
    },
    Spec {
        name: "/practice",
        alias: "",
        args: " [list|daily|<中文网页 url>]",
        help: "list exercise collections, import from a page, run daily discovery",
    },
    Spec {
        name: "/model",
        alias: "models",
        args: " [reset]",
        help: "model order, first pick & banned endpoints; reset re-enables them",
    },
    Spec {
        name: "/proficiency",
        alias: "mastery",
        args: "",
        help: "word mastery: interval buckets, hardest & steadiest words",
    },
    Spec {
        name: "/apikey",
        alias: "key",
        args: " <set|list|clear>",
        help: "set or show the translation API keys (stored in keys.json)",
    },
    Spec {
        name: "/db",
        alias: "files|where",
        args: "",
        help: "where the study and dictionary databases live",
    },
    Spec {
        name: "/bury",
        alias: "later",
        args: "",
        help: "postpone the current card to tomorrow",
    },
    Spec {
        name: "/undo",
        alias: "back",
        args: "",
        help: "undo the last rating",
    },
    Spec {
        name: "/skip",
        alias: "",
        args: "",
        help: "skip the current card",
    },
    Spec {
        name: "/exit",
        alias: "stop|end",
        args: "",
        help: "end the session",
    },
    Spec {
        name: "/help",
        alias: "h|?",
        args: "",
        help: "show all commands",
    },
    Spec {
        name: "/quit",
        alias: "q",
        args: "",
        help: "quit quietly",
    },
];

impl Command {
    /// `None` when the text is not a command (plain lookup).
    pub fn parse(raw: &str) -> Option<Command> {
        let body = raw.trim().strip_prefix('/')?;
        let body = body.trim();
        let mut parts = body.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim().to_string();

        Some(match name.as_str() {
            "" => Command::Unknown(String::new()),
            "help" | "h" | "?" => Command::Help,
            "study" | "s" | "learn" => Command::Study(arg.parse::<u32>().ok()),
            "books" | "b" => Command::Books,
            "book" | "use" => Command::Book(arg),
            "search" | "find" | "lookup" => Command::Search(arg),
            "root" | "roots" | "affix" => Command::Root(arg),
            "summary" | "stats" | "report" => Command::Summary,
            "import" => Command::Import(arg),
            "quiet" | "discreet" => Command::Quiet,
            "limit" | "daily" => Command::Limit(arg.parse::<u32>().ok()),
            "add" => Command::Add(arg),
            "phrase" | "collocation" => Command::Phrase(arg),
            "read" | "r" => Command::Read(arg),
            "texts" => Command::Texts,
            "library" | "shelf" => Command::Library,
            "news" | "fetch" => Command::News,            "mode" => Command::Mode(arg),
            "mark" | "m" => Command::Mark(arg),
            "words" => Command::Words,
            "next" | "n" => Command::Next,
            "prev" | "p" => Command::Prev,
            "translate" | "tr" => Command::Translate,
            "apikey" | "key" => Command::ApiKey(arg),
            "quiz" | "test" => Command::Quiz(arg),
            "practice" => Command::Practice(arg),
            "model" | "models" => Command::Model(arg),
            "proficiency" | "mastery" => Command::Proficiency,
            "goto" | "g" => Command::Goto(arg),
            "take" | "keep" => Command::Take(arg),
            "drop" | "delete" | "forget" => Command::Drop(arg),
            "db" | "files" | "where" => Command::Db,
            "bury" | "later" => Command::Bury,
            "undo" | "back" => Command::Undo,
            "skip" => Command::Skip,
            "exit" | "stop" | "end" => Command::Exit,
            "quit" | "q" => Command::Quit,
            other => Command::Unknown(other.to_string()),
        })
    }
}

/// Commands whose name starts with `input` (`input` must start with `/`).
pub fn matches(input: &str) -> Vec<&'static Spec> {
    let needle = input.trim().to_ascii_lowercase();
    if !needle.starts_with('/') || needle.contains(' ') {
        return Vec::new();
    }
    // 别名也算命中：输入 `/n` 要能提示 `/next`，而不是一片空白。
    // 规范名前缀命中排在前面，这样 `/st` 的首选项是 `/study` 而不是 `/summary`
    // （后者的别名是 `stats`），ghost 补全才不会补到意外的方向。
    let mut hits: Vec<&'static Spec> = SPECS
        .iter()
        .filter(|spec| spec.forms().any(|form| form.starts_with(needle.as_str())))
        .collect();
    hits.sort_by_key(|spec| !spec.name.starts_with(needle.as_str()));
    hits
}

/// Dimmed remainder of the first match, for inline ghost text.
pub fn ghost(input: &str) -> Option<String> {
    if input.trim() != input || input.contains(' ') {
        return None;
    }
    let typed = input.to_ascii_lowercase();
    let spec = matches(input).into_iter().next()?;
    // 用实际命中的那个写法补全：输入 `/n` 补成 `/next`，不是 `/next` 硬套。
    let form = spec
        .forms()
        .find(|form| form.starts_with(typed.as_str()))?;
    if form.chars().count() <= typed.chars().count() {
        return None;
    }
    Some(form.chars().skip(typed.chars().count()).collect())
}

/// Tab completion: fill in the command name, plus a space when unambiguous.
pub fn complete(input: &str) -> Option<String> {
    let typed = input.to_ascii_lowercase();
    let hits = matches(input);
    if hits.is_empty() {
        return None;
    }
    // 先只看规范名前缀命中。否则 `/st` 会被 `/summary` 的别名 `stats` 拖成
    // 两个候选，公共前缀又恰好等于输入，tab 就什么也不做。
    let named: Vec<&'static Spec> = hits
        .iter()
        .copied()
        .filter(|spec| spec.name.starts_with(typed.as_str()))
        .collect();
    let pool: Vec<&'static Spec> = if named.is_empty() { hits } else { named };
    if pool.len() == 1 {
        // 唯一命中时补成规范名（`/n` → `/next`），别名只是入口不是终点。
        return Some(format!("{} ", pool[0].name));
    }
    // 多个命中时取公共前缀。
    let mut prefix = pool[0].name.to_string();
    for spec in pool.iter().skip(1) {
        while !spec.name.starts_with(prefix.as_str()) {
            prefix.pop();
            if prefix.is_empty() {
                return None;
            }
        }
    }
    (prefix.chars().count() > typed.chars().count()).then_some(prefix)
}

/// True when the input is `/<cmd> <partial>` and the command takes an argument.
pub fn arg_completion_target(input: &str) -> Option<(&'static str, &str)> {
    let body = input.strip_prefix('/')?;
    if !body.contains(' ') {
        return None;
    }
    let mut parts = body.splitn(2, ' ');
    let name = parts.next()?;
    let partial = parts.next().unwrap_or("");
    // 别名也要能补参数：`/key set ba` 和 `/apikey set ba` 是同一条命令。
    let spec = spec(&format!("/{name}"))?;
    if spec.args.is_empty() {
        return None;
    }
    Some((spec.name, partial))
}

/// 一个参数该用什么补全。
///
/// 命令表（[`SPECS`]）只说“这个命令收参数”，具体是词书、路径还是固定取值
/// 由这里声明，补全和提示都按它决定候选来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    /// 词书 slug（`/book`）。
    Deck,
    /// 相对当前目录的文件或目录（`/import`）。
    Path,
    /// 已导入文本的标题（`/drop`）。
    Text,
    /// 文本标题或文件路径（`/read`、`/quiz`）。
    TextOrPath,
    /// 固定取值（`/mode`）。
    Choice(&'static [&'static str]),
    /// 子命令之后还有候选（`/apikey set <name>`）。
    ApiKey,
    /// 纯数字（`/study`、`/limit`、`/goto`、`/take`）。
    Number,
    /// 没有候选，只能手输（`/search`、`/add`、`/phrase`、`/mark`、`/root`）。
    Free,
}

/// 参数类型表。没有列在这里的命令一律按 [`ArgKind::Free`] 处理。
pub const ARG_KINDS: &[(&str, ArgKind)] = &[
    ("/book", ArgKind::Deck),
    ("/import", ArgKind::Path),
    ("/read", ArgKind::TextOrPath),
    ("/quiz", ArgKind::TextOrPath),
    ("/drop", ArgKind::Text),
    ("/mode", ArgKind::Choice(&["full", "intensive"])),
    ("/apikey", ArgKind::ApiKey),
    ("/model", ArgKind::Choice(&["reset"])),
    ("/study", ArgKind::Number),
    ("/limit", ArgKind::Number),
    ("/goto", ArgKind::Number),
    ("/take", ArgKind::Number),
];

/// 命令的参数类型。别名按规范名解析（`/use` 与 `/book` 同一种）。
pub fn arg_kind(name: &str) -> ArgKind {
    let canonical = spec(name).map(|spec| spec.name).unwrap_or(name);
    ARG_KINDS
        .iter()
        .find(|(command, _)| command.eq_ignore_ascii_case(canonical))
        .map(|(_, kind)| *kind)
        .unwrap_or(ArgKind::Free)
}

/// 按命令名取规格（含别名）。
pub fn spec(name: &str) -> Option<&'static Spec> {
    SPECS
        .iter()
        .find(|spec| spec.forms().any(|form| form.eq_ignore_ascii_case(name)))
}

/// 与 `partial` 前缀匹配的候选，保持原有顺序。
pub fn arg_hits(candidates: &[String], partial: &str) -> Vec<String> {
    let needle = partial.to_ascii_lowercase();
    candidates
        .iter()
        .filter(|candidate| candidate.to_ascii_lowercase().starts_with(needle.as_str()))
        .cloned()
        .collect()
}

/// 规范名之后的参数写法，用于提示：`/book <slug>`。
pub fn usage(name: &str) -> Option<String> {
    let spec = spec(name)?;
    Some(format!("{}{}", spec.name, spec.args))
}

/// Complete the argument of a command against a candidate list.
///
/// Matches case-insensitively on the prefix and returns the unique completion, or
/// the longest common prefix when several candidates match.
pub fn complete_arg(candidates: &[String], partial: &str) -> Option<String> {
    let needle = partial.to_ascii_lowercase();
    let hits: Vec<&String> = candidates
        .iter()
        .filter(|candidate| candidate.to_ascii_lowercase().starts_with(needle.as_str()))
        .collect();
    let first = *hits.first()?;
    if hits.len() == 1 {
        return Some(first.clone());
    }
    let mut prefix = first.clone();
    for candidate in hits.iter().skip(1) {
        while !candidate
            .to_ascii_lowercase()
            .starts_with(prefix.to_ascii_lowercase().as_str())
        {
            prefix.pop();
            if prefix.is_empty() {
                return None;
            }
        }
    }
    (prefix.chars().count() > partial.chars().count()).then_some(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_study_with_limit() {
        assert_eq!(Command::parse("/study 30"), Some(Command::Study(Some(30))));
        assert_eq!(Command::parse("/study"), Some(Command::Study(None)));
        assert_eq!(Command::parse("/s 12"), Some(Command::Study(Some(12))));
    }

    #[test]
    fn parses_search_with_spaces() {
        assert_eq!(
            Command::parse("/search  look   up "),
            Some(Command::Search("look   up".into()))
        );
    }

    #[test]
    fn plain_text_is_not_a_command() {
        assert_eq!(Command::parse("inspect"), None);
        assert_eq!(Command::parse(""), None);
    }

    #[test]
    fn unknown_command_keeps_name() {
        assert_eq!(
            Command::parse("/frobnicate 1"),
            Some(Command::Unknown("frobnicate".into()))
        );
    }

    #[test]
    fn completion_matches_prefixes() {
        assert!(matches("/st").iter().any(|s| s.name == "/study"));
        assert!(matches("/").len() >= 8);
        assert!(matches("/study 1").is_empty());
        assert_eq!(ghost("/st"), Some("udy".to_string()));
        assert_eq!(complete("/st"), Some("/study ".to_string()));
    }

    #[test]
    fn completion_uses_common_prefix_when_ambiguous() {
        // `/boo` matches /books and /book → the shared prefix stays `/book`.
        assert_eq!(complete("/boo"), Some("/book".to_string()));
        // `/b` also matches /bury, so there is no longer a useful prefix.
        assert_eq!(complete("/b"), None);
    }

    #[test]
    fn arg_completion_targets_commands_with_args() {
        assert_eq!(arg_completion_target("/book ce"), Some(("/book", "ce")));
        assert_eq!(arg_completion_target("/import ./a"), Some(("/import", "./a")));
        // No argument typed yet.
        assert_eq!(arg_completion_target("/book"), None);
        // Commands without arguments are ignored.
        assert_eq!(arg_completion_target("/books "), None);
        // 别名照常补参数，回落到规范名。
        assert_eq!(arg_completion_target("/key set b"), Some(("/apikey", "set b")));
        assert_eq!(arg_completion_target("/use ce"), Some(("/book", "ce")));
    }

    #[test]
    fn arg_completion_fills_unique_and_shared_prefixes() {
        let decks = vec!["cet4".to_string(), "cet6".to_string(), "toefl".to_string()];
        assert_eq!(complete_arg(&decks, "cet4"), Some("cet4".to_string()));
        // `cet` matches cet4 and cet6 → nothing longer than the input.
        assert_eq!(complete_arg(&decks, "cet"), None);
        assert_eq!(complete_arg(&decks, "toe"), Some("toefl".to_string()));
        assert_eq!(complete_arg(&decks, "zz"), None);
    }

    #[test]
    fn arg_kinds_name_real_commands() {
        for (name, kind) in ARG_KINDS {
            assert!(spec(name).is_some(), "{name} is not a command");
            assert!(
                !matches!(kind, ArgKind::Free),
                "{name} is listed but declares no candidates"
            );
        }
        // 带候选的命令漏了声明，补全会静默失灵。
        for name in ["/book", "/import", "/read", "/quiz", "/mode"] {
            assert_ne!(arg_kind(name), ArgKind::Free, "{name} needs an ArgKind");
        }
    }

    #[test]
    fn arg_kinds_route_to_the_right_candidates() {
        assert_eq!(arg_kind("/book"), ArgKind::Deck);
        assert_eq!(arg_kind("/use"), ArgKind::Deck, "aliases resolve too");
        assert_eq!(arg_kind("/import"), ArgKind::Path);
        assert_eq!(arg_kind("/read"), ArgKind::TextOrPath);
        assert_eq!(arg_kind("/mode"), ArgKind::Choice(&["full", "intensive"]));
        assert_eq!(arg_kind("/goto"), ArgKind::Number);
        assert_eq!(arg_kind("/search"), ArgKind::Free);
    }

    #[test]
    fn usage_spells_out_the_argument() {
        assert_eq!(usage("/book").as_deref(), Some("/book <slug>"));
        assert_eq!(usage("/use").as_deref(), Some("/book <slug>"));
        assert_eq!(usage("/books"), Some("/books".to_string()));
        assert_eq!(usage("/nope"), None);
    }

    #[test]
    fn arg_hits_keep_candidate_order() {
        let decks = vec!["cet4".to_string(), "cet6".to_string(), "toefl".to_string()];
        assert_eq!(arg_hits(&decks, "ce"), vec!["cet4".to_string(), "cet6".to_string()]);
        assert_eq!(arg_hits(&decks, "CET"), vec!["cet4".to_string(), "cet6".to_string()]);
        assert!(arg_hits(&decks, "zz").is_empty());
    }

    #[test]
    fn parses_apikey_subcommands() {
        assert_eq!(Command::parse("/apikey"), Some(Command::ApiKey(String::new())));
        assert_eq!(Command::parse("/key list"), Some(Command::ApiKey("list".into())));
        assert_eq!(
            Command::parse("/apikey set baidu_app_id 2015066600"),
            Some(Command::ApiKey("set baidu_app_id 2015066600".into()))
        );
        assert_eq!(
            arg_kind("/key"),
            ArgKind::ApiKey,
            "aliases resolve too"
        );
    }

    #[test]
    fn parses_undo_bury_limit_and_add() {
        assert_eq!(Command::parse("/undo"), Some(Command::Undo));
        assert_eq!(Command::parse("/bury"), Some(Command::Bury));
        assert_eq!(Command::parse("/limit 30"), Some(Command::Limit(Some(30))));
        assert_eq!(Command::parse("/limit"), Some(Command::Limit(None)));
        assert_eq!(Command::parse("/add serendipity"), Some(Command::Add("serendipity".into())));
    }

    #[test]
    fn parses_model_status_and_reset() {
        assert_eq!(Command::parse("/model"), Some(Command::Model(String::new())));
        assert_eq!(
            Command::parse("/model reset"),
            Some(Command::Model("reset".into()))
        );
        assert_eq!(Command::parse("/models"), Some(Command::Model(String::new())));
        assert_eq!(arg_kind("/model"), ArgKind::Choice(&["reset"]));
    }

    #[test]
    fn parses_proficiency_with_its_alias() {
        assert_eq!(Command::parse("/proficiency"), Some(Command::Proficiency));
        assert_eq!(Command::parse("/mastery"), Some(Command::Proficiency));
        // 没有参数可补。
        assert_eq!(arg_kind("/proficiency"), ArgKind::Free);
    }

    #[test]
    fn parses_practice_with_a_url() {
        assert_eq!(
            Command::parse("/practice https://example.cn/article/1"),
            Some(Command::Practice("https://example.cn/article/1".into()))
        );
        assert_eq!(Command::parse("/practice"), Some(Command::Practice(String::new())));
        // 没有候选可补（url 手输），按 Free 处理。
        assert_eq!(arg_kind("/practice"), ArgKind::Free);
    }
}
