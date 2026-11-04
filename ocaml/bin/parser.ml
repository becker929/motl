(* SPEC section 4: recursive-descent parser over the token list. Every
   place where parsing can fail reports its own MESSAGES.md entry. *)

open Diag
open Lexer
open Ast

(* ${found} of MESSAGES.md section 3. *)
let found t =
  match t.kind with
  | Str _ -> "a string"
  | Eof -> "the end of the file"
  | _ -> ticked t.text

let is_keyword t = match t.kind with Keyword _ -> true | _ -> false

(* SPEC section 3: integer value, or literal_overflow. *)
let int_value (text : string) (p : pos) : int64 =
  let base, digits =
    if String.length text > 2 && text.[0] = '0' then
      match text.[1] with
      | 'x' -> (16, String.sub text 2 (String.length text - 2))
      | 'o' -> (8, String.sub text 2 (String.length text - 2))
      | 'b' -> (2, String.sub text 2 (String.length text - 2))
      | _ -> (10, text)
    else (10, text)
  in
  let b = Int64.of_int base in
  String.fold_left
    (fun v c ->
      let d =
        Int64.of_int
          (if c >= 'a' then Char.code c - Char.code 'a' + 10 else Char.code c - Char.code '0')
      in
      if Int64.compare v (Int64.div (Int64.sub Int64.max_int d) b) > 0 then
        fail "literal_overflow" p [ ("text", text) ]
      else Int64.add (Int64.mul v b) d)
    0L digits

(* MESSAGES.md: words other languages use, and the entry each one gets. *)
let foreign_functions = [ "def"; "func"; "function"; "fun"; "proc"; "sub"; "int"; "void" ]

(* Each word's entry, and whether it applies whatever token comes next. *)
let foreign_statements =
  List.concat_map
    (fun (names, key, always) -> List.map (fun n -> (n, (key, always))) names)
    [ ([ "for"; "loop"; "do"; "until"; "repeat"; "foreach" ], "foreign_loop", true);
      ([ "switch"; "match"; "case"; "select" ], "foreign_switch", true);
      ([ "const"; "final"; "static"; "val" ], "foreign_const", false);
      ([ "int"; "long"; "short"; "float"; "double"; "string"; "char"; "auto"; "mut"; "integer";
         "number"; "boolean" ], "foreign_type", false);
      ([ "elif"; "elsif"; "elseif" ], "foreign_elif", true) ]

let builtin_names =
  [ "add"; "sub"; "mul"; "neg"; "div_trunc"; "div_floor"; "rem"; "mod"; "wrap_add"; "wrap_sub";
    "wrap_mul"; "eq"; "ne"; "lt"; "le"; "gt"; "ge"; "and"; "or"; "not"; "print"; "print_i64";
    "print_bool"; "exit" ]

let parse (tokens : token list) : func list =
  let toks = ref tokens in
  let peek () = List.hd !toks in
  let peek2 () = match !toks with _ :: t :: _ -> t | _ -> List.hd !toks in
  let advance () = match !toks with [ _ ] | [] -> () | _ :: rest -> toks := rest in
  let is_punct s t = t.kind = Punct s in
  let is_kw s t = t.kind = Keyword s in
  (* A syntax error at the current token, with extra template values. *)
  let error ?(vars = []) key =
    let t = peek () in
    fail ~keyword:(is_keyword t) ("syntax." ^ key) t.pos (("found", found t) :: vars)
  in
  let expect_punct ?vars s key = if is_punct s (peek ()) then advance () else error ?vars key in
  (* An identifier, or the error [key]. *)
  let ident ?vars key =
    let t = peek () in
    match t.kind with Ident s -> advance (); (s, t.pos) | _ -> error ?vars key
  in

  (* A value. [arg] names the call when the value is an argument. *)
  let rec expr ?arg ?(after_return = false) () =
    let t = peek () in
    match t.kind with
    | Int s -> advance (); Int (int_value s t.pos, t.pos)
    | Str v -> advance (); Str (v, t.pos)
    | Keyword "true" -> advance (); Bool (true, t.pos)
    | Keyword "false" -> advance (); Bool (false, t.pos)
    | Ident s ->
      advance ();
      if is_punct "(" (peek ()) then Call (call_rest s t.pos) else Var (s, t.pos)
    | Float -> error "value_float"
    | Punct "(" -> error "value_paren"
    | _ -> (
      match arg with
      | Some name -> error ~vars:[ ("name", name) ] "argument"
      | None -> error (if after_return then "return" else "value"))
  (* After a call's name: {|"(" [ expr { "," expr } ] ")"|} *)
  and call_rest callee cpos =
    advance ();
    let vars = [ ("name", callee) ] in
    let args =
      if is_punct ")" (peek ()) then []
      else
        let rec more acc =
          let acc = expr ~arg:callee () :: acc in
          if is_punct "," (peek ()) then (advance (); more acc)
          else if is_punct ")" (peek ()) then List.rev acc
          else error ~vars "call_after"
        in
        more []
    in
    advance ();
    { callee; cpos; args }
  in

  let semicolon () = expect_punct ";" "semicolon" in

  (* The statements of a block whose { (on line [open_line]) was consumed. *)
  let rec block open_line =
    let vars = [ ("line", string_of_int open_line) ] in
    let rec stmts acc =
      let t = peek () in
      match t.kind with
      | Punct "}" -> advance (); { stmts = List.rev acc; close = t.pos }
      | Eof -> error ~vars "block_eof"
      | Keyword "fn" -> error ~vars "block_fn"
      | _ -> stmts (statement () :: acc)
    in
    stmts []
  (* A block after if/while/else, starting at its {. *)
  and braced key vars =
    let t = peek () in
    if is_punct "{" t then (advance (); block t.pos.line) else error ~vars key
  and statement () =
    let t = peek () in
    match t.kind with
    | Keyword ("let" | "var" as kw) ->
      advance ();
      let name, npos = ident ~vars:[ ("kw", kw) ] "decl_name" in
      let v = [ ("kw", kw); ("name", name) ] in
      expect_punct ~vars:v ":" "decl_colon";
      let ty, tpos = ident "type" in
      expect_punct ~vars:(("type", ty) :: v) "=" "decl_equals";
      let init = expr () in
      semicolon ();
      Decl { mutable_ = kw = "var"; dpos = t.pos; name; npos; ty; tpos; init }
    | Keyword "if" -> If (if_stmt ())
    | Keyword "while" ->
      advance ();
      let cond = expr () in
      let body = braced "cond_block" [ ("kw", "while") ] in
      While (t.pos, cond, body)
    | Keyword "return" ->
      advance ();
      if is_punct ";" (peek ()) then (advance (); Return (t.pos, None))
      else
        let e = expr ~after_return:true () in
        semicolon ();
        Return (t.pos, Some e)
    | Punct "_" ->
      advance ();
      expect_punct "=" "discard_equals";
      let e = expr () in
      semicolon ();
      Discard (t.pos, e)
    | Ident name -> (
      let next = peek2 () in
      let vars = [ ("name", name) ] in
      (* foreign_* errors are at the foreign word itself, the current token *)
      let foreign = List.assoc_opt name foreign_statements in
      match foreign with
      | Some (key, true) -> error ~vars key
      | _ ->
        if is_punct "=" next then begin
          advance ();
          advance ();
          let e = expr () in
          semicolon ();
          Assign (name, t.pos, e)
        end
        else if is_punct "(" next then begin
          advance ();
          let c = call_rest name t.pos in
          semicolon ();
          Call_stmt c
        end
        else
          match foreign with
          | Some (key, false) -> error ~vars key
          | _ ->
            advance ();
            error ~vars (if List.mem name builtin_names then "after_builtin" else "after_name"))
    | _ -> error "statement"
  and if_stmt () =
    let ipos = (peek ()).pos in
    advance ();
    let cond = expr () in
    let then_ = braced "cond_block" [ ("kw", "if") ] in
    let else_ =
      if is_kw "else" (peek ()) then begin
        advance ();
        if is_kw "if" (peek ()) then Some (Else_if (if_stmt ()))
        else Some (Else_block (braced "else" []))
      end
      else None
    in
    { ipos; cond; then_; else_ }
  in

  let func () =
    (match (peek ()).kind with
     | Keyword "fn" -> ()
     | Ident name when List.mem name foreign_functions -> error ~vars:[ ("name", name) ] "program_foreign"
     | _ -> error "program");
    advance ();
    let fname, fpos = ident "fn_name" in
    let fv = [ ("name", fname) ] in
    expect_punct ~vars:fv "(" "fn_paren";
    let param key =
      let pname, ppos = ident key in
      let pv = [ ("name", pname) ] in
      expect_punct ~vars:pv ":" "param_colon";
      let pty, ptpos = ident "type" in
      if not (is_punct "," (peek ()) || is_punct ")" (peek ())) then error ~vars:pv "param_after";
      { pname; ppos; pty; ptpos }
    in
    let params =
      if is_punct ")" (peek ()) then []
      else
        let rec more acc key =
          let acc = param key :: acc in
          if is_punct "," (peek ()) then (advance (); more acc "param_next") else List.rev acc
        in
        more [] "param_first"
    in
    advance ();
    let ret, body_key =
      if is_punct ":" (peek ()) then (advance (); (Some (ident "type"), "fn_body_after_type"))
      else (None, "fn_body")
    in
    let t = peek () in
    if not (is_punct "{" t) then error ~vars:fv body_key;
    advance ();
    let body = block t.pos.line in
    { fname; fpos; params; ret; body }
  in
  let rec program acc = if (peek ()).kind = Eof then List.rev acc else program (func () :: acc) in
  program []
