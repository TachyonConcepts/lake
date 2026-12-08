// An expression tree with its nodes in a lake: they point at each other
// with plain references, nothing is freed one by one, and the whole tree
// goes away in one store when the expression is done.
//
//     cargo run --example parse_tree

use lake::Lake;

enum Expr<'a> {
    Num(i64),
    Add(&'a Expr<'a>, &'a Expr<'a>),
    Mul(&'a Expr<'a>, &'a Expr<'a>),
}

struct Parser<'a, 's> {
    lake: &'a Lake,
    src: &'s [u8],
    at: usize,
}

impl<'a> Parser<'a, '_> {
    fn peek(&mut self) -> Option<u8> {
        while self.src.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        self.src.get(self.at).copied()
    }

    // sum := product ('+' product)*
    fn sum(&mut self) -> &'a Expr<'a> {
        let mut left = self.product();
        while self.peek() == Some(b'+') {
            self.at += 1;
            let right = self.product();
            left = self.lake.alloc(Expr::Add(left, right));
        }
        left
    }

    // product := atom ('*' atom)*
    fn product(&mut self) -> &'a Expr<'a> {
        let mut left = self.atom();
        while self.peek() == Some(b'*') {
            self.at += 1;
            let right = self.atom();
            left = self.lake.alloc(Expr::Mul(left, right));
        }
        left
    }

    // atom := number | '(' sum ')'
    fn atom(&mut self) -> &'a Expr<'a> {
        if self.peek() == Some(b'(') {
            self.at += 1;
            let inner = self.sum();
            assert_eq!(self.peek(), Some(b')'), "missing )");
            self.at += 1;
            return inner;
        }
        let start = self.at;
        while self.src.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.src[start..self.at]).unwrap();
        self.lake
            .alloc(Expr::Num(digits.parse().expect("a number")))
    }
}

fn eval(e: &Expr<'_>) -> i64 {
    match *e {
        Expr::Num(n) => n,
        Expr::Add(a, b) => eval(a) + eval(b),
        Expr::Mul(a, b) => eval(a) * eval(b),
    }
}

fn main() {
    let mut lake = Lake::new(64 * 1024);
    for src in ["1 + 2 * 3", "(1 + 2) * 3", "2 * (3 + 4) * 5 + 1"] {
        // Everything the parser allocates is taken back when the scope
        // ends. The borrow checker makes sure no node outlives it.
        let value = lake.scope(|lake| {
            let tree = Parser {
                lake,
                src: src.as_bytes(),
                at: 0,
            }
            .sum();
            eval(tree)
        });
        println!("{src} = {value}   (lake used after: {} bytes)", lake.used());
    }
}
