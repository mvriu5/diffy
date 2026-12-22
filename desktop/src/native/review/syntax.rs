//! Small line-based highlighter. Every line starts from the state the previous one left behind,
//! so block comments, multi-line strings and embedded code keep their colors.
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Token {
    Comment,
    String,
    Keyword,
    Constant,
    Type,
    Function,
    Property,
    Tag,
}
pub(crate) type Span = (u32, u32, Token);

#[derive(Clone, Copy, PartialEq)]
enum Rules {
    Code,
    Css,
    Json,
    Yaml,
    Toml,
    Markup,
    Markdown,
    Diff,
}
struct Quote {
    open: &'static str,
    close: &'static str,
    multiline: bool,
    escape: bool,
}
struct Lang {
    names: &'static [&'static str],
    rules: Rules,
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static [Quote],
    keywords: &'static [&'static str],
    constants: &'static [&'static str],
    types: &'static [&'static str],
    /// Extra characters that can start a name.
    sigils: &'static str,
    nested: bool,
    capitals: bool,
    ignore_case: bool,
    /// `#` starts a comment only at the beginning of a word.
    word_comment: bool,
    /// Rust: lifetimes, raw strings and macros.
    rust: bool,
    /// JavaScript: regular expressions and JSX tags.
    script: bool,
    preprocessor: bool,
    heredoc: Option<&'static str>,
}

const fn quote(open: &'static str, close: &'static str, multiline: bool, escape: bool) -> Quote {
    Quote {
        open,
        close,
        multiline,
        escape,
    }
}
const DOUBLE: Quote = quote("\"", "\"", false, true);
const SINGLE: Quote = quote("'", "'", false, true);
const TRIPLE: Quote = quote("\"\"\"", "\"\"\"", true, true);
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const TRUE_FALSE: &[&str] = &["true", "false", "null"];
const BASE: Lang = Lang {
    names: &[],
    rules: Rules::Code,
    line: &["//"],
    block: C_BLOCK,
    quotes: &[DOUBLE, SINGLE],
    keywords: &[],
    constants: TRUE_FALSE,
    types: &[],
    sigils: "",
    nested: false,
    capitals: true,
    ignore_case: false,
    word_comment: false,
    rust: false,
    script: false,
    preprocessor: false,
    heredoc: None,
};

#[rustfmt::skip]
static LANGS: &[Lang] = &[
    // Fallback for fenced code without a known language.
    Lang {
        names: &[],
        line: &["//"],
        quotes: &[DOUBLE, SINGLE, quote("`", "`", false, true)],
        keywords: &["import","export","from","const","let","var","if","else","async","await","return","function","class","extends","interface","type","typeof","new","pub","use","fn","impl","struct","def","for","in","match","mut","as"],
        constants: &["true","false","null","undefined","None","True","False","nil"],
        capitals: false,
        ..BASE
    },
    Lang {
        names: &["rs","rust"],
        nested: true, rust: true,
        quotes: &[quote("\"", "\"", true, true), SINGLE],
        keywords: &["as","async","await","break","const","continue","crate","dyn","else","enum","extern","fn","for","if","impl","in","let","loop","match","mod","move","mut","pub","ref","return","self","static","struct","super","trait","type","union","unsafe","use","where","while","yield"],
        constants: &["true","false"],
        types: &["bool","char","f32","f64","i8","i16","i32","i64","i128","isize","str","u8","u16","u32","u64","u128","usize"],
        ..BASE
    },
    Lang {
        names: &["js","javascript","mjs","cjs","jsx","ts","typescript","mts","cts","tsx","node"],
        script: true, sigils: "$",
        quotes: &[DOUBLE, SINGLE, quote("`", "`", true, true)],
        keywords: &["abstract","as","asserts","async","await","break","case","catch","class","const","continue","debugger","declare","default","delete","do","else","enum","export","extends","finally","for","from","function","get","if","implements","import","in","infer","instanceof","interface","is","keyof","let","namespace","new","of","override","private","protected","public","readonly","return","satisfies","set","static","super","switch","this","throw","try","type","typeof","using","var","void","while","with","yield"],
        constants: &["true","false","null","undefined","NaN","Infinity"],
        types: &["any","bigint","boolean","never","number","object","string","symbol","unknown"],
        ..BASE
    },
    Lang {
        names: &["py","python","pyi","pyw","python3","bzl","bazel"],
        line: &["#"], block: &[],
        quotes: &[TRIPLE, quote("'''", "'''", true, true), DOUBLE, SINGLE],
        keywords: &["and","as","assert","async","await","break","case","class","continue","def","del","elif","else","except","finally","for","from","global","if","import","in","is","lambda","match","nonlocal","not","or","pass","raise","return","try","type","while","with","yield"],
        constants: &["True","False","None","self","cls"],
        types: &["bool","bytes","dict","float","int","list","object","set","str","tuple"],
        ..BASE
    },
    Lang {
        names: &["go","golang"],
        quotes: &[DOUBLE, SINGLE, quote("`", "`", true, false)],
        keywords: &["break","case","chan","const","continue","default","defer","else","fallthrough","for","func","go","goto","if","import","interface","map","package","range","return","select","struct","switch","type","var"],
        constants: &["true","false","nil","iota"],
        types: &["any","bool","byte","comparable","complex64","complex128","error","float32","float64","int","int8","int16","int32","int64","rune","string","uint","uint8","uint16","uint32","uint64","uintptr"],
        ..BASE
    },
    Lang {
        names: &["java","kt","kts","kotlin","scala","groovy","gradle","dart"],
        quotes: &[TRIPLE, DOUBLE, SINGLE],
        keywords: &["abstract","actual","annotation","as","assert","async","await","break","by","case","catch","class","companion","const","constructor","continue","data","def","default","do","else","enum","expect","extends","extension","external","factory","final","finally","for","fun","get","given","if","implements","import","in","infix","init","inline","inner","instanceof","interface","internal","is","late","lateinit","lazy","match","mixin","native","new","object","open","operator","out","override","package","permits","private","protected","public","record","reified","required","return","sealed","set","static","strictfp","super","suspend","switch","synchronized","tailrec","this","throw","throws","trait","transient","try","typealias","val","var","vararg","void","volatile","when","where","while","with","yield"],
        types: &["boolean","byte","char","double","float","int","long","short"],
        ..BASE
    },
    Lang {
        names: &["cs","csharp","csx","c#"],
        preprocessor: true,
        quotes: &[TRIPLE, quote("@\"", "\"", true, false), quote("$@\"", "\"", true, false), DOUBLE, SINGLE],
        keywords: &["abstract","as","async","await","base","break","case","catch","checked","class","const","continue","default","delegate","do","else","enum","event","explicit","extern","finally","fixed","for","foreach","get","goto","if","implicit","in","init","interface","internal","is","lock","namespace","new","operator","out","override","params","partial","private","protected","public","readonly","record","ref","required","return","sealed","set","sizeof","stackalloc","static","struct","switch","this","throw","try","typeof","unchecked","unsafe","using","value","var","virtual","void","volatile","when","where","while","with","yield"],
        types: &["bool","byte","char","decimal","double","dynamic","float","int","long","nint","nuint","object","sbyte","short","string","uint","ulong","ushort"],
        ..BASE
    },
    Lang {
        names: &["c","h","cc","cpp","cxx","c++","hpp","hh","hxx","ino","m","mm","objc","objective-c","cu","cuh","glsl","hlsl","metal"],
        preprocessor: true,
        quotes: &[quote("R\"(", ")\"", true, false), DOUBLE, SINGLE],
        keywords: &["alignas","alignof","asm","auto","break","case","catch","class","co_await","co_return","co_yield","concept","const","consteval","constexpr","constinit","const_cast","continue","decltype","default","delete","do","dynamic_cast","else","enum","explicit","export","extern","final","for","friend","goto","if","inline","mutable","namespace","new","noexcept","operator","override","private","protected","public","register","reinterpret_cast","requires","restrict","return","sizeof","static","static_assert","static_cast","struct","switch","template","this","throw","try","typedef","typeid","typename","union","using","virtual","volatile","while"],
        constants: &["true","false","nullptr","NULL","YES","NO","nil"],
        types: &["bool","char","char8_t","char16_t","char32_t","double","float","int","int8_t","int16_t","int32_t","int64_t","long","ptrdiff_t","short","signed","size_t","ssize_t","uint8_t","uint16_t","uint32_t","uint64_t","unsigned","void","wchar_t"],
        ..BASE
    },
    Lang {
        names: &["swift"],
        nested: true,
        quotes: &[TRIPLE, DOUBLE],
        keywords: &["actor","any","as","associatedtype","async","await","break","case","catch","class","continue","convenience","default","defer","deinit","do","dynamic","else","enum","extension","fallthrough","fileprivate","final","for","func","get","guard","if","import","in","indirect","infix","init","inout","internal","is","isolated","lazy","let","mutating","nonisolated","nonmutating","open","operator","optional","override","postfix","prefix","private","protocol","public","repeat","required","rethrows","return","self","set","some","static","struct","subscript","super","switch","throw","throws","try","typealias","unowned","var","weak","where","while"],
        constants: &["true","false","nil"],
        ..BASE
    },
    Lang {
        names: &["rb","ruby","rake","gemspec","gemfile","rakefile","podfile","fastfile","brewfile"],
        line: &["#"], block: &[("=begin", "=end")], heredoc: Some("<<"),
        quotes: &[DOUBLE, SINGLE, quote("`", "`", false, true)],
        keywords: &["alias","and","begin","break","case","class","def","defined?","do","else","elsif","end","ensure","extend","for","if","in","include","module","next","not","or","private","protected","public","raise","redo","require","require_relative","rescue","retry","return","self","super","then","undef","unless","until","when","while","yield"],
        constants: &["true","false","nil"],
        ..BASE
    },
    Lang {
        names: &["php","phtml","php5","php7"],
        line: &["//","#"], sigils: "$", heredoc: Some("<<<"), ignore_case: true,
        keywords: &["abstract","and","array","as","break","callable","case","catch","class","clone","const","continue","declare","default","do","echo","else","elseif","enum","extends","final","finally","fn","for","foreach","function","global","goto","if","implements","include","include_once","instanceof","insteadof","interface","isset","list","match","namespace","new","or","print","private","protected","public","readonly","require","require_once","return","static","switch","throw","trait","try","unset","use","var","while","xor","yield"],
        types: &["bool","float","int","iterable","mixed","never","object","string","void"],
        ..BASE
    },
    Lang {
        names: &["sh","bash","shell","zsh","fish","ksh","console","shellscript","bashrc","zshrc","profile","bash_profile","envrc","dockerfile","containerfile","makefile","mk","justfile"],
        line: &["#"], block: &[], sigils: "$", word_comment: true, capitals: false, heredoc: Some("<<"),
        quotes: &[quote("\"", "\"", true, true), quote("'", "'", true, false)],
        keywords: &["alias","break","case","continue","declare","do","done","elif","else","esac","eval","exec","exit","export","fi","for","function","if","in","local","readonly","return","select","set","shift","source","then","trap","unset","until","while","ADD","ARG","CMD","COPY","ENTRYPOINT","ENV","EXPOSE","FROM","HEALTHCHECK","LABEL","RUN","SHELL","USER","VOLUME","WORKDIR","ifeq","ifneq","ifdef","ifndef","endif","include"],
        constants: &["true","false"],
        ..BASE
    },
    Lang {
        names: &["ps1","powershell","pwsh","psm1","psd1","ps"],
        line: &["#"], block: &[("<#", "#>")], sigils: "$", ignore_case: true, word_comment: true,
        quotes: &[quote("@\"", "\"@", true, false), quote("@'", "'@", true, false), quote("\"", "\"", true, false), quote("'", "'", true, false)],
        keywords: &["begin","break","catch","class","continue","data","do","dynamicparam","else","elseif","end","enum","exit","filter","finally","for","foreach","from","function","if","in","param","process","return","switch","throw","trap","try","until","using","while"],
        constants: &["$true","$false","$null"],
        ..BASE
    },
    Lang {
        names: &["sql","psql","mysql","sqlite","postgres","postgresql","pgsql","plsql","tsql","ddl"],
        line: &["--"], ignore_case: true, capitals: false,
        quotes: &[quote("'", "'", true, false), DOUBLE, quote("`", "`", false, false)],
        keywords: &["add","all","alter","and","any","as","asc","begin","between","by","cascade","case","check","column","commit","conflict","constraint","create","cross","database","declare","default","delete","desc","distinct","do","drop","else","end","exists","explain","foreign","from","full","function","grant","group","having","if","in","index","inner","insert","intersect","into","is","join","key","language","left","like","limit","materialized","not","nothing","offset","on","or","order","outer","over","partition","policy","primary","procedure","references","replace","returning","returns","revoke","right","rollback","row","schema","select","set","table","then","to","transaction","trigger","truncate","union","unique","update","using","values","view","when","where","with"],
        types: &["bigint","blob","bool","boolean","bytea","char","date","datetime","decimal","double","float","int","integer","interval","json","jsonb","numeric","real","serial","bigserial","smallint","text","time","timestamp","timestamptz","uuid","varchar"],
        ..BASE
    },
    Lang {
        names: &["html","htm","xhtml","xml","svg","xsd","xsl","xslt","plist","vue","svelte","astro","csproj","vbproj","fsproj","props","targets","xaml","resx","storyboard","xib","iml","rss","erb","hbs","handlebars"],
        rules: Rules::Markup, line: &[], block: &[("<!--", "-->")],
        ..BASE
    },
    Lang {
        names: &["css"],
        rules: Rules::Css, line: &[], constants: &[],
        ..BASE
    },
    Lang {
        names: &["scss","sass","less","styl"],
        rules: Rules::Css, sigils: "$", constants: &[],
        ..BASE
    },
    Lang {
        names: &["json","jsonc","json5","jsonl","ndjson","geojson","webmanifest","ipynb","babelrc","eslintrc","prettierrc"],
        rules: Rules::Json, capitals: false,
        ..BASE
    },
    Lang {
        names: &["yaml","yml","clangd","clang-format"],
        rules: Rules::Yaml, line: &["#"], block: &[], word_comment: true, capitals: false,
        constants: &["true","false","null","yes","no","on","off","True","False"],
        ..BASE
    },
    Lang {
        names: &["toml","cargo.lock","poetry.lock","uv.lock"],
        rules: Rules::Toml, line: &["#"], block: &[], capitals: false,
        quotes: &[TRIPLE, quote("'''", "'''", true, false), DOUBLE, quote("'", "'", false, false)],
        constants: &["true","false"],
        ..BASE
    },
    Lang {
        names: &["ini","cfg","conf","properties","editorconfig","env","gitconfig","npmrc","desktop"],
        rules: Rules::Toml, line: &["#",";"], block: &[], word_comment: true, capitals: false,
        quotes: &[DOUBLE],
        constants: &["true","false"],
        ..BASE
    },
    Lang {
        names: &["md","markdown","mdx","mdown","mkd"],
        rules: Rules::Markdown, line: &[], block: &[("<!--", "-->")],
        ..BASE
    },
    Lang {
        names: &["diff","patch"],
        rules: Rules::Diff, line: &[], block: &[], quotes: &[],
        ..BASE
    },
    Lang {
        names: &["lua","luau"],
        line: &["--"], block: &[("--[[", "]]")], capitals: false,
        quotes: &[quote("[[", "]]", true, false), DOUBLE, SINGLE],
        keywords: &["and","break","do","else","elseif","end","for","function","goto","if","in","local","not","or","repeat","return","then","until","while"],
        constants: &["true","false","nil"],
        ..BASE
    },
];
const FALLBACK: u8 = 0;

fn find(name: &str) -> Option<u8> {
    LANGS
        .iter()
        .position(|l| l.names.contains(&name))
        .map(|i| i as u8)
}

/// Picks a language from a file path. Unknown files stay plain.
pub(crate) fn language(path: &str) -> Option<u8> {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let first = name.trim_start_matches('.').split('.').next()?;
    find(&name)
        .or_else(|| find(name.rsplit_once('.')?.1))
        .or_else(|| find(first).filter(|_| name.starts_with('.') || first.ends_with("file")))
}

/// Picks a language from the info string of a fenced code block.
pub(crate) fn fence(info: &str) -> Option<u8> {
    let name = info
        .trim()
        .split([',', ' ', '{', ':'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match name.as_str() {
        "text" | "txt" | "plain" | "plaintext" | "output" | "log" => None,
        _ => find(&name).or_else(|| language(&name)).or(Some(FALLBACK)),
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Mode {
    #[default]
    Normal,
    Block {
        kind: u8,
        depth: u8,
    },
    Quote(u8),
    /// Rust raw string with this many hashes.
    Raw(u8),
    Heredoc(u64),
    /// YAML block text indented deeper than this.
    Scalar(u16),
    Tag,
    TagQuote(u8),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Embed {
    Fence {
        lang: Option<u8>,
        mark: u8,
        len: u8,
    },
    /// A script or style tag whose attributes are still being read.
    Opening(u8),
    Inline(u8),
}
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct State {
    embed: Option<Embed>,
    mode: Mode,
}

/// What a line looks like on screen. Spans refer to this text.
pub(crate) fn display(line: &str) -> Cow<'_, str> {
    if line.contains('\t') {
        Cow::Owned(line.replace('\t', "    "))
    } else {
        Cow::Borrowed(line)
    }
}

const COLORED: usize = 16384;

/// Highlights one displayed line and moves the state past it.
pub(crate) fn scan(lang: Option<u8>, line: &str, state: &mut State) -> Box<[Span]> {
    let Some(id) = lang else { return Box::new([]) };
    let mut out = vec![];
    match LANGS[id as usize].rules {
        Rules::Markdown => markdown(id, line, state, &mut out),
        Rules::Markup => markup(id, line, state, &mut out),
        Rules::Diff => {
            let token = match line.as_bytes().first() {
                Some(b'+') => Some(Token::Tag),
                Some(b'-') => Some(Token::Keyword),
                Some(b'@') => Some(Token::Constant),
                Some(b' ') | None => None,
                _ => Some(Token::Comment),
            };
            if let Some(token) = token {
                push(&mut out, 0, line.len(), token);
            }
        }
        _ => code(&LANGS[id as usize], line, 0, &mut state.mode, &mut out),
    }
    out.retain(|s| (s.0 as usize) < COLORED);
    out.into()
}

/// The state a patch hunk starts in. A hunk can begin inside a block comment that closes later.
pub(crate) fn opening<'a>(lang: Option<u8>, lines: impl Iterator<Item = &'a str>) -> State {
    let mut state = State::default();
    let Some(blocks) = lang.map(|id| LANGS[id as usize].block) else {
        return state;
    };
    for line in lines.take(400) {
        for (kind, (open, close)) in blocks.iter().enumerate() {
            if line.contains(open) {
                return state;
            }
            // Globs such as **/*.rs contain the marker as well, but do not end with it.
            if line.trim_end().ends_with(close) {
                state.mode = Mode::Block {
                    kind: kind as u8,
                    depth: 1,
                };
                return state;
            }
        }
    }
    state
}

fn push(out: &mut Vec<Span>, start: usize, end: usize, token: Token) {
    if start >= end {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.1 as usize == start
        && last.2 == token
    {
        last.1 = end as u32;
    } else {
        out.push((start as u32, end as u32, token));
    }
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
fn closing(quote: &Quote, text: &str, from: usize) -> Option<usize> {
    let mut i = from;
    while i < text.len() {
        let rest = &text[i..];
        if quote.escape && rest.starts_with('\\') {
            i += 1;
            i += text[i..].chars().next().map_or(0, char::len_utf8);
        } else if rest.starts_with(quote.close) {
            return Some(i + quote.close.len());
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn code(lang: &Lang, text: &str, from: usize, mode: &mut Mode, out: &mut Vec<Span>) {
    let to = text.len();
    let mut i = from;
    let mut next = None;
    if let Mode::Scalar(depth) = *mode {
        if text.trim().is_empty() || indent(text) > usize::from(depth) {
            return push(out, indent(text), to, Token::String);
        }
        *mode = Mode::Normal;
    }
    if *mode == Mode::Normal && from == 0 {
        i = match lang.rules {
            Rules::Yaml => yaml_key(text, &mut next, out),
            Rules::Toml => toml_key(text, out),
            _ => 0,
        };
    }
    while i < to {
        match *mode {
            Mode::Block { kind, mut depth } => {
                let (open, close) = lang.block[usize::from(kind)];
                let start = i;
                loop {
                    let rest = &text[i..];
                    let end = rest.find(close);
                    let inner = lang.nested.then(|| rest.find(open)).flatten();
                    match (end, inner) {
                        (_, Some(o)) if end.is_none_or(|e| o < e) => {
                            depth = depth.saturating_add(1);
                            i += o + open.len();
                        }
                        (Some(e), _) => {
                            i += e + close.len();
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                *mode = Mode::Normal;
                                break;
                            }
                        }
                        _ => {
                            i = to;
                            *mode = Mode::Block { kind, depth };
                            break;
                        }
                    }
                }
                push(out, start, i, Token::Comment);
            }
            Mode::Quote(q) => {
                let end = closing(&lang.quotes[usize::from(q)], text, i);
                push(out, i, end.unwrap_or(to), Token::String);
                if end.is_some() {
                    *mode = Mode::Normal;
                }
                i = end.unwrap_or(to);
            }
            Mode::Raw(hashes) => {
                let close = format!("\"{}", "#".repeat(hashes.into()));
                let end = text[i..].find(&close).map(|e| i + e + close.len());
                push(out, i, end.unwrap_or(to), Token::String);
                if end.is_some() {
                    *mode = Mode::Normal;
                }
                i = end.unwrap_or(to);
            }
            Mode::Heredoc(end) => {
                let done = hash(text.trim().trim_end_matches([';', ',', ')'])) == end;
                if done {
                    *mode = Mode::Normal;
                }
                let token = if done { Token::Keyword } else { Token::String };
                return push(out, i, to, token);
            }
            _ => i = step(lang, text, i, mode, &mut next, out),
        }
    }
    if *mode == Mode::Normal
        && let Some(next) = next
    {
        *mode = next;
    }
}

/// Reads one token of ordinary code and returns where the next one starts.
fn step(
    lang: &Lang,
    text: &str,
    i: usize,
    mode: &mut Mode,
    next: &mut Option<Mode>,
    out: &mut Vec<Span>,
) -> usize {
    let to = text.len();
    let rest = &text[i..];
    let Some(c) = rest.chars().next() else {
        return to;
    };
    let after = i + c.len_utf8();
    if c.is_whitespace() {
        return after;
    }
    let before = text[..i].chars().next_back();
    for (kind, (open, _)) in lang.block.iter().enumerate() {
        if rest.starts_with(open) && (!open.starts_with('=') || i == 0) {
            push(out, i, i + open.len(), Token::Comment);
            *mode = Mode::Block {
                kind: kind as u8,
                depth: 1,
            };
            return i + open.len();
        }
    }
    for mark in lang.line {
        let allowed = match *mark {
            "//" => lang.rules != Rules::Css || before != Some(':'),
            "#" if rest.starts_with("#[") && lang.heredoc == Some("<<<") => false,
            "#" | ";" if lang.word_comment => {
                before.is_none_or(|b| b.is_whitespace() || matches!(b, ';' | '('))
            }
            _ => true,
        };
        if allowed && rest.starts_with(mark) {
            push(out, i, to, Token::Comment);
            return to;
        }
    }
    if lang.rust && matches!(c, 'r' | 'b' | 'c') && !before.is_some_and(word) {
        let tail = rest.trim_start_matches(['b', 'c']);
        if let Some(tail) = tail.strip_prefix('r') {
            let hashes = tail.len() - tail.trim_start_matches('#').len();
            if tail[hashes..].starts_with('"') && hashes < 256 {
                let end = to - tail.len() + hashes + 1;
                push(out, i, end, Token::String);
                *mode = Mode::Raw(hashes as u8);
                return end;
            }
        }
    }
    if let Some(mark) = lang.heredoc
        && let Some(tail) = rest.strip_prefix(mark)
        && !tail.starts_with('<')
        && !text[..i].contains("((")
    {
        let soft = tail.trim_start_matches(['-', '~', ' ']);
        let name = soft.trim_start_matches(['"', '\'']);
        let len = name.find(|c| !word(c)).unwrap_or(name.len());
        let quoted = name.len() < soft.len();
        let marked = tail.starts_with(['-', '~']) || quoted || mark == "<<<";
        if name.starts_with(|c: char| c.is_ascii_uppercase() || marked && c.is_alphabetic()) {
            *next = Some(Mode::Heredoc(hash(&name[..len])));
            let end = to - name.len() + len;
            push(out, i, end, Token::Keyword);
            return (end + usize::from(quoted)).min(to);
        }
    }
    if lang.rust && c == '\'' {
        // 'a' is a character, 'a without the closing quote is a lifetime.
        let mut chars = rest[1..].chars();
        let first = chars.next();
        if first != Some('\\') && chars.next() != Some('\'') {
            let len = rest[1..].find(|c| !word(c)).unwrap_or(to - i - 1);
            push(out, i, i + 1 + len, Token::Type);
            return i + 1 + len;
        }
    }
    for (q, quote) in lang.quotes.iter().enumerate() {
        if !rest.starts_with(quote.open) {
            continue;
        }
        if lang.rules == Rules::Yaml
            && !matches!(
                text[..i].trim_end().chars().next_back(),
                None | Some(':' | '[' | '{' | ',' | '-')
            )
        {
            break;
        }
        let start = i + quote.open.len();
        if let Some(end) = closing(quote, text, start) {
            let key = lang.rules == Rules::Json && text[end..].trim_start().starts_with(':');
            push(
                out,
                i,
                end,
                if key { Token::Property } else { Token::String },
            );
            return end;
        }
        if quote.multiline {
            push(out, i, to, Token::String);
            *mode = Mode::Quote(q as u8);
            return to;
        }
        // Without a closing quote this is an apostrophe or an unfinished string.
        return start;
    }
    if lang.script {
        if c == '/'
            && let Some(end) = regex(text, i)
        {
            push(out, i, end, Token::String);
            return end;
        }
        if c == '<' && !before.is_some_and(word) {
            let start = after + usize::from(text[after..].starts_with('/'));
            let len = text[start..]
                .find(|c: char| !word(c) && !matches!(c, '.' | '-'))
                .unwrap_or(to - start);
            if text[start..].starts_with(char::is_alphabetic) {
                push(out, start, start + len, Token::Tag);
                return start + len;
            }
        }
    }
    if lang.preprocessor && c == '#' && text[..i].trim().is_empty() {
        let gap = text[after..].len() - text[after..].trim_start().len();
        let start = after + gap;
        let len = text[start..].find(|c| !word(c)).unwrap_or(to - start);
        push(out, i, start + len, Token::Keyword);
        if text[start..].starts_with("include") {
            push(out, start + len, to, Token::String);
            return to;
        }
        return start + len;
    }
    if lang.rules == Rules::Css {
        return css(lang, text, i, c, out);
    }
    if c.is_ascii_digit() {
        let end = number(text, i);
        push(out, i, end, Token::Constant);
        return end;
    }
    if c == '@' {
        let len = rest[1..].find(|c| !word(c)).unwrap_or(to - i - 1);
        if len > 0 {
            push(out, i, i + 1 + len, Token::Function);
        }
        return i + 1 + len;
    }
    if c.is_alphabetic() || c == '_' || lang.sigils.contains(c) {
        let mut end = after
            + text[after..]
                .find(|c| !word(c) && !(lang.script && c == '$'))
                .unwrap_or(to - after);
        // PowerShell commands contain dashes.
        if lang.block.first().is_some_and(|b| b.0 == "<#") && c.is_alphabetic() {
            end = i + rest.find(|c| !word(c) && c != '-').unwrap_or(to - i);
        }
        if let Some(token) = name(lang, text, i, end) {
            push(out, i, end, token);
        }
        return end;
    }
    if c == '=' && lang.rules == Rules::Code {
        push(out, i, after, Token::Keyword);
    }
    after
}

fn number(text: &str, start: usize) -> usize {
    let mut end = start;
    let mut chars = text[start..].chars().peekable();
    while let Some(c) = chars.next() {
        let joined =
            matches!(c, '.' | '\'') && chars.peek().is_some_and(char::is_ascii_alphanumeric);
        if !(word(c) || joined && chars.peek().is_some_and(char::is_ascii_digit)) {
            break;
        }
        end += c.len_utf8();
    }
    end
}

fn name(lang: &Lang, text: &str, start: usize, end: usize) -> Option<Token> {
    let raw = &text[start..end];
    let lower;
    let key = if lang.ignore_case {
        lower = raw.to_ascii_lowercase();
        lower.as_str()
    } else {
        raw
    };
    let member = text[..start].ends_with('.') && !text[..start].ends_with("..");
    if lang.constants.contains(&key) {
        return Some(Token::Constant);
    }
    if lang.keywords.contains(&key) && (!member || key == "await") {
        return Some(Token::Keyword);
    }
    if lang.types.contains(&key) && !member {
        return Some(Token::Type);
    }
    if raw.starts_with('$') && !lang.script || text[..start].ends_with("const ") {
        return Some(Token::Constant);
    }
    let rest = &text[end..];
    if lang.capitals && raw.starts_with(|c: char| c.is_uppercase()) && !raw.contains('-') {
        let constant = raw.len() > 1 && !raw.contains(|c: char| c.is_lowercase());
        return Some(if constant {
            Token::Constant
        } else {
            Token::Type
        });
    }
    let call = rest.starts_with('(')
        || lang.rust
            && (rest.starts_with("!(") || rest.starts_with("![") || rest.starts_with("! {"))
        || lang.rust && rest.starts_with("::<")
        || raw.contains('-');
    call.then_some(Token::Function)
}

/// End of a regular expression literal, if a slash at this position can start one.
fn regex(text: &str, start: usize) -> Option<usize> {
    let head = text[..start].trim_end();
    let allowed = head.is_empty()
        || head.ends_with([
            '(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '>',
        ])
        || head.ends_with("return");
    if !allowed || head.ends_with('<') {
        return None;
    }
    let mut class = false;
    let mut chars = text[start + 1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' => class = true,
            ']' => class = false,
            '/' if !class && i > 0 => {
                let end = start + 2 + i;
                let flags = text[end..].find(|c: char| !c.is_ascii_lowercase());
                return Some(end + flags.unwrap_or(text.len() - end));
            }
            '/' if !class => return None,
            _ => {}
        }
    }
    None
}

fn css(lang: &Lang, text: &str, i: usize, c: char, out: &mut Vec<Span>) -> usize {
    let to = text.len();
    let part = |c: char| word(c) || c == '-';
    let after = i + c.len_utf8();
    let end = after + text[after..].find(|c| !part(c)).unwrap_or(to - after);
    let token = if c.is_ascii_digit() {
        let mut end = number(text, i);
        end += usize::from(text[end..].starts_with('%'));
        push(out, i, end, Token::Constant);
        return end;
    } else if matches!(c, '@' | '!') {
        Token::Keyword
    } else if c == '#' {
        if text[..i].contains(':') {
            Token::Constant
        } else {
            Token::Function
        }
    } else if c == '.' && text[after..].starts_with(|c: char| c.is_alphabetic() || c == '_') {
        Token::Function
    } else if lang.sigils.contains(c) || text[i..].starts_with("--") {
        Token::Property
    } else if c.is_alphabetic() || c == '-' {
        let rest = &text[end..];
        let value = rest.contains(';') || !rest.contains('{') && !rest.trim_end().ends_with(',');
        if rest.starts_with('(') {
            Token::Function
        } else if rest.trim_start().starts_with(':') && value {
            Token::Property
        } else if text[..i].trim().is_empty() || text[..i].ends_with(['>', '+', '~', ' ']) {
            if text[i..].contains('{') || text.trim_end().ends_with(',') {
                Token::Tag
            } else {
                return end;
            }
        } else {
            return end;
        }
    } else {
        return after;
    };
    push(out, i, end, token);
    end
}

fn yaml_key(text: &str, next: &mut Option<Mode>, out: &mut Vec<Span>) -> usize {
    let mut start = indent(text);
    while text[start..].starts_with("- ") {
        start += 2 + indent(&text[start + 2..]);
    }
    let rest = &text[start..];
    if rest.starts_with(['#', '[', '{', '|', '>']) {
        return start;
    }
    if rest == "---" {
        push(out, start, text.len(), Token::Keyword);
        return text.len();
    }
    let from = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\''))
        .map_or(0, |q| rest[1..].find(q).map_or(0, |i| i + 1));
    let Some(end) = rest[from..]
        .find(": ")
        .map(|e| from + e)
        .or_else(|| rest.trim_end().strip_suffix(':').map(str::len))
    else {
        return start;
    };
    if rest[..end].contains(" #") {
        return start;
    }
    push(out, start, start + end, Token::Property);
    let value = rest[end + 1..].trim();
    if value.starts_with(['|', '>'])
        && value[1..]
            .split(" #")
            .next()
            .unwrap_or_default()
            .trim()
            .chars()
            .all(|c| matches!(c, '+' | '-') || c.is_ascii_digit())
    {
        *next = Some(Mode::Scalar(indent(text).min(u16::MAX.into()) as u16));
    }
    start + end + 1
}

fn toml_key(text: &str, out: &mut Vec<Span>) -> usize {
    let start = indent(text);
    let rest = text[start..].trim_end();
    if rest.starts_with('[') {
        let head = rest.split(" #").next().unwrap_or(rest).trim_end();
        if head.ends_with(']') && !head.contains(',') && head.len() > 2 {
            push(out, start, start + head.len(), Token::Type);
            return start + head.len();
        }
        return start;
    }
    if let Some(end) = rest.find('=')
        && !rest.starts_with(['#', ';'])
        && rest[..end]
            .trim_end()
            .chars()
            .all(|c| word(c) || matches!(c, '-' | '.' | '"' | '\'' | '/' | '@' | ' ' | '*'))
    {
        let key = rest[..end].trim_end();
        push(out, start, start + key.len(), Token::Property);
        return start + end + 1;
    }
    start
}

fn markup(id: u8, text: &str, state: &mut State, out: &mut Vec<Span>) {
    let lang = &LANGS[id as usize];
    let to = text.len();
    let mut i = 0;
    while i < to {
        if let Some(Embed::Inline(inner)) = state.embed {
            let lower = text[i..].to_ascii_lowercase();
            let end = ["</script", "</style"]
                .iter()
                .filter_map(|c| lower.find(c))
                .min()
                .map_or(to, |e| i + e);
            code(
                &LANGS[inner as usize],
                &text[..end],
                i,
                &mut state.mode,
                out,
            );
            if end < to {
                *state = State::default();
            }
            i = end;
            if end == to {
                return;
            }
        }
        let rest = &text[i..];
        match state.mode {
            Mode::Block { .. } => code_comment(lang, text, &mut i, &mut state.mode, out),
            Mode::TagQuote(mark) => {
                let end = rest.find(char::from(mark)).map(|e| i + e + 1);
                push(out, i, end.unwrap_or(to), Token::String);
                if end.is_some() {
                    state.mode = Mode::Tag;
                }
                i = end.unwrap_or(to);
            }
            Mode::Tag => {
                let c = rest.chars().next().unwrap_or(' ');
                if c == '>' {
                    state.mode = Mode::Normal;
                    state.embed = match state.embed {
                        Some(Embed::Opening(inner)) if !text[..i].ends_with('/') => {
                            Some(Embed::Inline(inner))
                        }
                        _ => None,
                    };
                    i += 1;
                } else if matches!(c, '"' | '\'') {
                    push(out, i, i + 1, Token::String);
                    state.mode = Mode::TagQuote(c as u8);
                    i += 1;
                } else {
                    let part = |c: char| word(c) || matches!(c, '-' | ':' | '@' | '.' | '#');
                    let len = rest.find(|c| !part(c)).unwrap_or(rest.len());
                    push(out, i, i + len, Token::Property);
                    i += len.max(if len == 0 { c.len_utf8() } else { 0 });
                }
            }
            _ => {
                let Some(at) = rest.find('<') else { return };
                i += at;
                if text[i..].starts_with("<!--") {
                    code_comment(lang, text, &mut i, &mut state.mode, out);
                    continue;
                }
                let start = i + 1 + usize::from(text[i + 1..].starts_with(['/', '!', '?']));
                let len = text[start..]
                    .find(|c| !word(c) && !matches!(c, '-' | ':' | '.'))
                    .unwrap_or(to - start);
                if len == 0 {
                    i += 1;
                    continue;
                }
                let name = &text[start..start + len];
                push(out, start, start + len, Token::Tag);
                if start == i + 1 {
                    state.embed = match name.to_ascii_lowercase().as_str() {
                        "script" => find("js").map(Embed::Opening),
                        "style" => find("scss").map(Embed::Opening),
                        _ => None,
                    };
                }
                state.mode = Mode::Tag;
                i = start + len;
            }
        }
    }
}
fn code_comment(lang: &Lang, text: &str, i: &mut usize, mode: &mut Mode, out: &mut Vec<Span>) {
    let from = *i
        + if matches!(mode, Mode::Block { .. }) {
            0
        } else {
            lang.block[0].0.len()
        };
    let end = text[from..]
        .find(lang.block[0].1)
        .map(|e| from + e + lang.block[0].1.len());
    push(out, *i, end.unwrap_or(text.len()), Token::Comment);
    *mode = if end.is_some() {
        Mode::Normal
    } else {
        Mode::Block { kind: 0, depth: 1 }
    };
    *i = end.unwrap_or(text.len());
}

fn markdown(id: u8, text: &str, state: &mut State, out: &mut Vec<Span>) {
    let to = text.len();
    let trimmed = text.trim();
    let mark = trimmed
        .bytes()
        .next()
        .filter(|b| matches!(b, b'`' | b'~'))
        .unwrap_or(0);
    let marks = trimmed.bytes().take_while(|b| *b == mark).count().min(255);
    if let Some(Embed::Fence {
        lang,
        mark: open,
        len,
    }) = state.embed
    {
        if mark == open && marks >= usize::from(len) && marks == trimmed.len() {
            *state = State::default();
            return push(out, 0, to, Token::Comment);
        }
        let mut inner = State {
            embed: None,
            mode: state.mode,
        };
        // Nested documents would need a second embedded state. Keep those plain.
        if let Some(lang) = lang
            && !matches!(
                LANGS[lang as usize].rules,
                Rules::Markdown | Rules::Markup | Rules::Diff
            )
        {
            code(&LANGS[lang as usize], text, 0, &mut inner.mode, out);
            state.mode = inner.mode;
        } else if lang.is_some_and(|l| LANGS[l as usize].rules == Rules::Diff) {
            out.extend(scan(lang, text, &mut inner));
        }
        return;
    }
    let lang = &LANGS[id as usize];
    let mut i = 0;
    if state.mode != Mode::Normal {
        code_comment(lang, text, &mut i, &mut state.mode, out);
    } else if marks >= 3 && !(mark == b'`' && trimmed[marks..].contains('`')) {
        state.embed = Some(Embed::Fence {
            lang: fence(&trimmed[marks..]).filter(|_| trimmed.len() > marks),
            mark,
            len: marks as u8,
        });
        return push(out, 0, to, Token::Comment);
    } else {
        let start = indent(text);
        let rest = &text[start..];
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
            return push(out, start, to, Token::Constant);
        }
        if rest.starts_with('>') {
            return push(out, start, to, Token::Tag);
        }
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let bullet = if ["- ", "* ", "+ "].iter().any(|b| rest.starts_with(b)) {
            1
        } else if digits > 0 && rest[digits..].starts_with(". ") {
            digits + 1
        } else {
            0
        };
        push(out, start, start + bullet, Token::Keyword);
        i = start + bullet;
    }
    while i < to {
        let rest = &text[i..];
        if rest.starts_with("<!--") {
            code_comment(lang, text, &mut i, &mut state.mode, out);
        } else if rest.starts_with('`') {
            let n = rest.len() - rest.trim_start_matches('`').len();
            let end = rest[n..].find(&rest[..n]).map(|e| i + e + 2 * n);
            if let Some(end) = end {
                push(out, i, end, Token::String);
            }
            i = end.unwrap_or(i + n);
        } else if let Some(link) = rest.strip_prefix("](")
            && let Some(end) = link.find(')')
        {
            push(out, i + 2, i + 2 + end, Token::Property);
            i += 2 + end;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Token::*;

    fn tokens<'a>(lang: &str, lines: &[&'a str]) -> Vec<Vec<(&'a str, Token)>> {
        let lang = language(&format!("x.{lang}"));
        assert!(lang.is_some());
        let mut state = State::default();
        lines
            .iter()
            .map(|line| {
                scan(lang, line, &mut state)
                    .iter()
                    .map(|(a, b, t)| (&line[*a as usize..*b as usize], *t))
                    .collect()
            })
            .collect()
    }
    fn has(lang: &str, line: &str, part: &str, token: Token) {
        let all = tokens(lang, &[line]);
        assert!(all[0].contains(&(part, token)), "{lang}: {all:?}");
    }

    #[test]
    fn languages_follow_names_extensions_and_fences() {
        for (path, name) in [
            ("src/main.rs", "rs"),
            ("a/B.TSX", "js"),
            ("Dockerfile", "sh"),
            (".bashrc", "sh"),
            ("Cargo.lock", "toml"),
            ("x.d.ts", "js"),
            ("Makefile", "sh"),
            ("view.hpp", "c"),
            (".env.local", "ini"),
            ("Gemfile", "rb"),
        ] {
            assert_eq!(language(path), find(name), "{path}");
        }
        assert_eq!(language("LICENSE"), None);
        assert_eq!(language("notes.txt"), None);
        assert_eq!(fence("rust,ignore"), find("rs"));
        assert_eq!(fence("js {1,3}"), find("js"));
        assert_eq!(fence("text"), None);
        assert_eq!(fence(""), Some(FALLBACK));
    }

    #[test]
    fn hash_comments_depend_on_the_language() {
        has("py", "x = 1 # note", "# note", Comment);
        has("sh", "echo $# # note", "# note", Comment);
        has("yml", "a: b#c # note", "# note", Comment);
        has("rb", "x # note", "# note", Comment);
        has("php", "# note", "# note", Comment);
        has("ps1", "Get-Item x # note", "# note", Comment);
        assert!(
            tokens("rs", &["#[derive(Debug)]"])[0]
                .iter()
                .all(|t| t.1 != Comment)
        );
        assert!(
            tokens("php", &["#[Attribute]"])[0]
                .iter()
                .all(|t| t.1 != Comment)
        );
    }

    #[test]
    fn block_comments_and_strings_span_lines() {
        let rows = tokens(
            "rs",
            &[
                "a /* x /* y */",
                "still */ let",
                "r#\"a",
                "\" // no",
                "\"# + 1",
            ],
        );
        assert_eq!(rows[0], [("/* x /* y */", Comment)]);
        assert_eq!(rows[1], [("still */", Comment), ("let", Keyword)]);
        assert_eq!(rows[3], [("\" // no", String)]);
        assert_eq!(rows[4], [("\"#", String), ("1", Constant)]);
        let rows = tokens("py", &["x = '''a", "# text", "''' # end"]);
        assert_eq!(rows[1], [("# text", String)]);
        assert_eq!(rows[2], [("'''", String), ("# end", Comment)]);
        let rows = tokens("ts", &["const a = `x", "${b} // y`; let"]);
        assert_eq!(rows[1], [("${b} // y`", String), ("let", Keyword)]);
        let rows = tokens("java", &["/**", " * for", " */ int x"]);
        assert_eq!(rows[1], [(" * for", Comment)]);
        assert_eq!(rows[2][1], ("int", Type));
        let rows = tokens("html", &["<!-- a", "b --> <p", "class=\"x", "y\">"]);
        assert_eq!(rows[1], [("b -->", Comment), ("p", Tag)]);
        assert_eq!(rows[2], [("class", Property), ("\"x", String)]);
        assert_eq!(rows[3], [("y\"", String)]);
        let rows = tokens("go", &["x := `a\\", "b` + 1"]);
        assert_eq!(rows[1], [("b`", String), ("1", Constant)]);
        let rows = tokens("rb", &["=begin", "x = 1", "=end", "x = 1"]);
        assert_eq!(rows[1], [("x = 1", Comment)]);
        assert_eq!(rows[3].len(), 2);
    }

    #[test]
    fn heredocs_and_block_scalars_end_where_they_should() {
        let rows = tokens("sh", &["cat <<'EOF' > x", "don't", "EOF", "if true; then"]);
        assert_eq!(rows[1], [("don't", String)]);
        assert_eq!(rows[2], [("EOF", Keyword)]);
        assert_eq!(rows[3][0], ("if", Keyword));
        let rows = tokens("yaml", &["run: |", "  echo: 1", "", "name: 'x'"]);
        assert_eq!(rows[1], [("echo: 1", String)]);
        assert_eq!(rows[3], [("name", Property), ("'x'", String)]);
        has("yml", "it: don't", "it", Property);
        assert_eq!(tokens("yml", &["it: don't", "b: 1"])[1].len(), 2);
    }

    #[test]
    fn common_tokens_in_each_language() {
        for (lang, line, part, token) in [
            ("rs", "fn a<'x>(s: &'x str) -> u8 { b'c'; 'd' }", "'x", Type),
            ("rs", "println!(\"{}\", 0x1f)", "println", Function),
            ("rs", "println!(\"{}\", 0x1f)", "0x1f", Constant),
            ("tsx", "return <Card title={x}/>", "Card", Tag),
            ("js", "a.replace(/['\"]/g, b)", "/['\"]/g", String),
            ("kt", "fun main() {}", "fun", Keyword),
            ("cs", "var x = @\"c:\\\";", "@\"c:\\\"", String),
            ("cpp", "#include <vector>", "#include", Keyword),
            ("cpp", "size_t n = 1'000;", "1'000", Constant),
            ("swift", "guard let x = y else {}", "guard", Keyword),
            ("ruby", "def call(x)", "call", Function),
            ("php", "echo $name;", "$name", Constant),
            ("ps1", "Get-ChildItem -Path x", "Get-ChildItem", Function),
            ("sql", "SELECT id FROM t -- all", "SELECT", Keyword),
            ("sql", "SELECT id FROM t -- all", "-- all", Comment),
            ("css", "  color: #fff;", "color", Property),
            ("css", "  color: #fff;", "#fff", Constant),
            ("css", "a:hover {", "a", Tag),
            ("scss", "$x: 1px; // y", "// y", Comment),
            ("json", "{\"a\": \"b\"}", "\"a\"", Property),
            ("json", "{\"a\": \"b\"}", "\"b\"", String),
            ("toml", "[package.x]", "[package.x]", Type),
            ("toml", "name = \"x\" # y", "name", Property),
            ("md", "# Title", "# Title", Constant),
            ("md", "a `b` [c](d)", "d", Property),
            ("xml", "<a href='x'>", "href", Property),
        ] {
            has(lang, line, part, token);
        }
        assert!(tokens("js", &["a / b / c"])[0].is_empty());
    }

    #[test]
    fn embedded_code_uses_its_own_rules() {
        let rows = tokens(
            "md",
            &[
                "```rust",
                "let x = 1; /*",
                "*/ fn",
                "```",
                "let",
                "~~~",
                "let",
                "~~~",
            ],
        );
        assert_eq!(rows[1][0], ("let", Keyword));
        assert_eq!(rows[2][1], ("fn", Keyword));
        assert!(rows[4].is_empty() && rows[6].is_empty());
        let rows = tokens(
            "html",
            &["<script type=\"m\">", "let a = 1", "</script>", "let"],
        );
        assert_eq!(rows[1][0], ("let", Keyword));
        assert_eq!(rows[2], [("script", Tag)]);
        assert!(rows[3].is_empty());
        has("html", "<style>a{color:red;}</style>", "color", Property);
    }

    #[test]
    fn a_hunk_can_start_inside_a_comment() {
        let lang = find("rs");
        let mut state = opening(lang, [" * a", " */", "fn x() {}"].into_iter());
        assert_eq!(scan(lang, " * a", &mut state)[0].2, Comment);
        scan(lang, " */", &mut state);
        assert_eq!(scan(lang, "fn", &mut state)[0].2, Keyword);
        for lines in [["/* a */", "b */"], ["glob(\"**/*.rs\")", ""]] {
            assert_eq!(opening(lang, lines.into_iter()), State::default());
        }
    }

    #[test]
    fn arbitrary_input_never_splits_characters() {
        let pieces = [
            "'", "\"", "`", "/*", "*/", "é", "🙂", "\\", "#", "<", ">", "=", "$", "@", "/", "a",
            " ", ":", "|", "<<", "EOF", "r#", "-", "0", ".", "[", "]", "<!--", "script", "```",
            "--", "(",
        ];
        let mut seed = 7usize;
        for id in 0..LANGS.len() {
            let mut state = State::default();
            for _ in 0..1500 {
                let mut line = std::string::String::new();
                for _ in 0..seed % 9 {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    line.push_str(pieces[(seed >> 33) % pieces.len()]);
                }
                seed = seed.wrapping_add(11400714819323198485);
                let spans = scan(Some(id as u8), &line, &mut state);
                let mut last = 0;
                for (a, b, _) in spans.iter() {
                    assert!(*a >= last && b > a && line.get(*a as usize..*b as usize).is_some());
                    last = *b;
                }
            }
        }
    }
}
