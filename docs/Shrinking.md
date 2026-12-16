# Simplifying Failed Inputs (Shrinking)

## Overview

When a property fails, the first failing input is usually large and noisy — a
long vector, a big number, a random string. *Shrinking* automatically reduces it
to a much smaller input that still fails, so the counterexample points straight
at the cause.

```text
original:  [94, 3, 220, 17, 41, 8, 255, 2]      // first failing vector
shrunk:    [10]                                  // minimal still-failing vector
```

Every generator carries, alongside each value, a lazy *shrink tree*: the ways
that value can be made simpler. The runner walks this tree when a failure
occurs; you do not write any shrinking code.

## How shrinking works

The runner shrinks greedily, simplest-first:

1. Start from the failing value.
2. Look at its shrink candidates, ordered simplest-first.
3. Move to the **first candidate that still fails** and repeat from there.
4. Stop when no candidate fails — that value is the reported minimum.

Two details keep this fast and honest:

- **No value is tried twice.** A shrink tree can reach the same value by several
  paths; the runner remembers what it has tried (by the value's `Debug` text) and
  skips repeats.
- **There is a step budget.** `max_shrink_steps` (default `DEFAULT_MAX_SHRINK_STEPS`
  = 100_000) caps the number of candidates tried. Because candidates are ordered
  simplest-first, hitting the budget only skips the least valuable, near-original
  refinements. When that happens the failure's `shrink_stopped_at_budget` flag is
  set and the report notes it.

## Shrinkability by type

| Type | Shrinks toward |
|------|----------------|
| integers | `0` (or the nearest in-range bound) |
| floats | `0`, by repeatedly halving the magnitude |
| `bool` | `false` |
| `char` / `String` | fewer, simpler characters (down to the minimum length) |
| `Vec`, sets, maps | fewer elements, then simpler elements |
| `Option` | `None`, then a simpler `Some` payload |
| tuples | each component independently, left to right |
| derived structs | field by field |
| derived enums | collapse toward a base (non-recursive) variant |

## The `Debug`-identity caveat

Tried values are identified by their `Debug` output. A type whose `Debug` hides
fields that actually vary could have a distinct candidate treated as a repeat and
skipped. The result is only *less minimal* — never wrong. Give types a faithful
`Debug` (the derived one is fine) for the tightest counterexamples. See
[Printing](Printing.md).

## When shrinking helps most

- Collection and string bugs, where the minimal failing shape (one element, one
  character) is far smaller than a random draw.
- Numeric boundaries: a `< 100` bug shrinks to exactly `100`.
- Composite inputs, where shrinking isolates which field or component matters.

## Explicit cases are not shrunk

Values given to [`example` / `matrix!`](PropertyAPI.md#example-based-runners) are
reported verbatim, with `shrink_steps == 0` — you already chose the minimal case,
so there is nothing to simplify.

## Related topics

- [Property API Reference](PropertyAPI.md) — `max_shrink_steps`, `PropertyFailure`.
- [Generators](Generators.md) and [Combinators](Combinators.md) — where shrink
  trees come from.
