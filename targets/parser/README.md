# Parser: an expression evaluator

Read `input.txt`. Each line is one arithmetic expression. Print one line per input line:

- `= VALUE` with the value in decimal, or
- `error at column C: MESSAGE`, where C counts characters from 1.

Expected output: `fixtures/output.expected`.

## The language of the expressions

- **Numbers:** decimal digits, with no sign. Every value fits in `i64`.
- **Operators:** `+ - * / %`. `*`, `/` and `%` bind tighter than `+` and `-`, and all of them are left-associative.
- **`/` and `%`:** `/` rounds toward zero, and `%` takes the sign of the dividend. That is MotL's `divide_truncate` and `remainder`.
- **Unary minus:** a `-` where a number is expected negates what follows. It binds tighter than every other operator, so `-2 * 3` is `(-2) * 3`, and `- - 3` is `3`.
- **Parentheses:** they group, as usual.
- **Spaces:** they may appear anywhere and mean nothing.

## Errors

Scan left to right, alternating between expecting a number and expecting an operator. Report the first problem:

| Situation | Column | Message |
|---|---|---|
| the line is empty or only spaces | 1 | `empty expression` |
| a number was expected and the line ended | line length + 1 | `expected a number` |
| a number was expected and `+ * / % )` came | that character | `expected a number` |
| an operator was expected and a digit or `(` came | that character | `expected an operator` |
| `)` with no `(` open | that `)` | `unexpected )` |
| the line ended with `(` still open | the innermost open `(` | `unclosed parenthesis` |
| any character other than digits, operators, parentheses and spaces | that character | `unexpected character` |
| a well-formed expression divides or takes the remainder by zero | that `/` or `%` | `division by zero` |

Division by zero is found while evaluating. If several divisions by zero would happen, report the one evaluated first, in the order a postfix (shunting-yard) evaluation would apply the operators.

## The MotL part

MotL has no recursion, so this is the classic case for an explicit stack. Keep the operators and values in fixed arrays with counters, as in the shunting-yard algorithm. The design doc asks for a recursive-descent parser once recursion arrives; this program records where its absence hurts.
