use std::fs::File;
use std::io::{self, Read, Write};
use std::iter::Peekable;
use std::slice::Iter;

// Lexer
#[derive(Debug, PartialEq)]
pub enum Block {
    Heading { level: usize, content: Vec<Inline> },
    Paragraph(Vec<Inline>),
}

#[derive(Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
}

#[derive(Debug, PartialEq, Clone)]
pub enum Token {
    Heading(usize), // '#'
    Star,           // '*' italic
    DoubleStar,     // '**' bold
    Newline,        // '\n'
    Text(String),   // Text
}

pub fn tokenize(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();

    while let Some(&ch) = chars.peek() {
        match ch {
            '#' => {
                let mut level = 0;
                while let Some(&'#') = chars.peek() {
                    level += 1;
                    chars.next();
                }
                if let Some(&' ') = chars.peek() {
                    chars.next();
                }
                tokens.push(Token::Heading(level));
            }
            '*' => {
                chars.next();
                if let Some(&'*') = chars.peek() {
                    chars.next();
                    tokens.push(Token::DoubleStar);
                } else {
                    tokens.push(Token::Star);
                }
            }
            '\n' => {
                chars.next();
                tokens.push(Token::Newline);
            }
            _ => {
                let mut text = String::new();
                while let Some(&c) = chars.peek() {
                    if c == '#' || c == '*' || c == '\n' {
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

// Parser
pub struct Parser<'a> {
    tokens: Peekable<Iter<'a, Token>>,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        Self {
            tokens: tokens.iter().peekable(),
        }
    }

    pub fn parse(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();

        while let Some(token) = self.tokens.peek() {
            match token {
                Token::Newline => {
                    self.tokens.next();
                }
                Token::Heading(_) => {
                    blocks.push(self.parse_heading());
                }
                _ => {
                    blocks.push(self.parse_paragraph());
                }
            }
        }

        blocks
    }

    fn parse_heading(&mut self) -> Block {
        let level = if let Some(Token::Heading(lvl)) = self.tokens.next() {
            (*lvl).min(6)
        } else {
            1
        };
        let content = self.parse_inlines(None);
        Block::Heading { level, content }
    }

    fn parse_paragraph(&mut self) -> Block {
        let content = self.parse_inlines(None);
        Block::Paragraph(content)
    }

    fn parse_inlines(&mut self, stop_token: Option<&Token>) -> Vec<Inline> {
        let mut inlines = Vec::new();

        while let Some(&token) = self.tokens.peek() {
            if Some(token) == stop_token {
                self.tokens.next();
                break;
            }

            if token == &Token::Newline {
                self.tokens.next();
                break;
            }

            match self.tokens.next().unwrap() {
                Token::Text(t) => inlines.push(Inline::Text(t.clone())),
                Token::DoubleStar => {
                    let children = self.parse_inlines(Some(&Token::DoubleStar));
                    inlines.push(Inline::Bold(children));
                }
                Token::Star => {
                    let children = self.parse_inlines(Some(&Token::Star));
                    inlines.push(Inline::Italic(children));
                }
                Token::Heading(_) => inlines.push(Inline::Text("#".to_string())),
                Token::Newline => unreachable!(),
            }
        }

        inlines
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
        }
    }

    html
}

fn render_inlines(inlines: &[Inline]) -> String {
    let mut out = String::new();

    for inline in inlines {
        match inline {
            Inline::Text(text) => out.push_str(text),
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

fn main() -> io::Result<()> {
    let mut file = File::open("markdown.md")?;
    let mut output_file = File::create("output.html")?;

    let mut markdown = String::new();
    file.read_to_string(&mut markdown)?;

    // Lexing
    let tokens = tokenize(&markdown);

    // Parsing
    let mut parser = Parser::new(&tokens);
    let ast = parser.parse();
    println!("AST:\n{:#?}\n", ast);

    // Code Generation
    let html = generate_html(&ast);
    println!("HTML:\n{}", html);

    output_file.write_all(html.as_bytes())?;
    Ok(())
}
