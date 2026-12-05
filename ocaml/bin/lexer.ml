(* SPEC section 3: the lexer. Each pattern of the spec is matched by hand at
   the current position; the first one that matches wins. *)

open Diag

type kind =
  | Ident of string
  | Keyword of string
  | Int of string        (* digits as written, including any 0x/0o/0b *)
  | Str of int list      (* decoded code points *)
  | Float
  | Punct of string
  | Eof
  | Lex_error of exn     (* the first lexing error; reported when parsing reaches it *)

(* [off, stop): the token's code points in the source *)
type token = {
  kind : kind;
  pos : pos;
  text : string; (* source text; "" for strings *)
  off : int;
  stop : int;
  first : bool; (* the first token on its line *)
}

let keywords =
  [ "function"; "takes"; "returns"; "fails"; "let"; "mutable"; "set"; "to"; "if"; "then"; "else"; "while";
    "do"; "for"; "in"; "match"; "when"; "end"; "break"; "continue"; "return"; "fail"; "true"; "false";
    "none"; "some"; "public"; "use"; "struct"; "choice"; "constant"; "inout"; "sink"; "test"; "convert";
    "truncate"; "bitcast"; "as"; "array"; "slice"; "optional"; "of"; "at"; "from" ]

(* SPEC section 3, spacing: no space between [a] and [b]. *)
let no_space a b =
  (match b with Punct ("," | ";" | ":" | ")" | ".") -> true | _ -> false)
  || (match a with Punct ("(" | ".") -> true | _ -> false)
  || (b = Punct "(" && match a with Ident _ | Keyword "array" -> true | _ -> false)

let is_lower c = c >= Char.code 'a' && c <= Char.code 'z'
let is_upper c = c >= Char.code 'A' && c <= Char.code 'Z'
let is_digit c = c >= Char.code '0' && c <= Char.code '9'
let is_hex c = is_digit c || (c >= Char.code 'a' && c <= Char.code 'f')
let is_word c = is_lower c || is_digit c || c = Char.code '_'

(* [A-Za-z0-9_]: the class every lookahead of SPEC section 3 uses. *)
let is_any_word c = is_word c || is_upper c
let ch c = Char.code c

let tokenize (src : Source.t) : token array =
  let cps = src.cps in
  let n = Array.length cps in
  let at i = if i < n then cps.(i) else -1 in
  let text i j = String.init (j - i) (fun k -> Char.chr cps.(i + k)) in
  (* Longest run of characters satisfying [p] starting at [i]; returns end. *)
  let rec run p i = if i < n && p cps.(i) then run p (i + 1) else i in

  (* float: {|(?:0|[1-9][0-9]*)\.[0-9]+(?![a-z0-9_.])|} *)
  let match_float i =
    let j =
      if at i = ch '0' then i + 1
      else if at i >= ch '1' && at i <= ch '9' then run is_digit (i + 1)
      else -1
    in
    if j < 0 || at j <> ch '.' || not (is_digit (at (j + 1))) then None
    else
      let k = run is_digit (j + 1) in
      if is_any_word (at k) || at k = ch '.' then None else Some k
  in

  (* int: alternatives in order, each followed by the two lookaheads. *)
  let match_int i =
    let lookahead_ok j =
      (not (is_any_word (at j))) && not (at j = ch '.' && at (j + 1) <> ch '.')
    in
    let prefixed p digit =
      if at i = ch '0' && at (i + 1) = ch p && digit (at (i + 2)) then
        Some (run digit (i + 2))
      else None
    in
    let candidates =
      [
        prefixed 'x' is_hex;
        prefixed 'o' (fun c -> c >= ch '0' && c <= ch '7');
        prefixed 'b' (fun c -> c = ch '0' || c = ch '1');
        (if at i = ch '0' then Some (i + 1) else None);
        (if at i >= ch '1' && at i <= ch '9' then Some (run is_digit (i + 1)) else None);
      ]
    in
    List.find_map
      (function Some j when lookahead_ok j -> Some j | _ -> None)
      candidates
  in

  (* ident: a maximal [A-Za-z0-9_] run of length 2..31 that is
     [a-z][a-z0-9]*(?:_[a-z0-9]+)* as a whole. *)
  let match_ident i =
    let j = run is_any_word i in
    let len = j - i in
    if len < 2 || len > 31 || not (is_lower (at i)) then None
    else if cps.(j - 1) = ch '_' then None
    else begin
      let ok = ref true in
      for k = i to j - 2 do
        if cps.(k) = ch '_' && cps.(k + 1) = ch '_' then ok := false
      done;
      for k = i to j - 1 do
        if is_upper cps.(k) then ok := false
      done;
      if !ok then Some j else None
    end
  in

  (* UHEX: the hex digits between {|\u{|} and the closing brace must match
     one alternative. *)
  let uhex_ok (h : string) =
    let l = String.length h in
    let c k = h.[k] in
    let in_ k s = String.contains s (c k) in
    match l with
    | 1 -> in_ 0 "012345678bcdef"
    | 2 -> (c 0 = '1') || (h = "7f") || in_ 0 "89abcdef"
    | 3 -> in_ 0 "123456789abcdef"
    | 4 -> in_ 0 "123456789abcef" || (c 0 = 'd' && in_ 1 "01234567")
    | 5 -> in_ 0 "123456789abcdef"
    | 6 -> c 0 = '1' && c 1 = '0'
    | _ -> false
  in

  (* string: returns end index and decoded value. *)
  let match_string i =
    if at i <> ch '"' then None
    else
      let rec go k acc =
        let c = at k in
        if c = ch '"' then Some (k + 1, List.rev acc)
        else if c = ch '\\' then
          let e = at (k + 1) in
          if e = ch 'n' then go (k + 2) (0x0a :: acc)
          else if e = ch 't' then go (k + 2) (0x09 :: acc)
          else if e = ch '\\' then go (k + 2) (ch '\\' :: acc)
          else if e = ch '"' then go (k + 2) (ch '"' :: acc)
          else if e = ch 'u' && at (k + 2) = ch '{' then
            let h0 = k + 3 in
            let h1 = run is_hex h0 in
            if at h1 = ch '}' && uhex_ok (text h0 h1) then
              go (h1 + 1) (int_of_string ("0x" ^ text h0 h1) :: acc)
            else None
          else None
        else if c >= 0x20 && c <= 0x7e then go (k + 1) (c :: acc)
        else None
      in
      go (i + 1) []
  in

  (* punct: {|_(?![A-Za-z0-9_])|=(?!=)|\.(?!\.)|[(),:;]|} *)
  let match_punct i =
    let c = at i in
    if c = ch '_' then if is_any_word (at (i + 1)) then None else Some (i + 1)
    else if c = ch '=' then if at (i + 1) = ch '=' then None else Some (i + 1)
    else if c = ch '.' then if at (i + 1) = ch '.' then None else Some (i + 1)
    else if c >= 0 && c < 128 && String.contains "(),:;" (Char.chr c) then Some (i + 1)
    else None
  in

  (* elseif: {|else if(?![A-Za-z0-9_])|} *)
  let match_elseif i =
    let w = "else if" in
    let rec ok k = k = 7 || (at (i + k) = Char.code w.[k] && ok (k + 1)) in
    if ok 0 && not (is_any_word (at (i + 7))) then Some (i + 7) else None
  in

  (* MESSAGES.md: which bad_string problem a failed string has. The scan
     runs from the opening quote at [i]. *)
  let string_problem i =
    let p = src.pos.(i) in
    let bad key vars = fail ("bad_string." ^ key) p vars in
    let is_any_hex c = is_hex c || (c >= ch 'A' && c <= ch 'F') in
    let rec go k =
      let c = at k in
      if c = -1 || c = 0x0a then bad "unclosed" []
      else if c = ch '"' then bad "unclosed" [] (* unreachable: the pattern would have matched *)
      else if c = ch '\\' then escape k
      else if c >= 0x80 then bad "non_ascii" [ ("c", utf8_of c); ("hex", hex c) ]
      else if c = 0x09 then bad "tab" []
      else if c < 0x20 || c = 0x7f then bad "control" [ ("U", code_point c); ("hex", hex c) ]
      else go (k + 1)
    and escape k =
      let e = at (k + 1) in
      if e = -1 || e = 0x0a then bad "unclosed" []
      else if List.mem e [ ch 'n'; ch 't'; ch '\\'; ch '"' ] then go (k + 2)
      else if e <> ch 'u' then
        if e >= 0x20 && e <= 0x7e then bad "unknown_escape" [ ("c", utf8_of e) ]
        else go (k + 1) (* the character after the \ hits its own entry *)
      else if at (k + 2) <> ch '{' then bad "escape_no_brace" []
      else
        let h0 = k + 3 in
        let h1 = run is_any_hex h0 in
        if h1 = h0 || at h1 <> ch '}' then bad "escape_no_digits" []
        else begin
          let digits = text h0 h1 in
          let lower = String.lowercase_ascii digits in
          let stripped =
            let rec strip j = if j < String.length lower - 1 && lower.[j] = '0' then strip (j + 1) else j in
            let j = strip 0 in
            String.sub lower j (String.length lower - j)
          in
          let v = if String.length stripped > 6 then max_int else int_of_string ("0x" ^ stripped) in
          let hv = [ ("hex", stripped) ] in
          if digits <> lower then bad "escape_uppercase" [ ("digits", digits); ("lower", lower) ]
          else if digits.[0] = '0' && digits <> "0" then bad "escape_leading_zero" (("digits", digits) :: hv)
          else if v = 0x22 then bad "escape_quote" []
          else if v = 0x5c then bad "escape_backslash" []
          else if v >= 0x20 && v <= 0x7e then bad "escape_printable" (("c", String.make 1 (Char.chr v)) :: hv)
          else if v = 0x09 then bad "escape_tab" []
          else if v = 0x0a then bad "escape_newline" []
          else if v >= 0xd800 && v <= 0xdfff then bad "escape_surrogate" hv
          else if v > 0x10ffff then bad "escape_too_big" hv
          else go (h1 + 1)
        end
    in
    go (i + 1)
  in

  let starts s r = String.starts_with ~prefix:s r in
  let number_problem i =
    let p = src.pos.(i) in
    let r = text i (run (fun c -> is_word c || is_upper c || c = ch '.') i) in
    let lower = String.lowercase_ascii r in
    let bad key vars = fail ("bad_number." ^ key) p (("run", r) :: vars) in
    if String.length r >= 2 && r.[0] = '0' && is_digit (Char.code r.[1]) then begin
      let j = ref 0 in
      while !j < String.length r && r.[!j] = '0' do incr j done;
      let stripped = String.sub r !j (String.length r - !j) in
      bad "leading_zero" [ ("stripped", if stripped = "" then "0" else stripped) ]
    end
    else if starts "0X" r || starts "0O" r || starts "0B" r then bad "uppercase_prefix" [ ("lower", lower) ]
    else if starts "0x" r && String.length lower > 2
            && String.for_all (fun c -> is_hex (Char.code c)) (String.sub lower 2 (String.length lower - 2))
    then bad "uppercase_hex" [ ("lower", lower) ]
    else if starts "0x" r then bad "hex" []
    else if starts "0o" r then bad "octal" []
    else if starts "0b" r then bad "binary" []
    else if String.contains r '.' then bad "decimal_point" [ ("before", String.sub r 0 (String.index r '.')) ]
    else bad "letters" []
  in

  let identifier_problem i =
    let p = src.pos.(i) in
    let r = text i (run (fun c -> is_word c || is_upper c) i) in
    let len = String.length r in
    let bad key vars = fail ("bad_identifier." ^ key) p (("run", r) :: vars) in
    let trimmed =
      let a = ref 0 and b = ref len in
      while !a < len && r.[!a] = '_' do incr a done;
      while !b > !a && r.[!b - 1] = '_' do decr b done;
      String.sub r !a (!b - !a)
    in
    let collapsed =
      let buf = Buffer.create len in
      String.iteri
        (fun k c -> if not (c = '_' && k > 0 && trimmed.[k - 1] = '_') then Buffer.add_char buf c)
        trimmed;
      Buffer.contents buf
    in
    let has_sub sub =
      let ls = String.length sub in
      let rec at_ k = k + ls <= len && (String.sub r k ls = sub || at_ (k + 1)) in
      at_ 0
    in
    if String.exists (fun c -> is_upper (Char.code c)) r then
      bad "uppercase" [ ("lower", String.lowercase_ascii r) ]
    else if r.[0] = '_' && String.exists (fun c -> c <> '_') r then bad "leading_underscore" [ ("trimmed", trimmed) ]
    else if r.[0] = '_' then bad "underscores" []
    else if len = 1 then bad "too_short" []
    else if len > 31 then bad "too_long" [ ("len", string_of_int len) ]
    else if has_sub "__" then bad "double_underscore" [ ("collapsed", collapsed) ]
    else bad "trailing_underscore" [ ("trimmed", trimmed) ]
  in

  let no_match i =
    let c = cps.(i) in
    let p = src.pos.(i) in
    if c = 0x09 then fail "bad_whitespace.tab" p []
    else if c = 0x0d then fail "bad_whitespace.carriage_return" p []
    else if c >= 0x80 then
      fail "illegal_character.non_ascii" p [ ("U", code_point c); ("hex", hex c) ]
    else if (c < 0x20 || c > 0x7e) && c <> 0x0a then
      fail "illegal_character.control" p [ ("U", code_point c) ]
    else if c = ch '=' && at (i + 1) = ch '=' then fail "ascii_operator.equal_equal" p []
    else if c = ch '[' || c = ch ']' then fail "ascii_operator.bracket" p [ ("ch", String.make 1 (Char.chr c)) ]
    else if c = ch '{' || c = ch '}' then fail "ascii_operator.brace" p [ ("ch", String.make 1 (Char.chr c)) ]
    else if c = ch '?' then fail "ascii_operator.question" p []
    else if c = ch '.' && at (i + 1) = ch '.' then fail "ascii_operator.dot_dot" p []
    else if String.contains "+-*/%!&|^~<>@#$'`\\" (Char.chr c) then
      let key =
        match Char.chr c with
        | '+' -> "plus" | '-' -> "minus" | '*' -> "star" | '/' -> "slash" | '%' -> "percent"
        | '<' -> "less" | '>' -> "greater" | '!' -> "bang" | '&' -> "ampersand" | '|' -> "bar"
        | '^' | '~' -> "bits" | '\'' -> "quote" | '#' -> "hash" | _ -> "other"
      in
      fail ("ascii_operator." ^ key) p [ ("ch", String.make 1 (Char.chr c)) ]
    else if is_digit c then number_problem i
    else if is_lower c || is_upper c || c = ch '_' then identifier_problem i
    else if c = ch '"' then string_problem i
    else fail "illegal_character.control" p [ ("U", code_point c) ]
  in

  let toks = ref [] in
  (* the last token: its kind, line, and the column just after it *)
  let prev = ref None in
  let found_of kind i j = match kind with Str _ -> "a string" | _ -> "`" ^ text i j ^ "`" in
  let spacing kind i j =
    let p = src.pos.(i) in
    match !prev with
    | Some (pk, line, stop) when line = p.line ->
      let gap = p.col - stop in
      if no_space pk kind then (if gap <> 0 then fail "bad_layout.no_space" p [ ("found", found_of kind i j) ])
      else if gap <> 1 then fail "bad_layout.one_space" p [ ("found", found_of kind i j) ]
    | _ -> ()
  in
  let emit kind i j =
    spacing kind i j;
    let p = src.pos.(i) in
    let first = match !prev with Some (_, line, _) -> line <> p.line | None -> true in
    toks := { kind; pos = p; text = (match kind with Str _ -> "" | _ -> text i j); off = i; stop = j; first } :: !toks;
    prev := Some (kind, p.line, p.col + (j - i))
  in
  let rec loop i =
    if i >= n then ()
    else
      let c = cps.(i) in
      if c = 0x20 || c = 0x0a then loop (i + 1)
      else if c = ch '/' && at (i + 1) = ch '/' then begin
        let p = src.pos.(i) in
        (match !prev with
         | Some (_, line, stop) when line = p.line && p.col - stop <> 1 ->
           fail "bad_layout.one_space" p [ ("found", "`//`") ]
         | _ -> ());
        loop (run (fun c -> c >= 0x20 && c <= 0x7e) (i + 2))
      end
      else
        match match_float i with
        | Some j -> emit Float i j; loop j
        | None -> (
          match match_int i with
          | Some j -> emit (Int (text i j)) i j; loop j
          | None -> (
            match match_elseif i with
            | Some j -> emit (Keyword "else if") i j; loop j
            | None -> (
            match match_ident i with
            | Some j ->
              let s = text i j in
              emit (if List.mem s keywords then Keyword s else Ident s) i j;
              loop j
            | None -> (
              match match_string i with
              | Some (j, value) ->
                (let arr = Array.of_list value in
                 match Nfc.first_change arr with
                 | Some k -> fail "bad_string.not_nfc" src.pos.(i) [ ("U", code_point arr.(k)) ]
                 | None -> ());
                emit (Str value) i j;
                loop j
              | None -> (
                match match_punct i with
                | Some j -> emit (Punct (text i j)) i j; loop j
                | None -> no_match i)))))
  in
  let last =
    match loop 0 with
    | () -> { kind = Eof; pos = src.end_pos; text = ""; off = n; stop = n; first = true }
    | exception (Diag.Error (_, _, p, _, _) as e) -> { kind = Lex_error e; pos = p; text = ""; off = n; stop = n; first = true }
  in
  Array.of_list (List.rev (last :: !toks))
