(* SPEC sections 5-8: names, types, flow and program rules, in the order of
   SPEC section 8, with the MESSAGES.md section 7 text for each error. *)

open Diag
open Ast

type ty = I64 | Bool | Str | Void | Unknown of string
(* [Unknown n] is a type written as [n] that is not a type. Its error is
   reported when its function's signature is checked; until then it
   matches any i64 or bool. *)

(* MESSAGES.md section 3: how a type is shown. *)
let show = function
  | I64 -> "`i64`" | Bool -> "`bool`" | Str -> "a string" | Unknown n -> ticked n
  | Void -> "nothing"

let is_unknown = function Unknown _ -> true | _ -> false
let compatible want got = want = got || (want <> Str && got <> Str && (is_unknown want || is_unknown got))

type signature = { sparams : ty list; sret : ty; stext : string (* ${signature} *) }

let builtins : (string * signature) list =
  let s name ps r =
    let tn = function I64 -> "i64" | Bool -> "bool" | _ -> "string" in
    let text =
      Printf.sprintf "`%s(%s)%s`" name (String.concat ", " (List.map tn ps))
        (if r = Void then "" else ": " ^ tn r)
    in
    (name, { sparams = ps; sret = r; stext = text })
  in
  List.map (fun n -> s n [ I64; I64 ] I64)
    [ "add"; "sub"; "mul"; "div_trunc"; "div_floor"; "rem"; "mod"; "wrap_add"; "wrap_sub"; "wrap_mul" ]
  @ List.map (fun n -> s n [ I64; I64 ] Bool) [ "eq"; "ne"; "lt"; "le"; "gt"; "ge" ]
  @ [ s "neg" [ I64 ] I64; s "and" [ Bool; Bool ] Bool; s "or" [ Bool; Bool ] Bool;
      s "not" [ Bool ] Bool; s "print" [ Str ] Void; s "print_i64" [ I64 ] Void;
      s "print_bool" [ Bool ] Void; s "exit" [ I64 ] Void ]

let type_names = [ "i64"; "bool"; "str" ]
let future_words =
  [ "for"; "loop"; "do"; "until"; "repeat"; "foreach"; "switch"; "match"; "case"; "select";
    "elif"; "elsif"; "elseif" ]

let reserved = List.map fst builtins @ type_names @ future_words

(* The reserved_name entry for a reserved [name]. *)
let reserved_key name =
  if List.mem name type_names then "reserved_name.type"
  else if List.mem name future_words then "reserved_name.future"
  else "reserved_name.builtin"

let type_of_name = function "i64" -> I64 | "bool" -> Bool | n -> Unknown n

(* SPEC section 8: tie-break order for errors at the same position. *)
let priority =
  [ "unreachable_code"; "unknown_name"; "reserved_name"; "shadowing"; "unknown_type";
    "wrong_arity"; "not_assignable"; "void_value"; "unused_result"; "type_mismatch" ]

(* MESSAGES.md: suggestions for calls. *)
let aliases =
  [ ([ "println"; "printf"; "puts"; "echo"; "write"; "console_log" ], "print");
    ([ "print_int"; "print_num"; "print_number"; "print_integer" ], "print_i64");
    ([ "plus" ], "add"); ([ "minus"; "subtract" ], "sub"); ([ "times"; "multiply" ], "mul");
    ([ "div"; "divide" ], "div_trunc"); ([ "modulo" ], "mod");
    ([ "equals"; "equal"; "is_equal" ], "eq"); ([ "less"; "less_than" ], "lt");
    ([ "greater"; "greater_than" ], "gt"); ([ "negate" ], "neg"); ([ "quit" ], "exit") ]

let levenshtein a b =
  let la = String.length a and lb = String.length b in
  let prev = Array.init (lb + 1) Fun.id in
  for i = 1 to la do
    let diag = ref prev.(0) in
    prev.(0) <- i;
    for j = 1 to lb do
      let old = prev.(j) in
      let cost = if a.[i - 1] = b.[j - 1] then 0 else 1 in
      prev.(j) <- min (min (prev.(j) + 1) (prev.(j - 1) + 1)) (!diag + cost);
      diag := old
    done
  done;
  prev.(lb)

(* Closest candidate within distance 2; ties go to the first in byte order. *)
let suggest name candidates =
  let best =
    List.fold_left
      (fun best c ->
        let d = levenshtein name c in
        match best with
        | Some (bd, _) when bd <= d -> best
        | _ when d <= 2 -> Some (d, c)
        | _ -> best)
      None (List.sort_uniq compare candidates)
  in
  Option.map snd best

type kind = Param | Let | Var

let kind_word = function Param -> "parameter" | Let | Var -> "variable"

type local = {
  lname : string;
  lkind : kind;
  lty : ty;
  ltext : string;  (* the type as written *)
  lpos : pos;
  mutable read : bool;
  mutable assigned : bool;
}

(* Where a value is used, which decides the type_mismatch entry. *)
type context =
  | Argument of string * int * ty * signature  (* callee, ${i}, parameter type *)
  | Initializer of string * ty
  | Assignment of string * ty
  | Return_value of ty
  | Condition of string
  | Discarded
  | Any  (* checked only for errors inside it *)

let before (a : pos) (b : pos) = compare (a.line, a.col) (b.line, b.col) < 0

(* All declarations of a function in source order: (name, position). *)
let declarations (f : func) =
  let acc = ref (List.rev_map (fun p -> (p.pname, p.ppos)) f.params) in
  let rec block b = List.iter stmt b.stmts
  and stmt = function
    | Decl d -> acc := (d.name, d.npos) :: !acc
    | If i -> if_ i
    | While (_, _, b) -> block b
    | _ -> ()
  and if_ i =
    block i.then_;
    match i.else_ with None -> () | Some (Else_block b) -> block b | Some (Else_if i) -> if_ i
  in
  block f.body;
  List.rev !acc

let check (src_end : pos) (funcs : func list) : unit =
  (* 1. Function names. *)
  let sigs : (string, signature * func) Hashtbl.t = Hashtbl.create 16 in
  List.iter
    (fun f ->
      let nv = [ ("name", f.fname); ("kind", "function") ] in
      if List.mem f.fname reserved then fail (reserved_key f.fname) f.fpos nv;
      (match Hashtbl.find_opt sigs f.fname with
       | Some (_, first) ->
         fail "duplicate_function" f.fpos
           [ ("name", f.fname); ("line", string_of_int first.fpos.line) ]
       | None -> ());
      let text =
        Printf.sprintf "`%s(%s)%s`" f.fname
          (String.concat ", " (List.map (fun p -> p.pname ^ ": " ^ p.pty) f.params))
          (match f.ret with None -> "" | Some (t, _) -> ": " ^ t)
      in
      let sg =
        { sparams = List.map (fun p -> type_of_name p.pty) f.params;
          sret = (match f.ret with None -> Void | Some (n, _) -> type_of_name n);
          stext = text }
      in
      Hashtbl.replace sigs f.fname (sg, f))
    funcs;
  let is_function name = Hashtbl.mem sigs name || List.mem_assoc name builtins in
  let function_names = List.map fst builtins @ List.map (fun f -> f.fname) funcs in
  let edges = ref [] in (* calls between user functions: caller, callee, pos *)

  (* 2. Each function. *)
  let check_function (f : func) =
    let fn = ("fn", f.fname) in
    let all_decls = declarations f in
    let first_decl name = List.assoc_opt name all_decls in
    (* The errors of the statement being checked; [flush] reports the one
       at the smallest position, ties broken by [priority]. *)
    let pending = ref [] in
    let report key p vars = pending := (key, p, vars) :: !pending in
    let flush () =
      let rank key =
        let code = code_of_key key in
        let rec index i = function [] -> i | c :: rest -> if c = code then i else index (i + 1) rest in
        index 0 priority
      in
      let key (k, (p : pos), _) = (p.line, p.col, rank k) in
      match List.stable_sort (fun a b -> compare (key a) (key b)) (List.rev !pending) with
      | (k, p, vars) :: _ -> fail k p vars
      | [] -> ()
    in
    let declared : (string, pos) Hashtbl.t = Hashtbl.create 16 in
    let ended : (pos, unit) Hashtbl.t = Hashtbl.create 16 in
    let locals = ref [] in (* every declaration, newest first *)
    let declare ~report name p kind tname tpos =
      let nv = [ ("name", name); ("kind", kind_word kind) ] in
      if List.mem name reserved then report (reserved_key name) p nv
      else begin
        match Hashtbl.find_opt sigs name, Hashtbl.find_opt declared name with
        | Some (_, g), _ ->
          report "shadowing.function" p [ ("name", name); ("line", string_of_int g.fpos.line) ]
        | None, Some q -> report "shadowing.local" p [ ("name", name); ("line", string_of_int q.line) ]
        | None, None -> ()
      end;
      if not (Hashtbl.mem declared name) then Hashtbl.replace declared name p;
      let ty = type_of_name tname in
      if is_unknown ty then report "unknown_type" tpos [ ("name", tname) ];
      let l = { lname = name; lkind = kind; lty = ty; ltext = tname; lpos = p; read = false; assigned = false } in
      locals := l :: !locals;
      l
    in
    (* scope: visible locals, innermost first *)
    let lookup scope name = List.find_opt (fun l -> l.lname = name) scope in

    (* The name declared by the let/var whose initializer is being checked. *)
    let own_decl = ref None in
    (* A name used as a value or assigned to that is not visible. *)
    let unknown_value scope name p ~assign =
      let nv = [ ("name", name) ] in
      let decl_line q = ("line", string_of_int q.line) :: nv in
      if (not assign) && is_function name then report "unknown_name.function_as_value" p nv
      else if (not assign) && !own_decl = Some name then report "unknown_name.own_declaration" p nv
      else
        match first_decl name with
        | Some q when before p q -> report "unknown_name.before_declaration" p (decl_line q)
        | Some q when Hashtbl.mem ended q -> report "unknown_name.out_of_scope" p (decl_line q)
        | _ -> (
          match suggest name (List.map (fun l -> l.lname) scope) with
          | Some s -> report "unknown_name.suggest" p (("s", s) :: nv)
          | None -> report (if assign then "unknown_name.assign_target" else "unknown_name.value") p nv)
    in
    let unknown_call name p =
      let nv = [ ("name", name) ] in
      if first_decl name <> None then report "unknown_name.call_variable" p nv
      else
        let s =
          match List.find_opt (fun (names, _) -> List.mem name names) aliases with
          | Some (_, target) -> Some target
          | None -> suggest name function_names
        in
        match s with
        | Some s -> report "unknown_name.call_suggest" p (("s", s) :: nv)
        | None -> report "unknown_name.call" p nv
    in

    let rec expr scope e : ty =
      match e with
      | Int _ -> I64
      | Bool _ -> Bool
      | Str _ -> Str
      | Var (name, p) -> (
        match lookup scope name with
        | Some l -> l.read <- true; l.lty
        | None -> unknown_value scope name p ~assign:false; Unknown "")
      | Call c -> call scope c
    and call scope c : ty =
      let sg =
        if lookup scope c.callee <> None then None
        else
          match Hashtbl.find_opt sigs c.callee with
          | Some (sg, _) -> edges := (f.fname, c.callee, c.cpos) :: !edges; Some sg
          | None -> List.assoc_opt c.callee builtins
      in
      match sg with
      | None ->
        (* Every error inside the arguments lies after the name. *)
        unknown_call c.callee c.cpos;
        Unknown ""
      | Some sg ->
        let n = List.length sg.sparams and m = List.length c.args in
        if n <> m then
          report "wrong_arity" c.cpos
            [ ("name", c.callee); ("args_n", count n); ("args_m", count m); ("signature", sg.stext) ]
        else
          List.iteri
            (fun i (pt, a) -> value scope a (Argument (c.callee, i + 1, pt, sg)))
            (List.combine sg.sparams c.args);
        sg.sret
    (* An expression used where a value is needed. *)
    and value scope e ctx =
      let t = expr scope e in
      let p = expr_pos e in
      let actual = ("actual", show t) in
      match (t, e) with
      | Void, Call c ->
        report (if ctx = Discarded then "void_value.discard" else "void_value") p [ ("name", c.callee) ]
      | _ -> (
        match ctx with
        | Argument (name, i, pt, sg) when not (compatible pt t) ->
          if name = "print" then report "type_mismatch.print_argument" p [ actual ]
          else
            let vars =
              [ ("i", string_of_int i); ("name", name); ("expected", show pt); ("signature", sg.stext) ]
            in
            if t = Str then report "type_mismatch.string_argument" p vars
            else report "type_mismatch.argument" p (actual :: vars)
        | Argument _ -> ()
        | _ when t = Str -> report "type_mismatch.string" p []
        | Initializer (name, want) when not (compatible want t) ->
          report "type_mismatch.declaration" p [ ("name", name); ("type", show want); actual ]
        | Assignment (name, want) when not (compatible want t) ->
          report "type_mismatch.assignment" p [ ("name", name); ("type", show want); actual ]
        | Return_value want when not (compatible want t) ->
          report "type_mismatch.return_value" p [ fn; ("type", show want); actual ]
        | Condition kw when not (compatible Bool t) ->
          report "type_mismatch.condition" p [ ("kw", kw); actual ]
        | _ -> ())
    in

    let ret_ty = match f.ret with None -> Void | Some (n, _) -> type_of_name n in

    (* Checks one statement (for if/while: keyword and condition, then the
       inner statements as statements of their own). Returns whether it
       always returns, and the new scope. *)
    let rec stmt scope s : bool * local list =
      match s with
      | Decl d ->
        let l = declare ~report d.name d.npos (if d.mutable_ then Var else Let) d.ty d.tpos in
        own_decl := Some d.name;
        value scope d.init (Initializer (d.name, l.lty));
        own_decl := None;
        flush ();
        (false, l :: scope)
      | Assign (name, p, e) ->
        let nv = [ ("name", name) ] in
        (match lookup scope name with
         | Some ({ lkind = Var; _ } as l) ->
           value scope e (Assignment (name, l.lty));
           l.assigned <- true
         | Some ({ lkind = Let; _ } as l) ->
           report "not_assignable.let" p
             (("line", string_of_int l.lpos.line) :: ("t", l.ltext) :: nv);
           value scope e Any
         | Some l ->
           report "not_assignable.parameter" p (("t", l.ltext) :: nv);
           value scope e Any
         | None when is_function name ->
           report "not_assignable.function" p nv;
           value scope e Any
         | None ->
           unknown_value scope name p ~assign:true;
           value scope e Any);
        flush ();
        (false, scope)
      | Discard (_, e) -> value scope e Discarded; flush (); (false, scope)
      | If i -> (if_ scope i, scope)
      | While (_, cond, body) ->
        value scope cond (Condition "while");
        flush ();
        ignore (block scope body);
        (false, scope)
      | Return (p, e) ->
        (match (e, ret_ty) with
         | None, Void -> ()
         | None, t -> report "type_mismatch.return_missing" p [ fn; ("type", show t) ]
         | Some e, Void ->
           report "type_mismatch.return_extra" p [ fn ];
           value scope e Any
         | Some e, t -> value scope e (Return_value t));
        flush ();
        (true, scope)
      | Call_stmt c ->
        if call scope c <> Void then report "unused_result" c.cpos [ ("name", c.callee) ];
        flush ();
        (false, scope)
    and if_ scope i =
      value scope i.cond (Condition "if");
      flush ();
      let t = block scope i.then_ in
      match i.else_ with
      | None -> false
      | Some (Else_block b) -> block scope b && t
      | Some (Else_if i2) -> if_ scope i2 && t
    and block outer b =
      let rec go scope returned = function
        | [] -> (returned, scope)
        | s :: rest ->
          pending := [];
          if returned then report "unreachable_code" (stmt_pos s) [];
          let r, scope = stmt scope s in
          go scope r rest
      in
      let returned, inner = go outer false b.stmts in
      (* The locals of this block are now out of scope. *)
      List.iter (fun l -> if not (List.memq l outer) then Hashtbl.replace ended l.lpos ()) inner;
      returned
    in

    (* The signature, left to right; its errors are reported immediately. *)
    let now key p vars = fail key p vars in
    let scope =
      List.fold_left
        (fun scope p -> declare ~report:now p.pname p.ppos Param p.pty p.ptpos :: scope)
        [] f.params
    in
    (match f.ret with
     | Some (n, p) when is_unknown (type_of_name n) -> fail "unknown_type" p [ ("name", n) ]
     | _ -> ());
    let returns = block scope f.body in
    List.iter
      (fun l ->
        let nv = [ ("name", l.lname) ] in
        if not l.read then
          fail
            (if l.lkind = Param then "unused_variable.parameter"
             else if l.assigned then "unused_variable.write_only"
             else "unused_variable.local")
            l.lpos nv;
        if l.lkind = Var && not l.assigned then fail "var_never_assigned" l.lpos (("t", l.ltext) :: nv))
      (List.rev !locals);
    if f.ret <> None && not returns then
      fail "missing_return" f.body.close [ fn; ("type", show ret_ty) ]
  in
  List.iter check_function funcs;

  (* 3. main *)
  (match List.find_opt (fun f -> f.fname = "main") funcs with
   | None -> fail "missing_main" src_end []
   | Some f ->
     if f.params <> [] then fail "bad_main.parameters" f.fpos [];
     if f.ret <> None then fail "bad_main.result" f.fpos []);

  (* 4. recursion: the first call in source order that lies on a cycle *)
  let edges = List.rev !edges in
  let reaches from target =
    let seen = Hashtbl.create 16 in
    let rec go n =
      n = target
      || (not (Hashtbl.mem seen n))
         && begin
           Hashtbl.replace seen n ();
           List.exists (fun (a, b, _) -> a = n && go b) edges
         end
    in
    go from
  in
  match List.find_opt (fun (caller, callee, _) -> reaches callee caller) edges with
  | Some (caller, callee, p) when caller = callee -> fail "recursion.self" p [ ("fn", caller) ]
  | Some (caller, callee, p) -> fail "recursion.cycle" p [ ("fn", caller); ("callee", callee) ]
  | None -> ()
