(* SPEC section 4: recursive-descent parser over the token array. Every
   place where parsing can fail reports its own MESSAGES.md entry. A
   lexing error is a token of its own, reported when the parser reaches it,
   so the error with the smallest position wins (SPEC section 11.1). *)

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

(* SPEC section 3: an integer literal's value as the bits of a u64, or None
   if it is greater than the largest u64. *)
let int_value (text : string) : int64 option =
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
    (fun acc c ->
      match acc with
      | None -> None
      | Some v ->
        let d =
          Int64.of_int (if c >= 'a' then Char.code c - Char.code 'a' + 10 else Char.code c - Char.code '0')
        in
        (* v * b + d <= 2^64 - 1 *)
        if Int64.unsigned_compare v (Int64.unsigned_div (Int64.sub (-1L) d) b) > 0 then None
        else Some (Int64.add (Int64.mul v b) d))
    (Some 0L) digits

(* MESSAGES.md: words other languages use, and the entry each one gets. *)
let foreign_functions = [ "def"; "func"; "fun"; "proc"; "sub"; "int"; "void" ]

(* MotL's keywords before they became whole words, and what they are now. *)
let old_keywords = [ ("fn", "function"); ("pub", "public"); ("const", "constant"); ("enum", "choice"); ("var", "mutable") ]

(* Each word's entry, and whether it applies whatever token comes next. *)
let foreign_statements =
  List.concat_map
    (fun (names, key, always) -> List.map (fun n -> (n, (key, always))) names)
    [ ([ "loop"; "do"; "until"; "repeat"; "foreach" ], "foreign_loop", true);
      ([ "switch"; "case"; "select" ], "foreign_switch", true);
      ([ "final"; "static"; "val" ], "foreign_const", false);
      ([ "int"; "long"; "short"; "float"; "double"; "string"; "char"; "auto"; "mut"; "integer";
         "number"; "boolean" ], "foreign_type", false);
      ([ "elif"; "elsif"; "elseif" ], "foreign_elif", true) ]

type ctx = Value | Arg of string | Mode_value of string | Return_ctx | Fail_ctx

let parse (src : Source.t) (toks : token array) : file =
  let i = ref 0 in
  let last = Array.length toks - 1 in
  let at k = toks.(min last k) in
  let peek () = toks.(!i) in
  let peek2 () = at (!i + 1) in
  let peek3 () = at (!i + 2) in
  let advance () = if !i < last then incr i in
  let is_punct s t = t.kind = Punct s in
  let is_kw s t = t.kind = Keyword s in
  (* A syntax error at the current token, with extra template values. *)
  let error ?(vars = []) key =
    let t = peek () in
    match t.kind with
    | Lex_error e -> raise e
    | _ -> fail ~keyword:(is_keyword t) ("syntax." ^ key) t.pos (("found", found t) :: vars)
  in
  let expect_punct ?vars s key = if is_punct s (peek ()) then advance () else error ?vars key in
  (* An identifier, or the error [key]. *)
  let ident ?vars key =
    let t = peek () in
    match t.kind with Ident s -> advance (); (s, t.pos) | _ -> error ?vars key
  in
  (* Source text from token [k] to the last consumed token. *)
  let span k = Source.text src toks.(k).off toks.(max k (!i - 1)).stop in
  (* A type's text: its tokens with no spaces (MESSAGES.md). *)
  let joined k = String.concat "" (List.init (max 1 (!i - k)) (fun j -> toks.(k + j).text)) in

  let rec ty () : texpr =
    let k = !i in
    let t = peek () in
    let mk tk = { t = tk; tpos = t.pos; ttext = joined k } in
    match t.kind with
    | Punct "[" -> (
      advance ();
      let s = peek () in
      match s.kind with
      | Int text ->
        if int_value text = None then fail "literal_overflow" s.pos [ ("text", text) ];
        advance ();
        expect_punct "]" "array_close";
        let elem = ty () in
        mk (T_array (text, s.pos, elem))
      | Punct "]" ->
        advance ();
        let elem = ty () in
        mk (T_slice elem)
      | _ -> error "array_size")
    | Punct "?" ->
      advance ();
      let inner = ty () in
      mk (T_opt inner)
    | Ident n ->
      advance ();
      if is_punct "." (peek ()) then begin
        advance ();
        let n2, p2 = ident "type_after_dot" in
        mk (T_qual (n, n2, p2))
      end
      else mk (T_name n)
    | _ -> error "type"
  in

  let rec expr ctx : expr =
    let k = !i in
    let t = peek () in
    let mk e = mk_expr e t.pos (span k) in
    match t.kind with
    | Int text ->
      if int_value text = None then fail "literal_overflow" t.pos [ ("text", text) ];
      advance ();
      mk (E_int text)
    | Float -> advance (); mk (E_float t.text)
    | Str v -> advance (); mk (E_str v)
    | Keyword "true" -> advance (); mk (E_bool true)
    | Keyword "false" -> advance (); mk (E_bool false)
    | Keyword "none" -> advance (); mk E_none
    | Keyword "some" ->
      advance ();
      expect_punct "(" "some_paren";
      let v = expr Value in
      expect_punct ")" "close_paren";
      mk (E_some v)
    | Keyword ("as" | "truncate" | "bitcast" as kw) ->
      advance ();
      let vars = [ ("kw", kw) ] in
      expect_punct ~vars "(" "convert_paren";
      let target = ty () in
      expect_punct ~vars "," "convert_comma";
      let v = expr Value in
      expect_punct ~vars ")" "convert_close";
      mk (E_conv (kw, target, v))
    | Punct "[" ->
      advance ();
      let rec more acc =
        let acc = expr Value :: acc in
        if is_punct "," (peek ()) then (advance (); more acc)
        else if is_punct "]" (peek ()) then (advance (); List.rev acc)
        else error "array_after"
      in
      let elems = more [] in
      mk (E_array elems)
    | Ident _ -> (
      let p = path () in
      match (peek ()).kind with
      | Punct "(" ->
        let lp = (peek ()).pos in
        let args = call_args p.ptext in
        mk (E_call (p, lp, args))
      | Punct "{" when (match (peek2 ()).kind with Ident _ -> true | _ -> false) && is_punct ":" (peek3 ()) ->
        let lb = (peek ()).pos in
        advance ();
        let first_name, first_pos = ident "struct_field" in
        advance ();
        let first = { fname = first_name; fpos = first_pos; fvalue = expr Value } in
        let rec more acc (prev : string) =
          if is_punct "," (peek ()) then begin
            advance ();
            let n, np = ident "struct_field" in
            if not (is_punct ":" (peek ())) then error ~vars:[ ("name", n) ] "struct_colon";
            advance ();
            let v = expr Value in
            more ({ fname = n; fpos = np; fvalue = v } :: acc) n
          end
          else if is_punct "}" (peek ()) then begin
            let rb = (peek ()).pos in
            advance ();
            (List.rev acc, rb)
          end
          else error ~vars:[ ("name", prev) ] "struct_after"
        in
        let fields, rb = more [ first ] first_name in
        mk (E_struct (p, lb, fields, rb))
      | _ -> mk (E_path p))
    | Punct "(" when (match ctx with Mode_value _ -> false | _ -> true) -> error "value_paren"
    | _ -> (
      match ctx with
      | Value -> error "value"
      | Arg name -> error ~vars:[ ("name", name) ] "argument"
      | Mode_value kw -> error ~vars:[ ("kw", kw) ] "mode_value"
      | Return_ctx -> error "return"
      | Fail_ctx -> error "fail")
  and last_name p =
    List.fold_left (fun acc part -> match part with P_field (n, _) -> n | _ -> acc) p.root p.parts
  (* {|IDENT { "." IDENT | "[" expr [ ".." expr ] "]" }|} *)
  and path () : path =
    let k = !i in
    let root, rpos = ident "value" in
    let rec parts acc =
      let t = peek () in
      match t.kind with
      | Punct "." ->
        advance ();
        let n, np = ident "after_dot" in
        parts (P_field (n, np) :: acc)
      | Punct "[" ->
        advance ();
        let lo = expr Value in
        if is_punct ".." (peek ()) then begin
          let dp = (peek ()).pos in
          advance ();
          let hi = expr Value in
          expect_punct "]" "slice_close";
          parts (P_slice (t.pos, lo, dp, hi) :: acc)
        end
        else if is_punct "]" (peek ()) then (advance (); parts (P_index (t.pos, lo) :: acc))
        else error "index_close"
      | _ -> List.rev acc
    in
    let ps = parts [] in
    { root; rpos; parts = ps; ptext = span k; res = R_none; skip = 0 }
  (* At the ( of a call to [name]. *)
  and call_args name : arg list =
    advance ();
    let vars = [ ("name", name) ] in
    let arg () =
      let t = peek () in
      match t.kind with
      | Keyword ("inout" | "sink" as kw) ->
        advance ();
        let v = expr (Mode_value kw) in
        { mode = (if kw = "inout" then M_inout else M_sink); mpos = t.pos; value = v }
      | _ ->
        let v = expr (Arg name) in
        { mode = M_let; mpos = v.epos; value = v }
    in
    if is_punct ")" (peek ()) then (advance (); [])
    else
      let rec more acc =
        let acc = arg () :: acc in
        if is_punct "," (peek ()) then (advance (); more acc)
        else if is_punct ")" (peek ()) then (advance (); List.rev acc)
        else error ~vars "call_after"
      in
      more []
  in

  let semicolon () = expect_punct ";" "semicolon" in

  (* The statements of a block whose { (at [open_]) was consumed. *)
  let rec block (open_ : pos) : block =
    let vars = [ ("line", string_of_int open_.line) ] in
    let rec stmts acc =
      let t = peek () in
      match t.kind with
      | Punct "}" -> advance (); { stmts = List.rev acc; open_; close = t.pos }
      | Eof -> error ~vars "block_eof"
      | Keyword "function" -> error ~vars "block_fn"
      | Keyword ("struct" | "choice" | "use" | "public" | "test") -> error ~vars "block_item"
      | Keyword "constant" -> error "local_const"
      | _ -> stmts (statement () :: acc)
    in
    stmts []
  and braced ?(vars = []) key =
    let t = peek () in
    if is_punct "{" t then (advance (); block t.pos) else error ~vars key
  and else_clause () : else_clause =
    let else_pos = (peek ()).pos in
    advance ();
    let t = peek () in
    match t.kind with
    | Punct "{" -> advance (); { else_pos; binding = B_none; eblock = block t.pos; blocal = None }
    | Ident n ->
      advance ();
      { else_pos; binding = B_name (n, t.pos); eblock = braced ~vars:[ ("name", n) ] "else_block"; blocal = None }
    | Punct "_" ->
      advance ();
      { else_pos; binding = B_discard t.pos; eblock = braced ~vars:[ ("name", "_") ] "else_block"; blocal = None }
    | _ -> error "else_clause"
  and statement () : stmt =
    let t = peek () in
    let mk s = { s; spos = t.pos } in
    match t.kind with
    | Keyword ("let" | "mutable" as kw) ->
      advance ();
      let name, npos = ident ~vars:[ ("kw", kw) ] "decl_name" in
      let v = [ ("kw", kw); ("name", name) ] in
      expect_punct ~vars:v ":" "decl_colon";
      let dty = ty () in
      let v = ("type", dty.ttext) :: v in
      expect_punct ~vars:v "=" "decl_equals";
      let init = expr Value in
      let els =
        if is_punct ";" (peek ()) then (advance (); None)
        else if is_kw "else" (peek ()) then Some (else_clause ())
        else error ~vars:v "decl_end"
      in
      mk (S_decl { mutable_ = kw = "mutable"; name; npos; ty = dty; init; els; dty = Ty.Poison; dlocal = None })
    | Keyword "if" -> mk (S_if (if_stmt ()))
    | Keyword "while" ->
      advance ();
      let cond = expr Value in
      let body = braced ~vars:[ ("kw", "while") ] "cond_block" in
      mk (S_while (cond, body))
    | Keyword "for" ->
      advance ();
      let name, npos = ident "for_name" in
      let v = [ ("name", name) ] in
      if not (is_kw "in" (peek ())) then error ~vars:v "for_in";
      advance ();
      let lo = expr Value in
      expect_punct ~vars:v ".." "for_range";
      let hi = expr Value in
      let body = braced ~vars:v "for_block" in
      mk (S_for { fvar = name; fvpos = npos; lo; hi; fbody = body; flocal = None })
    | Keyword "match" ->
      advance ();
      let value = expr Value in
      expect_punct "{" "match_open";
      let arm () =
        let wpos = (peek ()).pos in
        advance ();
        let rec values acc =
          let acc = expr Value :: acc in
          if is_punct "," (peek ()) then (advance (); values acc)
          else if is_punct "{" (peek ()) then List.rev acc
          else error "arm_after"
        in
        let vs = values [] in
        let b = braced "arm_after" in
        { wpos; values = vs; ablock = b }
      in
      let rec arms acc =
        let t = peek () in
        match t.kind with
        | Keyword "when" -> arms (arm () :: acc)
        | Keyword "else" when acc <> [] ->
          advance ();
          let b = braced "match_else" in
          let c = peek () in
          if not (is_punct "}" c) then error "match_end";
          advance ();
          (List.rev acc, Some (t.pos, b), c.pos)
        | Punct "}" when acc <> [] -> advance (); (List.rev acc, None, t.pos)
        | _ -> error "match_arm"
      in
      let a, e, close = arms [] in
      mk (S_match (value, a, e, close))
    | Keyword "return" ->
      advance ();
      if is_punct ";" (peek ()) then (advance (); mk (S_return None))
      else
        let e = expr Return_ctx in
        semicolon ();
        mk (S_return (Some e))
    | Keyword "fail" ->
      advance ();
      let e = expr Fail_ctx in
      semicolon ();
      mk (S_fail e)
    | Keyword "break" -> advance (); semicolon (); mk S_break
    | Keyword "continue" -> advance (); semicolon (); mk S_continue
    | Punct "_" ->
      advance ();
      expect_punct "=" "discard_equals";
      let e = expr Value in
      semicolon ();
      mk (S_discard e)
    | Ident name -> (
      let next = peek2 () in
      let vars = [ ("name", name) ] in
      (* foreign_* errors are at the foreign word itself, the current token *)
      (match List.assoc_opt name old_keywords with
       | Some keyword -> error ~vars:[ ("name", name); ("keyword", keyword) ] "old_keyword"
       | None -> ());
      let foreign = List.assoc_opt name foreign_statements in
      (match foreign with
       | Some (key, true) -> error ~vars key
       | Some (key, false) when not (is_punct "(" next || is_punct "=" next) -> error ~vars key
       | _ -> ());
      if Builtins.is_builtin name
         && not (is_punct "(" next || is_punct "=" next || is_punct "." next || is_punct "[" next)
      then (advance (); error ~vars "after_builtin");
      let k = !i in
      let p = path () in
      let last = last_name p in
      match (peek ()).kind with
      | Punct "=" ->
        let eq = (peek ()).pos in
        advance ();
        let e = expr Value in
        semicolon ();
        mk (S_assign (p, eq, e))
      | Punct "(" ->
        let lp = (peek ()).pos in
        let args = call_args p.ptext in
        let call = mk_expr (E_call (p, lp, args)) t.pos (span k) in
        if is_punct ";" (peek ()) then (advance (); mk (S_call (call, None)))
        else if is_kw "else" (peek ()) then mk (S_call (call, Some (else_clause ())))
        else error ~vars:[ ("name", p.ptext) ] "call_end"
      | _ -> error ~vars:[ ("name", last) ] "after_name")
    | _ -> error "statement"
  and if_stmt () : if_stmt =
    advance ();
    let cond = expr Value in
    let then_ = braced ~vars:[ ("kw", "if") ] "cond_block" in
    let else_ =
      if is_kw "else" (peek ()) then begin
        advance ();
        let t = peek () in
        if is_kw "if" t then Some (Else_if (t.pos, if_stmt ()))
        else if is_punct "{" t then (advance (); Some (Else_block (block t.pos)))
        else error "else"
      end
      else None
    in
    { cond; then_; else_ }
  in

  (* top level *)
  let uses =
    let rec go acc =
      if is_kw "use" (peek ()) then begin
        advance ();
        let first = ident "use_name" in
        let rec parts acc =
          if is_punct "." (peek ()) then (advance (); parts (ident "use_name" :: acc))
          else if is_punct ";" (peek ()) then (advance (); List.rev acc)
          else error "use_after"
        in
        go ({ uparts = parts [ first ] } :: acc)
      end
      else List.rev acc
    in
    go []
  in
  let func pub =
    advance ();
    let fname_, fpos_ = ident "fn_name" in
    let fv = [ ("name", fname_) ] in
    expect_punct ~vars:fv "(" "fn_paren";
    let param key =
      let t = peek () in
      let pmode, (pname, ppos) =
        match t.kind with
        | Keyword ("inout" | "sink" as kw) ->
          advance ();
          ((if kw = "inout" then M_inout else M_sink), ident ~vars:[ ("kw", kw) ] "param_mode")
        | _ -> (M_let, ident key)
      in
      let pv = [ ("name", pname) ] in
      expect_punct ~vars:pv ":" "param_colon";
      let pty = ty () in
      if not (is_punct "," (peek ()) || is_punct ")" (peek ())) then error ~vars:pv "param_after";
      { pmode; pname; ppos; pty }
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
    let ret = if is_punct ":" (peek ()) then (advance (); Some (ty ())) else None in
    let fails = if is_kw "fails" (peek ()) then (advance (); Some (ty ())) else None in
    let key =
      if fails <> None then "fn_body_after_fails" else if ret <> None then "fn_body_after_type" else "fn_body"
    in
    let body = braced ~vars:fv key in
    I_fn { fname_; fpos_; params; ret; fails; body; fpub = pub }
  in
  let struct_decl pub =
    advance ();
    let sname, spos_ = ident "struct_name" in
    expect_punct ~vars:[ ("name", sname) ] "{" "struct_open";
    let rec fields acc =
      let n, np = ident "field_name" in
      expect_punct ~vars:[ ("name", n) ] ":" "field_colon";
      let ft = ty () in
      let acc = (n, np, ft) :: acc in
      if is_punct "," (peek ()) then (advance (); fields acc)
      else if is_punct "}" (peek ()) then (advance (); List.rev acc)
      else error ~vars:[ ("name", n) ] "field_after"
    in
    I_struct { sname; spos_; fields = fields []; spub = pub }
  in
  let enum_decl pub =
    advance ();
    let ename, epos_ = ident "enum_name" in
    expect_punct ~vars:[ ("name", ename) ] "{" "enum_open";
    let rec variants acc =
      let n, np = ident "variant_name" in
      let acc = (n, np) :: acc in
      if is_punct "," (peek ()) then (advance (); variants acc)
      else if is_punct "}" (peek ()) then (advance (); List.rev acc)
      else error ~vars:[ ("name", n) ] "variant_after"
    in
    I_enum { ename; epos_; variants = variants []; epub = pub }
  in
  let const_decl pub =
    advance ();
    let cname, cpos = ident "const_name" in
    let v = [ ("name", cname) ] in
    expect_punct ~vars:v ":" "const_colon";
    let cty = ty () in
    expect_punct ~vars:(("type", cty.ttext) :: v) "=" "const_equals";
    let cvalue = expr Value in
    semicolon ();
    I_const { cname; cpos; cty; cvalue; cpub = pub }
  in
  let test_decl () =
    advance ();
    let t = peek () in
    match t.kind with
    | Str desc ->
      advance ();
      let tbody = braced "test_body" in
      I_test { desc; dpos = t.pos; tbody }
    | _ -> error "test_name"
  in
  let rec items acc =
    let t = peek () in
    match t.kind with
    | Eof -> List.rev acc
    | Keyword "use" -> error "program_use_late"
    | Keyword "public" -> (
      advance ();
      match (peek ()).kind with
      | Keyword "function" -> items (func true :: acc)
      | Keyword "struct" -> items (struct_decl true :: acc)
      | Keyword "choice" -> items (enum_decl true :: acc)
      | Keyword "constant" -> items (const_decl true :: acc)
      | _ -> error "pub_item")
    | Keyword "function" -> items (func false :: acc)
    | Keyword "struct" -> items (struct_decl false :: acc)
    | Keyword "choice" -> items (enum_decl false :: acc)
    | Keyword "constant" -> items (const_decl false :: acc)
    | Keyword "test" -> items (test_decl () :: acc)
    | Ident name when List.mem_assoc name old_keywords ->
      error ~vars:[ ("name", name); ("keyword", List.assoc name old_keywords) ] "old_keyword"
    | Ident name when List.mem name foreign_functions -> error ~vars:[ ("name", name) ] "program_foreign"
    | _ -> error "program"
  in
  let items = items [] in
  { uses; items }
