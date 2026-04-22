"import" @keyword

[
  "if"
  "else"
  "foreach"
] @keyword

[
  "="
  "+="
  "-="
  "!"
  "+"
  "-"
  "<"
  "<="
  ">"
  ">="
  "=="
  "!="
  "&&"
  "||"
] @operator

(identifier) @variable

(call_expression
  function: (identifier) @function)

(scope_access
  field: (identifier) @property)

(string) @string
(escape_sequence) @string.escape
(integer) @number
(hex) @number
(boolean) @boolean

[ "{" "}" "[" "]" "(" ")" ] @punctuation.bracket

[
  "."
  ","
] @punctuation.delimiter

(expansion [ "$" "${" "}" ] @punctuation.special)

(comment) @comment
