# Generating real-world inputs

Realistic inputs usually have *internal constraints*: a calendar date's day
depends on its month and year, a decimal's digit count depends on its declared
precision, a legal chess move depends on the current board. You can't generate
the parts independently and hope they line up — a uniform `(month, day)` pair
produces February 30th most of the time.

The tool for this is **dependent generation**: generate one part, then generate
the next *from* it. `kind-proptest` has a small family of combinators for it,
and — because they are built on the same shrinking machinery as everything else
— the dependent parts **re-derive correctly as earlier parts shrink**, so a
shrunk counterexample is still a valid value.

| You need… | Combinator | Yields |
|---|---|---|
| a value, then a second that depends on it | [`chain`](Combinators.md#dependent-and-recursive-generators) / `derive` / `.flat_map` | `(T, U)` / `U` |
| a *sequence* where each step depends on the last | [`aggregate`](Combinators.md#dependent-and-recursive-generators) / `accumulate` | `Vec<T>` / last `T` |

&nbsp;

## A valid calendar date

The day's upper bound depends on the month, and February depends on the year.
Generate `(year, month)` first, then a day whose range is computed from them —
that is exactly `chain`:

```rust
use kind_proptest::prelude::*;

#[derive(Debug, Clone)]
struct Date { year: i32, month: u32, day: u32 }

fn is_leap(y: i32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 => if is_leap(y) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn date() -> BoxGen<Date> {
    let year_month = tuple((int_range(1i32, 9999), int_range(1u32, 12)));
    // chain yields ((year, month), day); the day's range depends on the pair
    chain(year_month, |&(y, m)| int_range(1u32, days_in_month(y, m)))
        .map(|&((year, month), day)| Date { year, month, day })
}

#[test]
fn every_generated_date_is_valid() {
    for_all(date(), |d| (1..=days_in_month(d.year, d.month)).contains(&d.day));
}
```

Because the day generator is rebuilt from the `(year, month)` it was given,
shrinking stays valid end to end: as the month shrinks from, say, December
toward February, the day re-derives inside the *new* month's range — you never
see February 30th, not even in an intermediate shrink step.

&nbsp;

## A fixed-point decimal

A decimal's *shape* — how many integer and fractional digits it has — is itself
random, and the digits depend on that shape. When the dependency decides the
structure of what comes next, reach for `.flat_map`:

```rust
use kind_proptest::prelude::*;

fn decimal(max_int_len: u32, max_scale: u32) -> BoxGen<String> {
    // first pick the shape: integer-part length (>= 1) and scale (fraction digits)
    let shape = tuple((int_range(1u32, max_int_len), int_range(0u32, max_scale)));

    shape.flat_map(|&(int_len, scale)| {
        let sign  = element_of(vec![String::new(), "-".to_string()]);
        let first = char_range('1', '9').map(|c| c.to_string());        // no leading zero
        let rest  = string_of(char_range('0', '9'), (int_len - 1) as usize, (int_len - 1) as usize);
        let frac  = string_of(char_range('0', '9'), scale as usize, scale as usize);

        tuple((sign, first, rest, frac)).map(move |(sign, first, rest, frac)| {
            let mut out = format!("{sign}{first}{rest}");
            if scale > 0 {
                out.push('.');
                out.push_str(frac);
            }
            out
        })
    })
}

#[test]
fn decimals_round_trip_through_a_parser() {
    for_all(decimal(6, 4), |s| s.parse::<MyDecimal>().is_ok());
}
```

`flat_map` shrinks the shape `(int_len, scale)` first and regenerates the digits
for each candidate, so a failure collapses toward the smallest well-formed
decimal that still reproduces it.

&nbsp;

## A sequence with state: chess moves

The hardest case is a *sequence* where each element is only valid given the
accumulated state — a game of chess, a protocol session, a sequence of edits.
`aggregate` builds exactly this: start from a seed, then feed the previous value
into a step generator, collecting the whole chain.

This sketch keeps the chess types abstract (bring your own `ChessBoard` /
`ChessMove`); the shape is what matters:

```rust
use kind_proptest::prelude::*;

// a game is the history of (resulting board, move taken)
fn game(max_moves: usize) -> BoxGen<Vec<(ChessBoard, ChessMove)>> {
    let start = just((ChessBoard::initial(), ChessMove::null()));

    aggregate(
        start,
        |(board, _last)| {
            // only legal moves from the current board are offered
            let legal = board.legal_moves();          // Vec<ChessMove>, assumed non-empty
            let board = board.clone();
            element_of(legal).map(move |mv| (board.apply(mv), mv.clone()))
        },
        1,
        max_moves,
    )
}

#[test]
fn the_engine_accepts_any_legal_game() {
    for_all(game(40), |history| history.iter().all(|(b, _)| b.is_valid()));
}
```

`aggregate` shrinks by **dropping moves from the back** (keeping a valid prefix)
and then shrinking the final move, so a failure reduces to the *shortest*
sequence of legal moves that still triggers it — ideal for debugging a
state-machine bug. Use `accumulate` instead when you only care about the final
state rather than the whole history.

> **One caveat:** `element_of` panics on an empty list, so a position with no
> legal moves (checkmate/stalemate) needs handling — cap the game length, or
> have the step generator emit a terminal "no move" value when `legal_moves()`
> is empty.

&nbsp;

## Related topics

- [Combinators](Combinators.md) — `chain`, `derive`, `aggregate`, `accumulate`, and `.flat_map` in full.
- [Generating syntactically-valid inputs](SyntaxGeneration.md) — the recursive sibling of this pattern.
- [Generators](Generators.md) — the leaf generators these compose.
- [Shrinking](Shrinking.md) — why dependent values still shrink to valid counterexamples.
