//! Tiny arithmetic evaluator for inline calculator results.
//!
//! Supports `+ - * / % ^`, parentheses, decimals and unary signs.

/// Evaluate `input` and return a display string when it is a valid expression
/// that actually looks like arithmetic (contains an operator and a digit).
pub fn evaluate(input: &str) -> Option<String> {
    let expr = input.trim();
    if expr.is_empty() {
        return None;
    }
    let has_operator = expr.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '×' | '÷'));
    let has_digit = expr.chars().any(|c| c.is_ascii_digit());
    if !has_operator || !has_digit {
        return None;
    }

    let tokens = tokenize(expr)?;
    // A trailing binary operator is still being typed; don't flash results.
    if matches!(tokens.last(), Some(Token::Op(_)) | Some(Token::LParen)) {
        return None;
    }

    let mut parser = Parser { tokens: &tokens, pos: 0 };
    let value = parser.expression()?;
    if parser.pos != tokens.len() || !value.is_finite() {
        return None;
    }
    Some(format_number(value))
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    // Avoid floating point noise such as 0.30000000000000004.
    let rounded = (value * 1e10).round() / 1e10;
    if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
        return format!("{}", rounded as i64);
    }
    let mut s = format!("{:.10}", rounded);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Op(Op),
    LParen,
    RParen,
}

fn tokenize(expr: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() && (chars[i].is_ascii_digit() || (chars[i] == '.' && !seen_dot)) {
                if chars[i] == '.' {
                    seen_dot = true;
                }
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let value: f64 = text.parse().ok()?;
            tokens.push(Token::Num(value));
            continue;
        }
        match ch {
            '+' => tokens.push(Token::Op(Op::Add)),
            '-' | '−' => tokens.push(Token::Op(Op::Sub)),
            '*' | '×' => tokens.push(Token::Op(Op::Mul)),
            '/' | '÷' => tokens.push(Token::Op(Op::Div)),
            '%' => tokens.push(Token::Op(Op::Rem)),
            '^' => tokens.push(Token::Op(Op::Pow)),
            '(' | '（' => tokens.push(Token::LParen),
            ')' | '）' => tokens.push(Token::RParen),
            _ => return None,
        }
        i += 1;
    }
    Some(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            match self.peek() {
                Some(Token::Op(Op::Add)) => {
                    self.pos += 1;
                    value += self.term()?;
                }
                Some(Token::Op(Op::Sub)) => {
                    self.pos += 1;
                    value -= self.term()?;
                }
                _ => break,
            }
        }
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            match self.peek() {
                Some(Token::Op(Op::Mul)) => {
                    self.pos += 1;
                    value *= self.unary()?;
                }
                Some(Token::Op(Op::Div)) => {
                    self.pos += 1;
                    let rhs = self.unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    value /= rhs;
                }
                Some(Token::Op(Op::Rem)) => {
                    self.pos += 1;
                    let rhs = self.unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    value %= rhs;
                }
                _ => break,
            }
        }
        Some(value)
    }

    /// Unary signs bind looser than exponentiation: -2^2 == -(2^2).
    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Op(Op::Sub)) => {
                self.pos += 1;
                Some(-self.unary()?)
            }
            Some(Token::Op(Op::Add)) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        if matches!(self.peek(), Some(Token::Op(Op::Pow))) {
            self.pos += 1;
            // Right-associative, and the exponent may carry a unary sign.
            let exponent = self.unary()?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        match self.peek().cloned() {
            Some(Token::Num(n)) => {
                self.pos += 1;
                Some(n)
            }
            Some(Token::LParen) => {
                self.pos += 1;
                let value = self.expression()?;
                if matches!(self.peek(), Some(Token::RParen)) {
                    self.pos += 1;
                    Some(value)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(evaluate("1+2*3").as_deref(), Some("7"));
        assert_eq!(evaluate("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(evaluate("2^3^2").as_deref(), Some("512"));
        assert_eq!(evaluate("-2^2").as_deref(), Some("-4"));
    }

    #[test]
    fn decimal_noise_is_trimmed() {
        assert_eq!(evaluate("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(evaluate("10/4").as_deref(), Some("2.5"));
    }

    #[test]
    fn non_expressions_are_rejected() {
        assert_eq!(evaluate("win11"), None);
        assert_eq!(evaluate("123"), None);
        assert_eq!(evaluate("1/0"), None);
        assert_eq!(evaluate("1+"), None);
        assert_eq!(evaluate("(1+2"), None);
    }
}
