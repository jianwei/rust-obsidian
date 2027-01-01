use std::fmt;

use regex::{Regex, RegexBuilder};

/// 搜索查询解析错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    UnterminatedQuote,
    UnterminatedRegex,
    UnterminatedProperty,
    UnbalancedParenthesis,
    InvalidRegex(String),
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnterminatedQuote => f.write_str("引号未闭合"),
            Self::UnterminatedRegex => f.write_str("正则表达式未闭合"),
            Self::UnterminatedProperty => f.write_str("属性查询方括号未闭合"),
            Self::UnbalancedParenthesis => f.write_str("括号不匹配"),
            Self::InvalidRegex(message) => write!(f, "正则语法错误：{message}"),
        }
    }
}

impl std::error::Error for QueryError {}

/// 解析后的搜索查询；空查询的 `expr` 为 `None`。
#[derive(Debug, Clone)]
pub struct Query {
    pub expr: Option<QueryExpr>,
    pub case_sensitive: bool,
}

#[derive(Debug, Clone)]
pub enum QueryExpr {
    And(Vec<QueryExpr>),
    Or(Vec<QueryExpr>),
    Not(Box<QueryExpr>),
    Term(QueryTerm),
    Property(PropertyTerm),
}

#[derive(Debug, Clone)]
pub struct PropertyTerm {
    pub key: String,
    pub value: Option<Pattern>,
}

#[derive(Debug, Clone)]
pub struct QueryTerm {
    pub scope: TermScope,
    pub pattern: Pattern,
}

/// 查询限定范围，对应 Obsidian 搜索操作符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermScope {
    Any,
    File,
    Path,
    Content,
    Line,
    Block,
    Section,
    Tag,
    Task,
    TaskTodo,
    TaskDone,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Literal(String),
    Regex(Regex),
}

impl Pattern {
    pub fn regex(&self) -> bool {
        matches!(self, Self::Regex(_))
    }

    /// 用于摘要与调试的原始模式文本。
    pub fn source(&self) -> &str {
        match self {
            Self::Literal(text) => text,
            Self::Regex(regex) => regex.as_str(),
        }
    }
}

/// 解析 Obsidian 风格的搜索查询。
pub fn parse_query(input: &str) -> Result<Query, QueryError> {
    let mut case_sensitive = false;
    let tokens = tokenize(input, &mut case_sensitive)?;
    if tokens.is_empty() {
        return Ok(Query {
            expr: None,
            case_sensitive,
        });
    }
    let mut parser = Parser {
        tokens: &tokens,
        position: 0,
        case_sensitive,
    };
    let expr = parser.parse_or()?;
    if parser.position != tokens.len() {
        return Err(QueryError::UnbalancedParenthesis);
    }
    Ok(Query {
        expr: Some(expr),
        case_sensitive,
    })
}

#[derive(Debug, Clone)]
enum Token {
    Or,
    Open,
    Close,
    Not,
    Term(TokenTerm),
}

#[derive(Debug, Clone)]
struct TokenTerm {
    scope: TokenScope,
    raw: String,
    regex: bool,
}

#[derive(Debug, Clone)]
enum TokenScope {
    Plain(TermScope),
    Property { key: String, value: Option<String> },
}

fn tokenize(input: &str, case_sensitive: &mut bool) -> Result<Vec<Token>, QueryError> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        match ch {
            '(' => {
                tokens.push(Token::Open);
                index += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                index += 1;
            }
            '|' => {
                tokens.push(Token::Or);
                index += 1;
            }
            '-' if index + 1 < chars.len() && !chars[index + 1].is_whitespace() => {
                tokens.push(Token::Not);
                index += 1;
            }
            '[' => {
                let (content, next) = read_delimited(&chars, index + 1, ']')
                    .ok_or(QueryError::UnterminatedProperty)?;
                tokens.push(Token::Term(parse_property_token(&content)?));
                index = next;
            }
            _ => {
                let (token, next) = read_term(&chars, index)?;
                index = next;
                match token {
                    ParsedToken::Flag(value) => *case_sensitive = value,
                    ParsedToken::Or => tokens.push(Token::Or),
                    ParsedToken::Term(term) => tokens.push(Token::Term(term)),
                }
            }
        }
    }
    Ok(tokens)
}

enum ParsedToken {
    Flag(bool),
    Or,
    Term(TokenTerm),
}

fn read_term(chars: &[char], start: usize) -> Result<(ParsedToken, usize), QueryError> {
    if chars[start] == '"' {
        let (content, next) = read_quoted(chars, start + 1)?;
        return Ok((
            ParsedToken::Term(TokenTerm {
                scope: TokenScope::Plain(TermScope::Any),
                raw: content,
                regex: false,
            }),
            next,
        ));
    }
    if chars[start] == '/' {
        let (content, next) = read_regex(chars, start + 1)?;
        return Ok((
            ParsedToken::Term(TokenTerm {
                scope: TokenScope::Plain(TermScope::Any),
                raw: content,
                regex: true,
            }),
            next,
        ));
    }
    let mut ident_end = start;
    while ident_end < chars.len()
        && (chars[ident_end].is_alphanumeric() || chars[ident_end] == '-')
    {
        ident_end += 1;
    }
    if ident_end < chars.len() && chars[ident_end] == ':' {
        let name: String = chars[start..ident_end].iter().collect();
        let name = name.to_ascii_lowercase();
        if name == "match-case" {
            return Ok((ParsedToken::Flag(true), ident_end + 1));
        }
        if name == "ignore-case" {
            return Ok((ParsedToken::Flag(false), ident_end + 1));
        }
        if let Some(scope) = scope_from_name(&name) {
            let (raw, regex, next) = read_pattern(chars, ident_end + 1)?;
            return Ok((
                ParsedToken::Term(TokenTerm { scope, raw, regex }),
                next,
            ));
        }
    }
    let mut end = start;
    let mut word = String::new();
    while end < chars.len()
        && !chars[end].is_whitespace()
        && chars[end] != '('
        && chars[end] != ')'
    {
        word.push(chars[end]);
        end += 1;
    }
    if word == "OR" {
        return Ok((ParsedToken::Or, end));
    }
    let (scope, raw) = if let Some(tag) = word.strip_prefix('#') {
        (TokenScope::Plain(TermScope::Tag), tag.to_owned())
    } else {
        (TokenScope::Plain(TermScope::Any), word)
    };
    Ok((
        ParsedToken::Term(TokenTerm {
            scope,
            raw,
            regex: false,
        }),
        end,
    ))
}

fn read_pattern(chars: &[char], start: usize) -> Result<(String, bool, usize), QueryError> {
    if start >= chars.len() {
        return Ok((String::new(), false, start));
    }
    match chars[start] {
        '"' => {
            let (content, next) = read_quoted(chars, start + 1)?;
            Ok((content, false, next))
        }
        '/' => {
            let (content, next) = read_regex(chars, start + 1)?;
            Ok((content, true, next))
        }
        _ => {
            let mut index = start;
            let mut word = String::new();
            while index < chars.len()
                && !chars[index].is_whitespace()
                && chars[index] != ')' && chars[index] != '('
            {
                word.push(chars[index]);
                index += 1;
            }
            Ok((word, false, index))
        }
    }
}

fn read_quoted(chars: &[char], start: usize) -> Result<(String, usize), QueryError> {
    let mut index = start;
    let mut content = String::new();
    while index < chars.len() {
        if chars[index] == '"' {
            return Ok((content, index + 1));
        }
        content.push(chars[index]);
        index += 1;
    }
    Err(QueryError::UnterminatedQuote)
}

fn read_regex(chars: &[char], start: usize) -> Result<(String, usize), QueryError> {
    let mut index = start;
    let mut content = String::new();
    while index < chars.len() {
        if chars[index] == '\\' && index + 1 < chars.len() {
            content.push(chars[index]);
            content.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if chars[index] == '/' {
            return Ok((content, index + 1));
        }
        content.push(chars[index]);
        index += 1;
    }
    Err(QueryError::UnterminatedRegex)
}

fn read_delimited(chars: &[char], start: usize, close: char) -> Option<(String, usize)> {
    let mut index = start;
    let mut content = String::new();
    while index < chars.len() {
        if chars[index] == close {
            return Some((content, index + 1));
        }
        content.push(chars[index]);
        index += 1;
    }
    None
}

fn scope_from_name(name: &str) -> Option<TokenScope> {
    let scope = match name {
        "file" => TermScope::File,
        "path" => TermScope::Path,
        "content" => TermScope::Content,
        "line" => TermScope::Line,
        "block" => TermScope::Block,
        "section" => TermScope::Section,
        "tag" => TermScope::Tag,
        "task" => TermScope::Task,
        "task-todo" => TermScope::TaskTodo,
        "task-done" => TermScope::TaskDone,
        "any" => TermScope::Any,
        _ => return None,
    };
    Some(TokenScope::Plain(scope))
}

fn parse_property_token(content: &str) -> Result<TokenTerm, QueryError> {
    let (key, value) = match content.split_once(':') {
        Some((key, value)) => (key.trim().to_owned(), Some(value.trim().to_owned())),
        None => (content.trim().to_owned(), None),
    };
    Ok(TokenTerm {
        scope: TokenScope::Property { key, value },
        raw: String::new(),
        regex: false,
    })
}

struct Parser<'a> {
    tokens: &'a [Token],
    position: usize,
    case_sensitive: bool,
}

impl Parser<'_> {
    fn parse_or(&mut self) -> Result<QueryExpr, QueryError> {
        let mut items = vec![self.parse_and()?];
        while matches!(self.tokens.get(self.position), Some(Token::Or)) {
            self.position += 1;
            items.push(self.parse_and()?);
        }
        Ok(if items.len() == 1 {
            items.pop().expect("至少一项")
        } else {
            QueryExpr::Or(items)
        })
    }

    fn parse_and(&mut self) -> Result<QueryExpr, QueryError> {
        let mut items = Vec::new();
        while let Some(token) = self.tokens.get(self.position) {
            if matches!(token, Token::Or | Token::Close) {
                break;
            }
            items.push(self.parse_unary()?);
        }
        if items.is_empty() {
            return Err(QueryError::UnbalancedParenthesis);
        }
        Ok(if items.len() == 1 {
            items.pop().expect("至少一项")
        } else {
            QueryExpr::And(items)
        })
    }

    fn parse_unary(&mut self) -> Result<QueryExpr, QueryError> {
        match self.tokens.get(self.position).cloned() {
            Some(Token::Not) => {
                self.position += 1;
                Ok(QueryExpr::Not(Box::new(self.parse_unary()?)))
            }
            Some(Token::Open) => {
                self.position += 1;
                let expr = self.parse_or()?;
                if !matches!(self.tokens.get(self.position), Some(Token::Close)) {
                    return Err(QueryError::UnbalancedParenthesis);
                }
                self.position += 1;
                Ok(expr)
            }
            Some(Token::Term(term)) => {
                self.position += 1;
                self.build_term(term)
            }
            _ => Err(QueryError::UnbalancedParenthesis),
        }
    }

    fn build_term(&self, term: TokenTerm) -> Result<QueryExpr, QueryError> {
        match term.scope {
            TokenScope::Plain(scope) => {
                let pattern = build_pattern(&term.raw, term.regex, self.case_sensitive)?;
                Ok(QueryExpr::Term(QueryTerm { scope, pattern }))
            }
            TokenScope::Property { key, value } => {
                let value = value.map(Pattern::Literal);
                Ok(QueryExpr::Property(PropertyTerm { key, value }))
            }
        }
    }
}

fn build_pattern(raw: &str, regex: bool, case_sensitive: bool) -> Result<Pattern, QueryError> {
    if regex {
        let compiled = RegexBuilder::new(raw)
            .case_insensitive(!case_sensitive)
            .build()
            .map_err(|error| QueryError::InvalidRegex(error.to_string()))?;
        Ok(Pattern::Regex(compiled))
    } else {
        Ok(Pattern::Literal(raw.to_owned()))
    }
}

/// 正则表达式辅助：在查询中把字面量视为模式匹配。
pub(crate) fn literal_contains(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

/// 模式匹配辅助：区分字面量与正则。
pub(crate) fn pattern_matches(haystack: &str, pattern: &Pattern, case_sensitive: bool) -> bool {
    match pattern {
        Pattern::Literal(needle) => literal_contains(haystack, needle, case_sensitive),
        Pattern::Regex(regex) => regex.is_match(haystack),
    }
}

impl Pattern {
    pub fn matches(&self, haystack: &str, case_sensitive: bool) -> bool {
        pattern_matches(haystack, self, case_sensitive)
    }
}

impl Query {
    /// 查询是否包含需要标签/标题分析的项。
    pub(crate) fn needs_metadata(&self) -> bool {
        fn walk(expr: &QueryExpr) -> bool {
            match expr {
                QueryExpr::And(items) | QueryExpr::Or(items) => items.iter().any(walk),
                QueryExpr::Not(inner) => walk(inner),
                QueryExpr::Term(term) => matches!(
                    term.scope,
                    TermScope::Tag | TermScope::Section
                ),
                QueryExpr::Property(_) => true,
            }
        }
        self.expr.as_ref().is_some_and(walk)
    }
}
