(* SPEC section 4: recursive-descent parser over the token array. Every
   place where parsing can fail reports its own MESSAGES.md entry. A
   lexing error is a token of its own, reported when the parser reaches it,
   so the error with the smallest position wins (SPEC section 11.1).
   Whitespace means nothing (section 4.1). *)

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
    [ ([ "loop"; "until"; "repeat"; "foreach" ], "foreign_loop", true);
      ([ "switch"; "case"; "select" ], "foreign_switch", true);
      ([ "final"; "static"; "val" ], "foreign_const", false);
      ([ "int"; "long"; "short"; "float"; "double"; "string"; "char"; "auto"; "mut"; "integer";
         "number"; "boolean" ], "foreign_type", false);
      ([ "elif"; "elsif"; "elseif" ], "foreign_elif", true) ]

type ctx = Value | Mode_value of string | Return_ctx | Fail_ctx

let parse (src : Source.t) (toks : token array) : file =
  let i = ref 0 in
  let last = Array.length toks - 1 in
  let at k = toks.(min last k) in
  let peek () = toks.(!i) in
  let peek2 () = at (!i + 1) in
  (* Accept the current token. Whitespace means nothing: SPEC section 4.1. *)
  let advance () =
    let t = peek () in
    (match t.kind with Lex_error e -> raise e | _ -> ());
    if !i < last then incr i
  in
  (* The current token begins a statement or item: only a lexing error here
     is reported. *)
  let starter _depth =
    let t = peek () in
    match t.kind with Lex_error e -> raise e | _ -> ()
  in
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
  let expect_kw ?vars s key = if is_kw s (peek ()) then advance () else error ?vars key in
  (* An identifier, or the error [key]. *)
  let ident ?vars key =
    let t = peek () in
    match t.kind with Ident s -> advance (); (s, t.pos) | _ -> error ?vars key
  in
  (* SPEC section 4.3: each statement, value and type is one level deeper
     than what holds it, and each [else if] than the branch before it. One
     deeper than [max_level] is nesting_too_deep at its first token, unless
     lexing failed there. *)
  let max_level = 200 in
  let level = ref 0 in
  let nested f =
    let t = peek () in
    if !level >= max_level then begin
      (match t.kind with Lex_error e -> raise e | _ -> ());
      fail "nesting_too_deep" t.pos []
    end;
    incr level;
    let r = f () in
    decr level;
    r
  in
  (* Tokens from [k] to the last consumed one, spaced as SPEC section 3 says. *)
  let span k =
    let b = Buffer.create 32 in
    for j = k to max k (!i - 1) do
      if j > k && not (no_space toks.(j - 1).kind toks.(j).kind) then Buffer.add_char b ' ';
      Buffer.add_string b (Source.text src toks.(j).off toks.(j).stop)
    done;
    Buffer.contents b
  in

  let rec ty () : texpr = nested ty_inner
  and ty_inner () : texpr =
    let k = !i in
    let t = peek () in
    let mk tk = { t = tk; tpos = t.pos; ttext = span k } in
    match t.kind with
    | Keyword "array" -> (
      advance ();
      let s = peek () in
      match s.kind with
      | Int text ->
        if int_value text = None then fail "literal_overflow" s.pos [ ("text", text) ];
        advance ();
        expect_kw "of" "array_of";
        let elem = ty () in
        mk (T_array (text, s.pos, elem))
      | _ -> error "array_size")
    | Keyword "slice" ->
      advance ();
      expect_kw "of" "slice_of";
      let elem = ty () in
      mk (T_slice elem)
    | Keyword "optional" ->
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

  let rec expr ctx : expr = nested (fun () -> value ctx)
  and value ctx : expr =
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
      let v = expr Value in
      mk (E_some v)
    | Keyword ("convert" | "truncate" | "bitcast" as kw) ->
      advance ();
      let v = expr Value in
      expect_kw ~vars:[ ("kw", kw) ] "to" "convert_to";
      let target = ty () in
      mk (E_conv (kw, target, v))
    | Keyword "array" ->
      advance ();
      expect_punct "(" "array_paren";
      let rec more acc =
        let acc = expr Value :: acc in
        if is_punct "," (peek ()) then (advance (); more acc)
        else if is_punct ")" (peek ()) then (advance (); List.rev acc)
        else error "array_after"
      in
      let elems = more [] in
      mk (E_array elems)
    | Ident _ -> (
      (* {|IDENT { "." IDENT } ( args | place_rest )|} *)
      let p = path () in
      let names = List.for_all (function P_field _ -> true | _ -> false) p.parts in
      match (peek ()).kind with
      | Punct "(" when names -> call k t.pos p
      | _ -> mk (E_path p))
    | Punct "(" when (match ctx with Mode_value _ -> false | _ -> true) -> error "value_paren"
    | _ -> (
      match ctx with
      | Value -> error "value"
      | Mode_value kw -> error ~vars:[ ("kw", kw) ] "mode_value"
      | Return_ctx -> error "return"
      | Fail_ctx -> error "fail")
  (* A call on [p], which started at token [k]; ( is current. *)
  and call k pos p =
    let lp = (peek ()).pos in
    let args, rp = call_args p.ptext in
    let e = mk_expr (E_call (p, lp, args)) pos (span k) in
    e.eclose <- rp;
    e
  and last_name p =
    List.fold_left (fun acc part -> match part with P_field (n, _) -> n | _ -> acc) p.root p.parts
  (* {|index = INT | IDENT [ args ]|}: a value, even when it is a name *)
  and index () : expr = nested index_inner
  and index_inner () : expr =
    let k = !i in
    let t = peek () in
    match t.kind with
    | Int _ -> value Value
    | Ident n -> (
      advance ();
      let p = { root = n; rpos = t.pos; parts = []; ptext = n; res = R_none; skip = 0 } in
      match (peek ()).kind with
      | Punct "(" -> call k t.pos p
      | _ -> mk_expr (E_path p) t.pos n)
    | _ -> error "index"
  (* {|place = IDENT { "." IDENT } place_rest|};
     {|place_rest = { "at" index { "." IDENT } } [ "from" expr "to" expr ]|}.
     With [names_only], only {|IDENT { "." IDENT }|}. *)
  and path ?(names_only = false) () : path =
    let k = !i in
    let root, rpos = ident "value" in
    let rec parts acc =
      let t = peek () in
      match t.kind with
      | Punct "." ->
        advance ();
        let n, np = ident "after_dot" in
        parts (P_field (n, np) :: acc)
      | Keyword "at" when not names_only ->
        advance ();
        let e = index () in
        parts (P_index (t.pos, e) :: acc)
      | Keyword "from" when not names_only ->
        advance ();
        let lo = expr Value in
        if not (is_kw "to" (peek ())) then error "slice_to";
        let tp = (peek ()).pos in
        advance ();
        let hi = expr Value in
        List.rev (P_slice (t.pos, lo, tp, hi) :: acc)
      | _ -> List.rev acc
    in
    let ps = parts [] in
    { root; rpos; parts = ps; ptext = span k; res = R_none; skip = 0 }
  (* At the ( of a call to [name]: the arguments and the position of ). *)
  and call_args name : arg list * pos =
    advance ();
    let vars = [ ("name", name) ] in
    let arg () =
      (* {|arg = IDENT ( ":" [ mode ] expr | name_tail ) | mode expr | value|};
         a label not written is "" *)
      let label, lpos =
        match (peek ()).kind, (peek2 ()).kind with
        | Ident l, Punct ":" ->
          let p = (peek ()).pos in
          advance (); advance (); (l, p)
        | (Ident _ | Int _ | Float | Str _
          | Keyword ("true" | "false" | "none" | "some" | "convert" | "truncate" | "bitcast" | "array"
                    | "inout" | "sink")), _ -> ("", (peek ()).pos)
        | _ -> error ~vars "argument"
      in
      let t = peek () in
      match t.kind with
      | Keyword ("inout" | "sink" as kw) ->
        advance ();
        let v = expr (Mode_value kw) in
        { mode = (if kw = "inout" then M_inout else M_sink); mpos = t.pos; value = v; label; label_pos = lpos }
      | _ ->
        let v = expr Value in
        { mode = M_let; mpos = v.epos; value = v; label; label_pos = lpos }
    in
    if is_punct ")" (peek ()) then begin
      let rp = (peek ()).pos in
      advance ();
      ([], rp)
    end
    else
      let rec more acc =
        let acc = arg () :: acc in
        if is_punct "," (peek ()) then (advance (); more acc)
        else if is_punct ")" (peek ()) then begin
          let rp = (peek ()).pos in
          advance ();
          (List.rev acc, rp)
        end
        else error ~vars "call_after"
      in
      more []
  in

  let semicolon () = expect_punct ";" "semicolon" in

  (* {|{ statement }|} at [depth], until end or a token in [stops]; the block
     is the [word] that opens on [line]. Its close is the token that ends it. *)
  let rec body depth word line stops (open_ : pos) : block =
    let vars = [ ("word", word); ("line", string_of_int line) ] in
    let rec stmts acc =
      let t = peek () in
      match t.kind with
      | Keyword "end" -> { stmts = List.rev acc; open_; close = t.pos }
      | Keyword k when List.mem k stops -> { stmts = List.rev acc; open_; close = t.pos }
      | Eof -> error ~vars "block_eof"
      | Keyword "function" -> error ~vars "block_fn"
      | Keyword ("struct" | "choice" | "use" | "public" | "test") -> error ~vars "block_item"
      | _ -> stmts (statement depth :: acc)
    in
    stmts []
  (* {|"end" WORD|}, closing the [word] that opened on [line]; end is current *)
  and end_ depth word line : pos =
    starter depth;
    let p = (peek ()).pos in
    advance ();
    expect_kw ~vars:[ ("word", word); ("line", string_of_int line) ] word "end_word";
    p
  and else_clause depth : else_clause =
    let else_pos = (peek ()).pos in
    advance ();
    let binding =
      if is_kw "as" (peek ()) then begin
        advance ();
        let n, np = ident "else_as" in
        B_name (n, np)
      end
      else B_none
    in
    let b = body (depth + 1) "else" else_pos.line [] else_pos in
    let close = end_ depth "else" else_pos.line in
    { else_pos; binding; eblock = { b with close }; blocal = None }
  and statement depth : stmt = nested (fun () -> statement_inner depth)
  and statement_inner depth : stmt =
    let t = peek () in
    let mk s = { s; spos = t.pos } in
    (match t.kind with
     | Keyword ("let" | "mutable" | "set" | "if" | "while" | "for" | "match" | "return" | "fail" | "break"
               | "continue") | Punct "_" -> starter depth
     | Keyword "constant" -> error "local_const"
     | Ident _ -> ()
     | _ -> error "statement");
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
        else if is_kw "else" (peek ()) then Some (else_clause depth)
        else error ~vars:v "decl_end"
      in
      mk (S_decl { mutable_ = kw = "mutable"; name; npos; ty = dty; init; els; dty = Ty.Poison; dlocal = None })
    | Keyword "set" ->
      advance ();
      (match (peek ()).kind with Ident _ -> () | _ -> error "set_target");
      let p = path () in
      if not (is_kw "to" (peek ())) then error ~vars:[ ("name", p.ptext) ] "set_to";
      let tp = (peek ()).pos in
      advance ();
      let e = expr Value in
      semicolon ();
      mk (S_assign (p, tp, e))
    | Keyword "if" -> mk (S_if (if_stmt depth))
    | Keyword "while" ->
      advance ();
      let cond = expr Value in
      expect_kw "do" "cond_do";
      let b = body (depth + 1) "while" t.pos.line [] t.pos in
      let close = end_ depth "while" t.pos.line in
      mk (S_while (cond, { b with close }))
    | Keyword "for" ->
      advance ();
      let name, npos = ident "for_name" in
      let v = [ ("name", name) ] in
      expect_kw ~vars:v "in" "for_in";
      let lo = expr Value in
      expect_kw ~vars:v "to" "for_range";
      let hi = expr Value in
      expect_kw ~vars:v "do" "for_do";
      let b = body (depth + 1) "for" t.pos.line [] t.pos in
      let close = end_ depth "for" t.pos.line in
      mk (S_for { fvar = name; fvpos = npos; lo; hi; fbody = { b with close }; flocal = None })
    | Keyword "match" ->
      advance ();
      let value = expr Value in
      if not (is_kw "when" (peek ())) then error "match_open";
      let line = t.pos.line in
      let rec arms acc =
        if is_kw "when" (peek ()) then begin
          starter (depth + 1);
          let wpos = (peek ()).pos in
          advance ();
          let rec values acc =
            let acc = expr Value :: acc in
            if is_punct "," (peek ()) then (advance (); values acc)
            else if is_kw "then" (peek ()) then (advance (); List.rev acc)
            else error "arm_after"
          in
          let vs = values [] in
          let b = body (depth + 2) "match" line [ "when"; "else" ] wpos in
          arms ({ wpos; values = vs; ablock = b } :: acc)
        end
        else List.rev acc
      in
      let a = arms [] in
      let e =
        if is_kw "else" (peek ()) then begin
          starter (depth + 1);
          let ep = (peek ()).pos in
          advance ();
          Some (ep, body (depth + 2) "match" line [] ep)
        end
        else None
      in
      let close = end_ depth "match" line in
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
      let path_next = is_punct "(" next || is_punct "=" next || is_punct "." next || is_kw "at" next in
      let foreign = List.assoc_opt name foreign_statements in
      (match foreign with
       | Some (key, true) -> error ~vars key
       | Some (key, false) when not path_next -> error ~vars key
       | _ -> ());
      if Builtins.is_builtin name && not path_next then begin
        (match next.kind with Lex_error e -> raise e | _ -> ());
        fail "syntax.after_builtin" next.pos [ ("found", found next); ("name", name) ]
      end;
      starter depth;
      let k = !i in
      let p = path ~names_only:true () in
      let last = last_name p in
      match (peek ()).kind with
      | Punct "=" -> error ~vars:[ ("name", last) ] "old_assign"
      | Punct "(" ->
        let call = call k t.pos p in
        if is_punct ";" (peek ()) then (advance (); mk (S_call (call, None)))
        else if is_kw "else" (peek ()) then mk (S_call (call, Some (else_clause depth)))
        else error ~vars:[ ("name", p.ptext) ] "call_end"
      | _ -> error ~vars:[ ("name", last) ] "after_name")
    | _ -> error "statement"
  (* {|if_stmt = "if" expr "then" { statement } [ "else" else_tail ] "end" "if"|}; [else] then [if]
     always continues the chain *)
  and if_stmt depth : if_stmt =
    let ifpos = (peek ()).pos in
    let line = ifpos.line in
    advance ();
    let rec branch kw open_ =
      let cond = expr Value in
      expect_kw ~vars:[ ("kw", kw) ] "then" "cond_then";
      let then_ = body (depth + 1) "if" line [ "else" ] open_ in
      let else_ =
        match (peek ()).kind, (peek2 ()).kind with
        | Keyword "else", Keyword "if" ->
          starter depth;
          nested (fun () ->
              let ep = (peek ()).pos in
              advance ();
              advance ();
              Some (Else_if (ep, branch "else if" ep)))
        | Keyword "else", _ ->
          starter depth;
          let ep = (peek ()).pos in
          advance ();
          Some (Else_block (body (depth + 1) "if" line [] ep))
        | _, _ -> None
      in
      { cond; then_; else_ }
    in
    let s = branch "if" ifpos in
    ignore (end_ depth "if" line);
    s
  in

  (* top level *)
  let uses =
    let rec go acc =
      if is_kw "use" (peek ()) then begin
        starter 0;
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
    let line = (peek ()).pos.line in
    advance ();
    let fname_, fpos_ = ident "fn_name" in
    if is_punct "(" (peek ()) then error ~vars:[ ("name", fname_) ] "fn_paren";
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
      { pmode; pname; ppos; pty }
    in
    let params =
      if is_kw "takes" (peek ()) then begin
        advance ();
        let rec more acc key =
          let acc = param key :: acc in
          if is_punct "," (peek ()) then (advance (); more acc "param_next") else List.rev acc
        in
        more [] "param_first"
      end
      else []
    in
    let ret = if is_kw "returns" (peek ()) then (advance (); Some (ty ())) else None in
    let fails = if is_kw "fails" (peek ()) then (advance (); Some (ty ())) else None in
    let b = body 1 "function" line [] (peek ()).pos in
    let close = end_ 0 "function" line in
    I_fn { fname_; fpos_; params; ret; fails; body = { b with close }; fpub = pub }
  in
  let struct_decl pub =
    let line = (peek ()).pos.line in
    advance ();
    let sname, spos_ = ident "struct_name" in
    let rec fields acc key =
      (match (peek ()).kind with Ident _ -> starter 1 | _ -> ());
      let n, np = ident ~vars:[ ("name", sname) ] key in
      expect_punct ~vars:[ ("name", n) ] ":" "field_colon";
      let ft = ty () in
      let acc = (n, np, ft) :: acc in
      if is_kw "end" (peek ()) then List.rev acc else fields acc "field_next"
    in
    let fs = fields [] "field_first" in
    ignore (end_ 0 "struct" line);
    I_struct { sname; spos_; fields = fs; spub = pub }
  in
  let enum_decl pub =
    let line = (peek ()).pos.line in
    advance ();
    let ename, epos_ = ident "enum_name" in
    let rec variants acc key =
      (match (peek ()).kind with Ident _ -> starter 1 | _ -> ());
      let n, np = ident ~vars:[ ("name", ename) ] key in
      let acc = (n, np) :: acc in
      if is_kw "end" (peek ()) then List.rev acc else variants acc "variant_next"
    in
    let vs = variants [] "variant_first" in
    ignore (end_ 0 "choice" line);
    I_enum { ename; epos_; variants = vs; epub = pub }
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
    let line = (peek ()).pos.line in
    advance ();
    let t = peek () in
    match t.kind with
    | Str desc ->
      advance ();
      let b = body 1 "test" line [] t.pos in
      let close = end_ 0 "test" line in
      I_test { desc; dpos = t.pos; tbody = { b with close } }
    | _ -> error "test_name"
  in
  let rec items acc =
    let t = peek () in
    match t.kind with
    | Eof -> List.rev acc
    | Keyword "use" -> error "program_use_late"
    | Keyword "public" -> (
      starter 0;
      advance ();
      match (peek ()).kind with
      | Keyword "function" -> items (func true :: acc)
      | Keyword "struct" -> items (struct_decl true :: acc)
      | Keyword "choice" -> items (enum_decl true :: acc)
      | Keyword "constant" -> items (const_decl true :: acc)
      | _ -> error "pub_item")
    | Keyword "function" -> starter 0; items (func false :: acc)
    | Keyword "struct" -> starter 0; items (struct_decl false :: acc)
    | Keyword "choice" -> starter 0; items (enum_decl false :: acc)
    | Keyword "constant" -> starter 0; items (const_decl false :: acc)
    | Keyword "test" -> starter 0; items (test_decl () :: acc)
    | Ident name when List.mem_assoc name old_keywords ->
      error ~vars:[ ("name", name); ("keyword", List.assoc name old_keywords) ] "old_keyword"
    | Ident name when List.mem name foreign_functions -> error ~vars:[ ("name", name) ] "program_foreign"
    | _ -> error "program"
  in
  let items = items [] in
  { uses; items }
