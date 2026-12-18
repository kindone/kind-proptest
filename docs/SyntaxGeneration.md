# Generating syntactically-valid inputs

Sometimes the input domain isn't a number or a string — it's *a program*: an
arithmetic expression, a SQL query, a config snippet, anything with nested
syntax. You want to feed a parser, interpreter, or pretty-printer thousands of
inputs that are **structurally valid**, and shrink any failure to the smallest
expression that still triggers it.

You don't need a grammar engine for this. `kind-proptest` already has the pieces:
a recursive type *is* a grammar, `#[derive(Arbitrary)]` (or `gen::recursive`)
generates it with bounded size, and `.map` through a renderer turns it into
syntax. Integrated shrinking then works on the structure for free.

&nbsp;

## A recursive type is a grammar

A context-free grammar is a set of rules, each a choice between alternatives
built from terminals, sequences, repetitions, and references to other rules.
That is exactly a Rust `enum`:

| Grammar construct | Rust / `kind-proptest` |
|---|---|
| alternative `A \| B` | enum variants (or `gen::one_of`) |
| sequence `A B` | a struct / tuple variant (or `gen::zip`) |
| repetition `A*` | `Vec<A>` (or `gen::vec_of`) |
| rule reference / recursion | a variant that mentions the type (`Box<Self>`) |
| terminal | a leaf generator (`gen::int_range`, `gen::string_regex`, …) |

So the generator is your AST generator, and the *renderer* — the function that
prints an AST back to source text — is the only thing you write. You almost
always have one already.

&nbsp;

## Worked example: arithmetic expressions

The smallest honestly-recursive grammar: a number, an addition, or a
multiplication.

```rust
use kind_proptest::prelude::*;

#[derive(Debug, Clone, Arbitrary)]
enum Expr {
    Num(u8),                      // base case — no recursion
    Add(Box<Expr>, Box<Expr>),    // recursive
    Mul(Box<Expr>, Box<Expr>),    // recursive
}

// the renderer you (probably) already have; parentheses pin associativity so
// the printed form is unambiguous
fn render(e: &Expr) -> String {
    match e {
        Expr::Num(n) => n.to_string(),
        Expr::Add(a, b) => format!("({} + {})", render(a), render(b)),
        Expr::Mul(a, b) => format!("({} * {})", render(a), render(b)),
    }
}
```

`Expr::arbitrary()` generates bounded expression trees (the recursion budget
keeps them finite — see below). Map through `render` and you have a generator of
valid expression *strings*:

```rust
#[test]
fn parser_accepts_everything_the_grammar_produces() {
    for_all(Expr::arbitrary().map(|e| render(e)), |s| parse_expr(s).is_ok());
}
```

A stronger, very common property is a **round-trip**: parsing the rendered
string and rendering it again should reproduce the text.

```rust
#[test]
fn render_parse_round_trips() {
    for_all(Expr::arbitrary().map(|e| render(e)), |s| {
        render(&parse_expr(s).expect("should parse")) == *s
    });
}
```

Because shrinking works on the `Expr` tree, a failure collapses toward the
simplest offending expression — `Add`/`Mul` nodes shrink back into their
children and `Num` toward `0` — so the counterexample you read is minimal and
structural, not a random blob of text.

&nbsp;

## Building the generator by hand

`#[derive(Arbitrary)]` is the easy path, but you can build the same thing
explicitly when you want to bias alternatives, generate strings directly without
an AST type, or shape the grammar at runtime. Use `gen::recursive` — `base` is a
list of weighted non-recursive generators (at least one), `rec` a list of
weighted recursive ones that refer back through `gen::lazy`:

```rust
use kind_proptest::prelude::*;

fn expr() -> BoxGen<String> {
    gen::recursive(
        // base cases
        vec![(1, gen::int_range(0u8, 99).map(|n| n.to_string()))],
        // recursive cases — the self-reference must go through gen::lazy
        vec![
            (1, gen::zip(gen::lazy(expr), gen::lazy(expr)).map(|(a, b)| format!("({a} + {b})"))),
            (1, gen::zip(gen::lazy(expr), gen::lazy(expr)).map(|(a, b)| format!("({a} * {b})"))),
        ],
    )
}
```

The weights (`1`, `1`, …) bias how often each alternative is chosen, and
`gen::lazy` defers construction so the recursion doesn't build forever at
call time.

&nbsp;

## Terminals compose with `string_regex`

Leaf tokens — identifiers, numbers, quoted strings — are just more generators,
and the [`regex` feature](Generators.md#regex-strings-regex-feature) is the
natural fit:

```rust
let ident  = gen::string_regex(r"[a-z][a-z0-9_]{0,7}");
let number = gen::string_regex(r"[1-9][0-9]{0,3}");
```

This gives you two-tier generation: `string_regex` at the lexical level, your
recursive type (or `gen::recursive`) at the structural level — the same split a
real lexer/parser uses.

&nbsp;

## A small SQL example

"Simple SQL" is the same pattern with a wider renderer. A minimal
`SELECT cols FROM table`, using regex terminals and `#[proptest(gen = …)]` to
supply them:

```rust
use kind_proptest::prelude::*;

fn name() -> BoxGen<String> { gen::string_regex(r"[a-z][a-z0-9_]{0,7}") }

#[derive(Debug, Clone, Arbitrary)]
struct Select {
    #[proptest(gen = gen::vec_of(name(), 1, 4))]
    columns: Vec<String>,
    #[proptest(gen = name())]
    table: String,
}

fn render(q: &Select) -> String {
    format!("SELECT {} FROM {}", q.columns.join(", "), q.table)
}

#[test]
fn select_parses() {
    for_all(Select::arbitrary().map(|q| render(q)), |sql| parse_sql(sql).is_ok());
}
```

Notice where the complexity lives: keywords, commas, and spacing are all in
`render`, the function you control — not in some grammar-layout convention you'd
have to learn. Grow the AST (add `WHERE`, `JOIN`, nested sub-selects as a
recursive variant) and the same approach scales.

> **Context-sensitivity is the boundary.** A `WHERE` clause that must reference a
> column you actually declared, balanced scopes, type agreement — these are
> beyond a context-free grammar. Thread already-generated context forward with
> [`gen::chain` / `flat_map`](Combinators.md#dependent-and-recursive-generators)
> when you need it, and keep it to the cases that genuinely matter.

&nbsp;

## Keeping generation bounded

Recursive generation is bounded by a **node budget**, not a depth limit: a
single value may contain up to `gen::RECURSION_SIZE_BUDGET` (= 32) recursive
nodes, shared across all branches, so even branch-heavy trees like
`Node(Box<Self>, Box<Self>)` stay finite. Each recursive choice spends one node;
when the budget runs low, generation steers into the base cases. Shrinking always
collapses toward those base cases first.

The one rule: there must be at least one reachable **base case** with non-zero
weight. `#[derive(Arbitrary)]` checks this for you; `gen::recursive` panics if
`base` is empty or all its weights are zero, because no finite value would
exist.

&nbsp;

## Related topics

- [`Arbitrary`](Arbitrary.md) — deriving generators, recursive enums, field attributes.
- [Combinators](Combinators.md) — `gen::recursive`, `gen::lazy`, `gen::chain`, and more.
- [Generators](Generators.md) — built-in leaf generators, including `gen::string_regex`.
- [Shrinking](Shrinking.md) — how structural shrinking produces minimal counterexamples.
