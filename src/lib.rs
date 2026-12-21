use std::iter::Peekable;

// AST
#[derive(Debug, PartialEq)]
pub enum Block {
    Heading { level: usize, content: Vec<Inline> },
    Paragraph(Vec<Inline>),
    Separator,
}

#[derive(Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
}

// Lexer
#[derive(Debug, PartialEq, Clone)]
pub enum Token {
    Hash(usize),
    Star(usize),
    Dash(usize),
    Underscore(usize),
    Space(usize),
    Newline,
    Text(String),
}

pub fn tokenize(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();

    while let Some(&ch) = chars.peek() {
        match ch {
            '\n' => {
                chars.next();
                tokens.push(Token::Newline);
            }
            '\r' => {
                chars.next();
                if let Some(&'\n') = chars.peek() {
                    chars.next();
                }
                tokens.push(Token::Newline);
            }
            ' ' => {
                let count = consume_while(&mut chars, ' ');
                tokens.push(Token::Space(count));
            }
            '#' => {
                let count = consume_while(&mut chars, '#');
                tokens.push(Token::Hash(count));
            }
            '*' => {
                let count = consume_while(&mut chars, '*');
                tokens.push(Token::Star(count));
            }
            '-' => {
                let count = consume_while(&mut chars, '-');
                tokens.push(Token::Dash(count));
            }
            '_' => {
                let count = consume_while(&mut chars, '_');
                tokens.push(Token::Underscore(count));
            }
            _ => {
                let mut text = String::new();
                while let Some(&c) = chars.peek() {
                    if matches!(c, '\n' | '\r' | ' ' | '#' | '*' | '-' | '_') {
                        break;
                    }
                    text.push(c);
                    chars.next();
                }
                tokens.push(Token::Text(text));
            }
        }
    }

    tokens
}

fn consume_while<I: Iterator<Item = char>>(chars: &mut Peekable<I>, target: char) -> usize {
    let mut count = 0;
    while let Some(&c) = chars.peek() {
        if c == target {
            count += 1;
            chars.next();
        } else {
            break;
        }
    }
    count
}

// Parser
pub struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    pub fn parse(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();

        while let Some(token) = self.peek() {
            match token {
                Token::Newline => {
                    self.next();
                }
                _ if self.is_thematic_break() => {
                    self.consume_line();
                    blocks.push(Block::Separator);
                }
                _ if self.is_atx_heading() => {
                    blocks.push(self.parse_heading());
                }
                _ => {
                    blocks.push(self.parse_paragraph());
                }
            }
        }

        blocks
    }

    fn is_thematic_break(&self) -> bool {
        let mut idx = self.pos;

        if let Some(Token::Space(n)) = self.tokens.get(idx) {
            if *n > 3 {
                return false;
            }
            idx += 1;
        }

        #[derive(PartialEq, Copy, Clone)]
        enum Marker {
            Dash,
            Star,
            Underscore,
        }

        let mut marker: Option<Marker> = None;
        let mut count = 0;

        while let Some(tok) = self.tokens.get(idx) {
            match tok {
                Token::Newline => break,
                Token::Space(_) => {}
                Token::Dash(n) => {
                    if marker.is_some() && marker != Some(Marker::Dash) {
                        return false;
                    }
                    marker = Some(Marker::Dash);
                    count += n;
                }
                Token::Star(n) => {
                    if marker.is_some() && marker != Some(Marker::Star) {
                        return false;
                    }
                    marker = Some(Marker::Star);
                    count += n;
                }
                Token::Underscore(n) => {
                    if marker.is_some() && marker != Some(Marker::Underscore) {
                        return false;
                    }
                    marker = Some(Marker::Underscore);
                    count += n;
                }
                _ => return false,
            }
            idx += 1;
        }

        count >= 3
    }

    fn is_atx_heading(&self) -> bool {
        let mut idx = self.pos;
        if let Some(Token::Space(n)) = self.tokens.get(idx) {
            if *n > 3 {
                return false;
            }
            idx += 1;
        }
        match self.tokens.get(idx) {
            Some(Token::Hash(lvl)) if (1..=6).contains(lvl) => matches!(
                self.tokens.get(idx + 1),
                None | Some(Token::Space(_)) | Some(Token::Newline)
            ),
            _ => false,
        }
    }

    fn consume_line(&mut self) {
        while let Some(tok) = self.next() {
            if matches!(tok, Token::Newline) {
                break;
            }
        }
    }

    fn parse_heading(&mut self) -> Block {
        if let Some(Token::Space(_)) = self.peek() {
            self.next();
        }
        let level = match self.next() {
            Some(Token::Hash(lvl)) => *lvl,
            _ => 1,
        };
        if let Some(Token::Space(_)) = self.peek() {
            self.next();
        }
        let content = self.parse_inlines(None);
        Block::Heading { level, content }
    }

    fn parse_paragraph(&mut self) -> Block {
        if let Some(Token::Space(n)) = self.peek() {
            if *n <= 3 {
                self.next();
            }
        }
        let content = self.parse_inlines(None);
        Block::Paragraph(content)
    }

    fn parse_inlines(&mut self, stop_stars: Option<usize>) -> Vec<Inline> {
        let mut inlines = Vec::new();

        while let Some(token) = self.peek() {
            if matches!(token, Token::Newline) {
                self.next();
                break;
            }

            if let Some(target) = stop_stars {
                if let Token::Star(n) = token {
                    if *n >= target {
                        self.pos += 1;
                        if *n > target {
                            push_text(&mut inlines, &"*".repeat(*n - target));
                        }
                        break;
                    }
                }
            }

            match self.next().unwrap() {
                Token::Text(t) => push_text(&mut inlines, t),
                Token::Space(n) => push_text(&mut inlines, &" ".repeat(*n)),
                Token::Hash(n) => push_text(&mut inlines, &"#".repeat(*n)),
                Token::Dash(n) => push_text(&mut inlines, &"-".repeat(*n)),
                Token::Underscore(n) => push_text(&mut inlines, &"_".repeat(*n)),
                Token::Star(n) => match *n {
                    2 => {
                        let children = self.parse_inlines(Some(2));
                        inlines.push(Inline::Bold(children));
                    }
                    1 => {
                        let children = self.parse_inlines(Some(1));
                        inlines.push(Inline::Italic(children));
                    }
                    other => push_text(&mut inlines, &"*".repeat(other)),
                },
                Token::Newline => unreachable!(),
            }
        }

        inlines
    }
}

fn push_text(inlines: &mut Vec<Inline>, s: &str) {
    if let Some(Inline::Text(last)) = inlines.last_mut() {
        last.push_str(s);
    } else {
        inlines.push(Inline::Text(s.to_string()));
    }
}

// Output
pub fn generate_html(blocks: &[Block]) -> String {
    let mut html = String::new();

    for block in blocks {
        match block {
            Block::Heading { level, content } => {
                html.push_str(&format!("<h{}>", level));
                html.push_str(&render_inlines(content));
                html.push_str(&format!("</h{}>\n", level));
            }
            Block::Paragraph(content) => {
                html.push_str("<p>");
                html.push_str(&render_inlines(content));
                html.push_str("</p>\n");
            }
            Block::Separator => html.push_str("<hr />\n"),
        }
    }

    html
}

fn render_inlines(inlines: &[Inline]) -> String {
    let mut out = String::new();

    for inline in inlines {
        match inline {
            Inline::Text(text) => out.push_str(&escape_html(text)),
            Inline::Bold(children) => {
                out.push_str("<strong>");
                out.push_str(&render_inlines(children));
                out.push_str("</strong>");
            }
            Inline::Italic(children) => {
                out.push_str("<em>");
                out.push_str(&render_inlines(children));
                out.push_str("</em>");
            }
        }
    }
    out
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn compile(markdown: &str) -> String {
    // Lexing
    let tokens = tokenize(markdown);

    // Parsing
    let mut parser = Parser::new(&tokens);
    let ast = parser.parse();
    println!("AST:\n{:#?}\n", ast);

    // Code Generation
    let html = generate_html(&ast);
    println!("HTML:\n{}", html);

    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_separators_and_blocks() {
        let md = "# Title\n\nHello **world** and *rust*.\n---\n  - - -  \n***\n___\nfoo---bar\n";
        let html = compile(md);
        assert_eq!(
            html,
            "<h1>Title</h1>\n\
             <p>Hello <strong>world</strong> and <em>rust</em>.</p>\n\
             <hr />\n\
             <hr />\n\
             <hr />\n\
             <hr />\n\
             <p>foo---bar</p>\n"
        );
    }
}
