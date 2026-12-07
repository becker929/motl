(* SPEC sections 5-12: every checking rule, in the order of SPEC section
   11.1, with the MESSAGES.md section 7 text for each error. The checker
   annotates the syntax tree (types, resolved names) for the emitter. *)

open Diag
open Ast
open Ty
module B = Builtins

type err = string * pos * (string * string) list

(* SPEC section 11.1 step 7.2: the tie-break for errors at one position. *)
let priority =
  [ "unreachable_code"; "break_outside"; "unknown_name"; "unknown_module"; "not_public"; "unknown_field";
    "unknown_variant"; "reserved_name"; "unknown_word"; "shadowing"; "unknown_type"; "bad_array_size"; "slice_position";
    "handle_in_value"; "wrong_arity"; "wrong_label"; "not_callable"; "not_indexable"; "mode_mismatch"; "not_a_place";
    "not_assignable"; "exclusive_access"; "handle_copy"; "unhandled_error"; "bad_else"; "void_value";
    "unused_result"; "no_type_context"; "array_length"; "missing_field"; "duplicate_field"; "field_order";
    "bad_conversion"; "literal_range"; "type_mismatch" ]

let rank key =
  let code = code_of_key key in
  let rec index i = function [] -> i | c :: rest -> if c = code then i else index (i + 1) rest in
  index 0 priority

(* The error to report among [errs] (in the order found): the smallest
   position, then the priority list. *)
let pick (errs : err list) : err option =
  let key (k, (p : pos), _) = (p.line, p.col, rank k) in
  match List.stable_sort (fun a b -> compare (key a) (key b)) errs with e :: _ -> Some e | [] -> None

let raise_first errs = match pick errs with Some (k, p, v) -> fail k p v | None -> ()

(* Runs [f] with a collector and raises its first error. *)
let collect f =
  let errs = ref [] in
  let r = f (fun e -> errs := e :: !errs) in
  raise_first (List.rev !errs);
  r

(* The errors of the statement being checked. *)
let pending : err list ref = ref []
let report (e : err) = pending := e :: !pending
let flush () =
  let errs = List.rev !pending in
  pending := [];
  raise_first errs

let prog : Prog.t ref =
  ref { Prog.modules = []; single = true; structs = Hashtbl.create 1; enums = Hashtbl.create 1; tests = [] }

let cur : Prog.modinfo option ref = ref None
let m () = match !cur with Some m -> m | None -> failwith "no module"

let enter (mi : Prog.modinfo) =
  cur := Some mi;
  Diag.current_file := mi.file;
  Ty.current_module := mi.mpath

(* Use names that some item of the module was mentioned through. *)
let used_uses : (string * string, unit) Hashtbl.t = Hashtbl.create 16

let use_target name =
  List.find_map (fun (u, path, _) -> if u = name then Some path else None) (m ()).use_names

let mark_used u = Hashtbl.replace used_uses ((m ()).mpath, u) ()
let local_item name = Hashtbl.find_opt (m ()).items name

let fields_of r = match Hashtbl.find_opt !prog.structs r with Some f -> f | None -> []
let variants_of r = match Hashtbl.find_opt !prog.enums r with Some v -> v | None -> []

let modules_text () =
  if !prog.single then ""
  else "The modules are " ^ and_list (List.map (fun (mi : Prog.modinfo) -> mi.mpath) !prog.modules) ^ "."

let unknown_module_err name p : err =
  if !prog.single then ("unknown_module.single_file", p, [])
  else ("unknown_module", p, [ ("module", name); ("modules", modules_text ()) ])

(* ------------------------------------------------------------------ types *)

let foreign_types =
  [ "int"; "long"; "short"; "char"; "byte"; "float"; "double"; "string"; "str"; "usize"; "isize"; "size_t";
    "uint"; "int64"; "uint64"; "boolean" ]

let suggest_types =
  [ "i8"; "i16"; "i32"; "i64"; "u8"; "u16"; "u32"; "u64"; "f32"; "f64"; "bool"; "file"; "listener"; "connection";
    "io_error"; "file_error"; "net_error"; "format_error" ]

let unknown_type_err name p : err =
  if List.mem name foreign_types then ("unknown_type.foreign", p, [ ("name", name) ])
  else
    let own =
      Hashtbl.fold (fun n it acc -> match it with Prog.St _ | Prog.En _ -> n :: acc | _ -> acc) (m ()).items []
    in
    match Str_util.suggest name (suggest_types @ own) with
    | Some s -> ("unknown_type.suggest", p, [ ("name", name); ("s", s) ])
    | None -> ("unknown_type", p, [ ("name", name) ])

let size_of text = match Parser.int_value text with Some v -> v | None -> 0L

let handle_err (te : texpr) t example : err =
  ("handle_in_value", te.tpos, [ ("type", show t); ("type_bare", bare t); ("example", example) ])

(* A type as written. [slice_ok]: a parameter's type, where a slice is
   legal at the top. A handle at the top is checked by the caller. *)
let rec resolve_type (report : err -> unit) ?(slice_ok = false) ?(example = "name") ?(unknown = false) (te : texpr) : ty =
  let resolve_type r ?(slice_ok = false) ?(example = example) te = resolve_type r ~slice_ok ~example ~unknown te in
  let resolve_elem r ex te = resolve_elem r ex ~unknown te in
  let poison () = if unknown then Unknown te.ttext else Poison in
  match te.t with
  | T_name n -> (
    match builtin_type n with
    | Some t -> t
    | None -> (
      match local_item n with
      | Some (Prog.St _) -> Struct { tmod = (m ()).mpath; tname = n }
      | Some (Prog.En _) -> Enum { tmod = (m ()).mpath; tname = n }
      | _ -> report (unknown_type_err n te.tpos); poison ()))
  | T_qual (u, n, np) -> (
    match use_target u with
    | None -> report (unknown_module_err u te.tpos); Poison
    | Some path -> (
      mark_used u;
      match Prog.item !prog path n with
      | Some ((Prog.St _ | Prog.En _) as it) when not (Prog.item_pub it) ->
        report ("not_public", np, [ ("module", u); ("name", n) ]);
        Poison
      | Some (Prog.St _) -> Struct { tmod = path; tname = n }
      | Some (Prog.En _) -> Enum { tmod = path; tname = n }
      | _ -> report (unknown_type_err te.ttext te.tpos); Poison))
  | T_array (text, ip, elem) ->
    let n = size_of text in
    let ok = Int64.unsigned_compare n 1L >= 0 && Int64.unsigned_compare n 4294967295L <= 0 in
    if not ok then report ("bad_array_size", ip, [ ("text", text) ]);
    let el = resolve_elem report example elem in
    if ok && el <> Poison then Array (n, el) else Poison
  | T_slice elem ->
    if not slice_ok then report ("slice_position.type", te.tpos, []);
    let el = resolve_elem report example elem in
    if el = Poison then Poison else Slice el
  | T_opt inner -> (
    let it = resolve_type report ~example inner in
    match it with
    | Opt _ -> report ("unknown_type.nested_optional", inner.tpos, [ ("type", show it) ]); Poison
    | Handle _ -> report (handle_err inner it example); Poison
    | Poison | Slice _ -> Poison
    | _ -> Opt it)

and resolve_elem report example ?(unknown = false) elem =
  let t = resolve_type report ~example ~unknown elem in
  match t with Handle _ -> report (handle_err elem t example); Poison | _ -> t

(* A value position (let, field, constant): no handle at the top. *)
let resolve_value_type report ~example te =
  let t = resolve_type report ~example te in
  match t with Handle _ -> report (handle_err te t example); Poison | _ -> t

(* --------------------------------------------------------------- literals *)

type literal = L_int of bool * string | L_float of bool * string

let lit_of (e : expr) : literal option =
  match e.e with
  | E_int t -> Some (L_int (false, t))
  | E_float t -> Some (L_float (false, t))
  | E_call ({ root = "negate"; parts = []; _ }, _, [ { mode = M_let; value = { e = E_int t; _ }; _ } ]) ->
    Some (L_int (true, t))
  | E_call ({ root = "negate"; parts = []; _ }, _, [ { mode = M_let; value = { e = E_float t; _ }; _ } ]) ->
    Some (L_float (true, t))
  | _ -> None

(* SPEC 5.2: an operation whose arguments are all literals or such
   operations is untyped, like a literal. Its leftmost literal gives the
   default type. *)
let rec untyped_lit (e : expr) : literal option =
  match lit_of e with
  | Some l -> Some l
  | None -> (
    match e.e with
    | E_call ({ root; parts = []; _ }, _, (_ :: _ as args))
      when (match Builtins.find root with Some (Builtins.Shared (_, _, Builtins.R_same)) -> true | _ -> false)
           && List.for_all (fun (a : arg) -> a.mode = M_let && untyped_lit a.value <> None) args ->
      untyped_lit (List.hd args).value
    | _ -> None)

let lit_value neg text : lit = { neg; mag = size_of text }

(* A literal meeting [expected] (SPEC section 5.2). *)
let type_literal (e : expr) (l : literal) (expected : ty option) : ty =
  let text = e.etext in
  let t =
    match (l, expected) with
    | _, Some Poison -> Poison
    | L_int (neg, digits), (Some (Int _) | None) ->
      let t = match expected with Some t -> t | None -> Int I64 in
      let k = match t with Int k -> k | _ -> I64 in
      if not (lit_fits (lit_value neg digits) k) then
        report ("literal_range", e.epos, [ ("text", text); ("type", show t); ("range", range_text t) ]);
      t
    | L_int _, Some (Float _ as f) ->
      report ("type_mismatch.int_for_float", e.epos, [ ("text", text); ("expected", show f); ("expected_bare", bare f) ]);
      Poison
    | L_int _, Some _ -> Lit_int
    | L_float (_, digits), (Some (Float _) | None) ->
      let t = match expected with Some t -> t | None -> Float F64 in
      let k = match t with Float k -> k | _ -> F64 in
      if float_overflows digits k then
        report ("literal_range", e.epos, [ ("text", text); ("type", show t); ("range", range_text t) ]);
      t
    | L_float _, Some (Int _ as i) ->
      report ("type_mismatch.float_for_int", e.epos, [ ("text", text); ("expected", show i); ("expected_bare", bare i) ]);
      Poison
    | L_float _, Some _ -> Lit_float
  in
  (* the inner literal of neg(literal) shares the type *)
  (match e.e with E_call (_, _, [ a ]) -> a.value.ety <- t | _ -> ());
  e.ety <- t;
  t

(* -------------------------------------------------------------- functions *)

type fenv = {
  ret : ty;
  fails : ty option;
  fn_name : string;          (* ${fn} *)
  fkey : string * string;    (* the caller in the call graph *)
  all_decls : (string * pos) list;  (* parameters, lets and vars, in source order *)
  declared : (string, pos) Hashtbl.t;
  ended : (pos, unit) Hashtbl.t;
  mutable locals : local list;      (* newest first *)
  mutable loop_depth : int;
  mutable own_decl : string option;
}

(* The call graph: (caller, callee, position, file), in check order. *)
let edges : ((string * string) * (string * string) * pos * string * int) list ref = ref []

(* The index of the function or test being checked, in check order. *)
let fn_counter = ref 0

let empty_env () =
  { ret = Void; fails = None; fn_name = ""; fkey = ("", ""); all_decls = []; declared = Hashtbl.create 1;
    ended = Hashtbl.create 1; locals = []; loop_depth = 0; own_decl = None }

let lookup scope name = List.find_opt (fun l -> l.lname = name) scope
let first_decl env name = List.assoc_opt name env.all_decls

let is_function name =
  B.is_builtin name || match local_item name with Some (Prog.Fn _) -> true | _ -> false

let kind_word = function L_param _ -> "parameter" | _ -> "variable"

let declare env ~report name (p : pos) kind lty ltext : local =
  let nv = [ ("name", name); ("kind", kind_word kind) ] in
  (match B.reserved_key name with Some k -> report (k, p, nv) | None -> ());
  (match Words.check name with Some (k, vars) -> report (k, p, vars) | None -> ());
  (match local_item name with
   | Some it ->
     report
       ( "shadowing.function", p,
         [ ("name", name); ("kind", Prog.item_kind it); ("line", string_of_int (Prog.item_pos it).line) ] )
   | None ->
     if use_target name <> None then report ("shadowing.module", p, [ ("name", name) ])
     else
       match Hashtbl.find_opt env.declared name with
       | Some q -> report ("shadowing.local", p, [ ("name", name); ("line", string_of_int q.line) ])
       | None -> ());
  if not (Hashtbl.mem env.declared name) then Hashtbl.replace env.declared name p;
  let l = { lname = name; lty; lkind = kind; ltext; lpos = p; read = false; assigned = false } in
  env.locals <- l :: env.locals;
  l

(* A name used as a value or assigned to that is not visible. *)
let unknown_value env scope name (p : pos) ~assign =
  let nv = [ ("name", name) ] in
  let decl_line (q : pos) = ("line", string_of_int q.line) :: nv in
  if (not assign) && is_function name then report ("unknown_name.function_as_value", p, nv)
  else if (not assign) && env.own_decl = Some name then report ("unknown_name.own_declaration", p, nv)
  else
    match first_decl env name with
    | Some q when before p q -> report ("unknown_name.before_declaration", p, decl_line q)
    | Some q when Hashtbl.mem env.ended q -> report ("unknown_name.out_of_scope", p, decl_line q)
    | _ -> (
      match Str_util.suggest name (List.map (fun l -> l.lname) scope) with
      | Some s -> report ("unknown_name.suggest", p, ("s", s) :: nv)
      | None -> report ((if assign then "unknown_name.assign_target" else "unknown_name.value"), p, nv))

let aliases =
  [ ([ "println"; "printf"; "puts"; "echo"; "write"; "console_log" ], "print");
    ([ "print_int"; "print_num"; "print_number"; "print_integer" ], "print_i64");
    ([ "print_uint"; "print_unsigned" ], "print_u64");
    ([ "len"; "size"; "count" ], "length");
    ([ "assert"; "check" ], "expect");
    ([ "assert_eq"; "assert_equal"; "check_eq"; "expect_eq" ], "expect_equal");
    ([ "plus" ], "add"); ([ "minus"; "sub" ], "subtract"); ([ "times"; "mul" ], "multiply");
    ([ "div"; "div_trunc" ], "divide_truncate"); ([ "div_floor" ], "divide_floor");
    ([ "rem" ], "remainder"); ([ "mod" ], "modulo");
    ([ "equals"; "eq"; "is_equal" ], "equal"); ([ "ne" ], "not_equal");
    ([ "lt"; "less_than" ], "less"); ([ "le" ], "less_or_equal");
    ([ "gt"; "greater_than" ], "greater"); ([ "ge" ], "greater_or_equal");
    ([ "neg" ], "negate"); ([ "shl" ], "shift_left"); ([ "shr" ], "shift_right");
    ([ "fma" ], "fused_multiply_add"); ([ "swap_elems" ], "swap_elements"); ([ "quit" ], "exit") ]

let unknown_call env name (p : pos) =
  let nv = [ ("name", name) ] in
  if first_decl env name <> None then report ("unknown_name.call_variable", p, nv)
  else
    let s =
      match List.find_opt (fun (names, _) -> List.mem name names) aliases with
      | Some (_, target) -> Some target
      | None ->
        let own = Hashtbl.fold (fun n it acc -> match it with Prog.Fn _ -> n :: acc | _ -> acc) (m ()).items [] in
        Str_util.suggest name (B.names @ own)
    in
    match s with
    | Some s -> report ("unknown_name.call_suggest", p, ("s", s) :: nv)
    | None -> report ("unknown_name.call", p, nv)

(* An item of the module a use name names, for `module.item`. *)
let module_item u (n : string) (np : pos) : (string * Prog.item_info) option =
  match use_target u with
  | None -> None
  | Some path -> (
    mark_used u;
    match Prog.item !prog path n with
    | None ->
      let pubs =
        match Prog.find_module !prog path with
        | Some mi -> Hashtbl.fold (fun k it acc -> if Prog.item_pub it then k :: acc else acc) mi.items []
        | None -> []
      in
      (match Str_util.suggest n pubs with
       | Some s -> report ("unknown_name.in_module_suggest", np, [ ("module", u); ("name", n); ("s", s) ])
       | None -> report ("unknown_name.in_module", np, [ ("module", u); ("name", n) ]));
      None
    | Some it when not (Prog.item_pub it) ->
      report ("not_public", np, [ ("module", u); ("name", n) ]);
      None
    | Some it -> Some (path, it))

let fields_text r = and_list (List.map fst (fields_of r))

(* The signature text of a user function, as seen from this module. *)
let sig_text (sg : fsig) = B.signature_text sg.sname sg.sparams sg.sret sg.sfails

type pctx = P_value | P_arg | P_target

type fctx = Nested | Top_no_else | Top_else

(* Where a value meets a declared type. *)
type ctx =
  | C_decl of string
  | C_assign of string
  | C_arg of string * int * string  (* callee, ${i}, signature *)
  | C_return
  | C_cond of string
  | C_fail
  | C_discard

let rec compat a b =
  match (a, b) with
  | Poison, _ | _, Poison | Unknown _, _ | _, Unknown _ -> true
  | Array (n, x), Array (k, y) -> n = k && compat x y
  | Slice x, Slice y | Opt x, Opt y -> compat x y
  | _ -> a = b

let fits t target = widens t target || compat t target

let call_name (e : expr) = match e.e with E_call (p, _, _) | E_struct (p, _, _, _) -> p.ptext | _ -> e.etext

(* A value of type [t] meets [target] in [ctx]. *)
let check_value env ctx (e : expr) (t : ty) (target : ty) =
  if t = Poison || target = Poison then ()
  else if t = Void then
    report ((if ctx = C_discard then "void_value.discard" else "void_value"), e.epos, [ ("name", call_name e) ])
  else if t = Str_lit then (
    match ctx with
    | C_arg ("print", _, _) -> ()
    | C_arg (name, i, _) ->
      report ("type_mismatch.string_argument", e.epos, [ ("i", string_of_int i); ("name", name); ("expected", show target) ])
    | _ -> report ("type_mismatch.string", e.epos, []))
  else if fits t target then ()
  else if is_numeric t && is_numeric target then
    report ("type_mismatch.widening", e.epos, [ ("expected", show target); ("expected_bare", bare target); ("actual", show t) ])
  else
    let actual = ("actual", show t) in
    match ctx with
    | C_decl n -> report ("type_mismatch.declaration", e.epos, [ ("name", n); ("type", show target); actual ])
    | C_assign n -> report ("type_mismatch.assignment", e.epos, [ ("name", n); ("type", show target); actual ])
    | C_arg (name, i, sg) ->
      report
        ( "type_mismatch.argument", e.epos,
          [ ("i", string_of_int i); ("name", name); ("expected", show target); actual; ("signature", sg) ] )
    | C_return -> report ("type_mismatch.return_value", e.epos, [ ("fn", env.fn_name); ("type", show target); actual ])
    | C_cond kw -> report ("type_mismatch.condition", e.epos, [ ("kw", kw); actual ])
    | C_fail ->
      report
        ( "type_mismatch.fail_value", e.epos,
          [ ("fn", env.fn_name); ("type", show target); ("type_bare", bare target); actual ] )
    | C_discard -> ()

let is_noncomparable = function Array _ | Struct _ | Opt _ | Slice _ -> true | _ -> false

(* The error type of a call to a function that fails, found without
   reporting anything. *)
let callee_fails scope (e : expr) : ty option =
  match e.e with
  | E_call (p, _, _) -> (
    match p.parts with
    | [] when lookup scope p.root = None -> (
      match local_item p.root with
      | Some (Prog.Fn { sg; _ }) -> sg.sfails
      | Some _ -> None
      | None -> ( match B.find p.root with Some (B.Fixed (_, _, f)) -> f | _ -> None))
    | [ P_field (n, _) ] when lookup scope p.root = None -> (
      match use_target p.root with
      | Some path -> (
        match Prog.item !prog path n with Some (Prog.Fn { sg; f }) when f.fpub -> sg.sfails | _ -> None)
      | None -> None)
    | _ -> None)
  | _ -> None

(* none, fill(...) and array literals take their type from the context (SPEC 5.2) *)
let needs_context (e : expr) =
  match e.e with
  | E_none | E_array _ -> true
  | E_call ({ root = "fill"; parts = []; _ }, _, _) -> true
  | _ -> false

(* SPEC 8.2: a call whose name names a struct is a struct literal, and so,
   for its not_struct error, is one whose name is a built-in type or a
   choice. Such a call becomes an E_struct, its labels the field names. *)
(* SPEC section 6: the operations, which take no labels *)
let operations =
  [ "add"; "subtract"; "multiply"; "divide"; "divide_truncate"; "divide_floor"; "remainder"; "modulo"; "wrap_add";
    "wrap_subtract"; "wrap_multiply"; "negate"; "bit_and"; "bit_or"; "bit_exclusive_or"; "bit_not"; "shift_left";
    "shift_right"; "fused_multiply_add"; "equal"; "not_equal"; "less"; "less_or_equal"; "greater";
    "greater_or_equal"; "and"; "or"; "not" ]

(* SPEC 8.1: an argument that is just a variable's name *)
let bare_name (e : expr) = match e.e with E_path { root; parts = []; _ } -> Some root | _ -> None

let struct_call scope (e : expr) =
  match e.e with
  | E_call (p, lp, args) ->
    let is_struct =
      match p.parts with
      | [] when lookup scope p.root = None -> (
        match local_item p.root with
        | Some (Prog.St _ | Prog.En _) -> true
        | Some _ -> false
        | None -> List.mem p.root suggest_types && not (B.is_builtin p.root))
      | [ P_field (n, _) ] when lookup scope p.root = None -> (
        match use_target p.root with
        | Some path -> ( match Prog.item !prog path n with Some (Prog.St _ | Prog.En _) -> true | _ -> false)
        | None -> false)
      | _ -> false
    in
    if is_struct then
      e.e <-
        E_struct
          ( p, lp,
            List.map
              (fun (a : arg) ->
                (* a value that is just a variable named like its field needs no label *)
                let fname =
                  if a.label <> "" then a.label
                  else
                    match bare_name a.value with
                    | Some n -> n
                    | None ->
                      report ("wrong_label.field", a.label_pos, [ ("struct", p.ptext) ]);
                      ""
                in
                { fname; fpos = a.label_pos; fvalue = a.value; fmode = a.mode; fmpos = a.mpos })
              args,
            e.eclose );
    is_struct
  | _ -> false

let rec infer env scope ?(fctx = Nested) ?(pctx = P_value) (e : expr) (expected : ty option) : ty =
  let t = infer_ env scope fctx pctx e expected in
  let t = match t with Unknown _ -> Poison | t -> t in
  e.ety <- t;
  t

and infer_ env scope fctx pctx (e : expr) expected : ty =
  match lit_of e with
  | Some l -> type_literal e l expected
  | None -> (
    match e.e with
    | E_int _ | E_float _ -> Poison (* handled above *)
    | E_str _ -> Str_lit
    | E_bool _ -> Bool
    | E_none -> (
      match expected with
      | Some (Opt _ as t) -> t
      | Some Poison -> Poison
      | Some _ -> Opt Poison
      | None -> report ("no_type_context", e.epos, [ ("what", "`none`") ]); Poison)
    | E_some v -> (
      match expected with
      | Some (Opt inner) ->
        let t = infer env scope v (Some inner) in
        check_value env C_discard v t inner;
        if fits t inner then Opt inner else Opt t
      | _ ->
        let t = infer env scope v None in
        check_value env C_discard v t t;
        (match t with Void | Str_lit | Poison -> Poison | _ -> Opt t))
    | E_conv (kw, te, v) -> conversion env scope e kw te v
    | E_array elems -> (
      match expected with
      | Some (Array (n, el) as at) ->
        let k = List.length elems in
        if Int64.of_int k <> n then
          report
            ( "array_length", e.epos,
              [ ("n", string_of_int k); ("type", show at); ("m", Int64.to_string n) ] );
        List.iter (fun x -> elem_value env scope x el) elems;
        at
      | Some Poison -> List.iter (fun x -> ignore (infer env scope x None)) elems; Poison
      | Some _ -> (
        let ts = List.map (fun x -> infer env scope x None) elems in
        match ts with
        | Poison :: _ | [] -> Poison
        | t :: _ -> Array (Int64.of_int (List.length elems), t))
      | None -> report ("no_type_context", e.epos, [ ("what", "an array") ]); Poison)
    | E_path p -> path_type env scope p pctx
    | E_call _ when struct_call scope e -> infer env scope ~fctx ~pctx e expected
    | E_call (p, lp, args) -> call env scope fctx e p lp args expected
    | E_struct (p, lb, inits, rb) -> struct_lit env scope p lb inits rb)

(* An array element or the value inside fill. *)
and elem_value env scope (x : expr) el =
  let t = infer env scope x (Some el) in
  check_value env C_discard x t el;
  if t <> Poison && t <> Void && t <> Str_lit && not (fits t el) then
    if is_numeric t && is_numeric el then
      report ("type_mismatch.widening", x.epos, [ ("expected", show el); ("expected_bare", bare el); ("actual", show t) ])
    else report ("type_mismatch.widening", x.epos, [ ("expected", show el); ("expected_bare", bare el); ("actual", show t) ])

(* A value against a declared type, with the message of [ctx]. *)
and coerce env scope ?(fctx = Nested) ?(pctx = P_value) ctx (e : expr) (target : ty) =
  let t = infer env scope ~fctx ~pctx e (Some target) in
  check_value env ctx e t target

(* An index or slice bound: u64, narrower unsigned types widen. *)
and index_value env scope (ie : expr) =
  let t = infer env scope ie (Some (Int U64)) in
  match t with
  | Int k when not (signed k) -> ()
  | Poison -> ()
  | Void -> report ("void_value", ie.epos, [ ("name", call_name ie) ])
  | Str_lit -> report ("type_mismatch.string", ie.epos, [])
  | _ -> report ("type_mismatch.index", ie.epos, [ ("actual", show t) ])

(* The parts of a path after those its root consumed, from type [t]. *)
and walk_parts env scope (t : ty) parts pctx : ty =
  match parts with
  | [] -> t
  | P_field (f, fp) :: rest -> (
    match t with
    | Poison -> Poison
    | Struct r -> (
      match List.assoc_opt f (fields_of r) with
      | Some ft -> walk_parts env scope ft rest pctx
      | None ->
        report ("unknown_field", fp, [ ("struct", ref_text r); ("field", f); ("fields", fields_text r) ]);
        Poison)
    | _ ->
      report ("unknown_field.not_struct", fp, [ ("type", show t); ("field", f) ]);
      Poison)
  | P_index (bp, ie) :: rest -> (
    index_value env scope ie;
    match t with
    | Array (_, el) | Slice el -> walk_parts env scope el rest pctx
    | Poison -> Poison
    | _ -> report ("not_indexable", bp, [ ("actual", show t) ]); Poison)
  | P_slice (bp, lo, dp, hi) :: rest -> (
    let allowed = pctx = P_arg && rest = [] in
    if not allowed then report ("slice_position.value", dp, []);
    index_value env scope lo;
    index_value env scope hi;
    match t with
    | _ when not allowed -> Poison
    | Array (_, el) | Slice el -> walk_parts env scope (Slice el) rest pctx
    | Poison -> Poison
    | _ -> report ("not_indexable", bp, [ ("actual", show t) ]); Poison)

(* A variant: the first of [parts] names it. *)
and variant (p : path) (r : tref) parts skip : ty * int =
  match parts with
  | P_field (v, vp) :: _ -> (
    let vs = variants_of r in
    let rec index i = function [] -> None | x :: rest -> if x = v then Some i else index (i + 1) rest in
    match index 0 vs with
    | Some i -> p.res <- R_variant (r, i); p.skip <- skip; (Enum r, skip)
    | None ->
      report ("unknown_variant", vp, [ ("enum", ref_text r); ("variant", v); ("variants", and_list vs) ]);
      (Poison, skip))
  | _ -> report ("unknown_name.value", p.rpos, [ ("name", p.root) ]); (Poison, skip)

(* The type of a path's root and the parts it consumes. *)
and root_type env scope (p : path) ~target : ty * int =
  match lookup scope p.root with
  | Some l ->
    if not target then l.read <- true;
    p.res <- R_local l;
    (l.lty, 0)
  | None when List.mem_assoc p.root error_enums -> variant p { tmod = ""; tname = p.root } p.parts 1
  | None -> (
    match local_item p.root with
    | Some (Prog.Co c) -> p.res <- R_const ((m ()).mpath, c.cname); (c.cty, 0)
    | Some (Prog.En _) -> variant p { tmod = (m ()).mpath; tname = p.root } p.parts 1
    | Some _ -> unknown_value env scope p.root p.rpos ~assign:target; (Poison, 0)
    | None -> (
      match (use_target p.root, p.parts) with
      | Some _, P_field (n, np) :: rest -> (
        match module_item p.root n np with
        | Some (path, Prog.Co c) -> p.res <- R_const (path, c.cname); p.skip <- 1; (c.cty, 1)
        | Some (path, Prog.En _) -> variant p { tmod = path; tname = n } rest 2
        | Some (_, Prog.Fn _) -> report ("unknown_name.function_as_value", np, [ ("name", n) ]); (Poison, 1)
        | Some (_, Prog.St _) -> report ("unknown_name.value", np, [ ("name", n) ]); (Poison, 1)
        | None -> (Poison, 1))
      | Some _, _ -> mark_used p.root; report ("unknown_name.value", p.rpos, [ ("name", p.root) ]); (Poison, 0)
      | None, _ -> unknown_value env scope p.root p.rpos ~assign:target; (Poison, 0)))

and drop n l = if n <= 0 then l else match l with [] -> [] | _ :: r -> drop (n - 1) r

and path_type env scope (p : path) pctx : ty =
  let t, skip = root_type env scope p ~target:(pctx = P_target) in
  (match (p.res, p.parts) with
   | R_local ({ lty = Handle _; _ }), [] when pctx = P_value ->
     report ("handle_copy", p.rpos, [ ("name", p.root) ])
   | _ -> ());
  if t = Poison && skip = 0 && p.res = R_none then begin
    (* still check what the parts contain *)
    ignore (walk_parts env scope Poison p.parts pctx);
    Poison
  end
  else walk_parts env scope t (drop skip p.parts) pctx

and struct_lit env scope (p : path) (lb : pos) (inits : field_init list) (rb : pos) : ty =
  let r =
    match p.parts with
    | [] -> (
      (* SPEC 8.2: the name names a struct; a built-in type or a choice is
         not_struct, and any other name an unknown type *)
      match (if lookup scope p.root = None then local_item p.root else None) with
      | Some (Prog.St _) -> Some { tmod = (m ()).mpath; tname = p.root }
      | Some (Prog.En _) -> report ("unknown_type.not_struct", p.rpos, [ ("name", p.root) ]); None
      | None when lookup scope p.root = None && List.mem p.root suggest_types ->
        report ("unknown_type.not_struct", p.rpos, [ ("name", p.root) ]); None
      | _ -> report (unknown_type_err p.root p.rpos); None)
    | [ P_field (n, np) ] when use_target p.root <> None && lookup scope p.root = None -> (
      match module_item p.root n np with
      | Some (path, Prog.St _) -> Some { tmod = path; tname = n }
      | Some (_, Prog.En _) -> report ("unknown_type.not_struct", p.rpos, [ ("name", p.ptext) ]); None
      | Some _ -> report (unknown_type_err p.ptext p.rpos); None
      | None -> None)
    | _ ->
      (* a path that isn't a name: not_callable at the { (SPEC 8.1) *)
      let t = path_type env scope p P_value in
      if t <> Poison then report ("not_callable", lb, [ ("actual", show t) ]);
      None
  in
  match r with
  | None -> List.iter (fun fi -> ignore (infer env scope fi.fvalue None)) inits; Poison
  | Some r ->
    let fields = fields_of r in
    let names = List.map fst fields in
    let fv = [ ("fields", fields_text r) ] in
    let seen = Hashtbl.create 8 in
    let known = ref [] in
    List.iter
      (fun fi ->
        match List.assoc_opt fi.fname fields with
        | _ when fi.fname = "" -> ignore (infer env scope fi.fvalue None) (* wrong_label.field *)
        | None ->
          report ("unknown_field", fi.fpos, [ ("struct", ref_text r); ("field", fi.fname); ("fields", fields_text r) ]);
          ignore (infer env scope fi.fvalue None)
        | Some ft ->
          if Hashtbl.mem seen fi.fname then report ("duplicate_field", fi.fpos, [ ("field", fi.fname) ])
          else begin
            Hashtbl.replace seen fi.fname ();
            known := fi :: !known
          end;
          if fi.fmode <> M_let then
            report
              ( "mode_mismatch.field", fi.fmpos,
                [ ("struct", ref_text r); ("mode", if fi.fmode = M_inout then "inout" else "sink") ] );
          let t = infer env scope fi.fvalue (Some ft) in
          check_value env (C_decl fi.fname) fi.fvalue t ft)
      inits;
    (* order: the given fields against their declaration order *)
    let given = List.rev !known in
    let index n =
      let rec go i = function [] -> i | x :: rest -> if x = n then i else go (i + 1) rest in
      go 0 names
    in
    let sorted = List.stable_sort (fun a b -> compare (index a.fname) (index b.fname)) given in
    (match List.find_opt (fun (a, b) -> a.fname <> b.fname) (List.combine given sorted) with
     | Some (a, _) -> report ("field_order", a.fpos, ("field", a.fname) :: fv)
     | None -> ());
    (match List.find_opt (fun n -> not (Hashtbl.mem seen n)) names with
     | Some missing -> report ("missing_field", rb, [ ("struct", ref_text r); ("field", missing) ] @ fv)
     | None -> ());
    Struct r

and conversion env scope (e : expr) kw te v : ty =
  let target = resolve_type report te in
  let from = infer env scope v None in
  check_value env C_discard v from from;
  (match (from, target) with
   | (Poison | Void | Str_lit), _ | _, Poison -> ()
   | _ ->
     let width_of = function Int k -> width k | Float F32 -> 32 | Float F64 -> 64 | _ -> 0 in
     let ok =
       match (kw, from, target) with
       | _, a, b when a = b -> false
       | "convert", (Int _ | Float _), (Int _ | Float _) -> true
       | "convert", Enum _, Int _ | "convert", Int _, Enum _ -> true
       | "truncate", Int a, Int b -> width b < width a
       | "truncate", Float _, Int _ | "truncate", Int _, Float _ -> true
       | "truncate", Float F64, Float F32 -> true
       | "bitcast", Int a, Int b -> width a = width b
       | "bitcast", Float _, Int _ | "bitcast", Int _, Float _ -> width_of from = width_of target
       | _ -> false
     in
     if not ok then begin
       let help =
         let other t = match t with Bool | Array _ | Struct _ | Opt _ | Handle _ | Slice _ -> true | _ -> false in
         match (kw, from, target) with
         | _, a, b when a = b -> "It is already " ^ show target ^ ". Remove the conversion."
         | "truncate", Int a, Int b when width b >= width a -> "Use `convert`, which converts any value that fits."
         | "bitcast", (Int _ | Float _), (Int _ | Float _) when width_of from <> width_of target ->
           "Bit casts keep the bits, so both types must have the same width."
         | ("truncate" | "bitcast"), Enum _, _ | ("truncate" | "bitcast"), _, Enum _ | "truncate", Float F32, Float F64 ->
           "Use `convert`."
         | _ when other from || other target -> "Only numbers and choices convert."
         | _ -> "See the conversion table: `convert` for exact, `truncate` for rounding or cutting."
       in
       report
         ( "bad_conversion", e.epos,
           [ ("kw", kw); ("from", show from); ("to", show target); ("conversion_help", help) ] )
     end);
  target

(* ----------------------------------------------------------------- calls *)

and call env scope fctx (e : expr) (p : path) (lp : pos) (args : arg list) expected : ty =
  let name_pos = p.rpos in
  let user (sg : fsig) =
    edges := (env.fkey, (sg.smod, sg.sname), name_pos, !Diag.current_file, !fn_counter) :: !edges;
    p.res <- R_fn sg;
    p.skip <- List.length p.parts;
    let name = p.ptext in
    check_args env scope name (sig_text sg) sg.sparams args name_pos;
    fallible fctx name sg.sfails sg.sret name_pos;
    sg.sret
  in
  match p.parts with
  | [] when lookup scope p.root = None -> (
    match local_item p.root with
    | Some (Prog.Fn { sg; _ }) -> user sg
    | _ -> (
      match B.find p.root with
      | Some k -> p.res <- R_builtin p.root; builtin env scope fctx e p.root k args name_pos expected
      | None -> unknown_call env p.root name_pos; Poison))
  | [] -> unknown_call env p.root name_pos; Poison
  | [ P_field (n, np) ] when lookup scope p.root = None && use_target p.root <> None -> (
    match module_item p.root n np with
    | Some (_, Prog.Fn { sg; _ }) -> user sg
    | Some (_, _) -> report ("not_callable", lp, [ ("actual", "`" ^ p.ptext ^ "`") ]); Poison
    | None -> Poison)
  | _ ->
    let t = path_type env scope p P_value in
    if t <> Poison then report ("not_callable", lp, [ ("actual", show t) ]);
    Poison

and fallible fctx name fails ret name_pos =
  match fails with
  | None -> ()
  | Some et -> (
    match fctx with
    | Top_else -> ()
    | Top_no_else -> report ("unhandled_error", name_pos, [ ("name", name); ("type", show et) ])
    | Nested when ret = Void -> report ("unhandled_error.nested_void", name_pos, [ ("name", name) ])
    | Nested -> report ("unhandled_error.nested", name_pos, [ ("name", name); ("t", bare ret) ]))

and mode_check name i (pmode : mode) (a : arg) =
  let word = function M_inout -> "inout" | M_sink -> "sink" | M_let -> "" in
  let vars = [ ("i", string_of_int i); ("name", name) ] in
  match (pmode, a.mode) with
  | x, y when x = y -> ()
  | (M_inout | M_sink), M_let -> report ("mode_mismatch.missing", a.mpos, ("mode", word pmode) :: vars)
  | M_let, _ -> report ("mode_mismatch.extra", a.mpos, ("mode", word a.mode) :: vars)
  | _ -> report ("mode_mismatch.wrong", a.mpos, [ ("mode", word a.mode); ("param_mode", word pmode) ] @ vars)

(* An inout argument: a var or inout parameter, or part of one. *)
and place env scope (v : expr) : ty =
  match v.e with
  | E_path p -> (
    match lookup scope p.root with
    | Some ({ lkind = L_var | L_param M_inout; _ } as l) ->
      l.read <- true;
      l.assigned <- true;
      p.res <- R_local l;
      let t = walk_parts env scope l.lty p.parts P_arg in
      v.ety <- t;
      t
    | _ ->
      report ("not_a_place.inout", v.epos, []);
      let t = infer env scope ~pctx:P_arg v None in
      ignore t;
      Poison)
  | _ ->
    report ("not_a_place.inout", v.epos, []);
    ignore (infer env scope v None);
    Poison

(* A sink argument: a handle variable. *)
and sink_arg env scope (v : expr) : ty =
  match v.e with
  | E_path ({ parts = []; _ } as p) -> (
    match lookup scope p.root with
    | Some ({ lty = Handle _; lkind = L_var | L_param M_sink; _ } as l) ->
      l.read <- true;
      l.assigned <- true;
      p.res <- R_local l;
      v.ety <- l.lty;
      l.lty
    | Some l -> l.read <- true; report ("not_a_place.sink", v.epos, []); Poison
    | None -> ignore (infer env scope v None); report ("not_a_place.sink", v.epos, []); Poison)
  | _ ->
    report ("not_a_place.sink", v.epos, []);
    ignore (infer env scope v None);
    Poison

(* The root variable of an argument, for exclusive access. *)
and arg_root (a : arg) =
  match a.value.e with
  | E_path ({ res = R_local l; _ }) -> Some l.lname
  | _ -> None

and exclusive (args : arg list) =
  let rec go seen = function
    | [] -> ()
    | a :: rest ->
      let mut = a.mode <> M_let in
      (match arg_root a with
       | Some r ->
         if List.exists (fun (r', m') -> r' = r && (m' || mut)) seen then
           report ("exclusive_access", a.mpos, [ ("root", r) ])
       | None -> ());
      go ((match arg_root a with Some r -> [ (r, mut) ] | None -> []) @ seen) rest
  in
  go [] args

(* SPEC 8.1: after the count, the labels, left to right. An operation takes
   none; on any other call a label not written is the argument's own name
   when the argument is just a variable. *)
and check_labels ?(operation = false) ?(name = "") sigtext (names : string list) (args : arg list) =
  let bad ((a : arg), n) =
    if operation then a.label <> ""
    else if a.label <> "" then a.label <> n
    else bare_name a.value <> Some n
  in
  match List.find_opt bad (List.combine args names) with
  | Some (a, _) when operation ->
    report ("wrong_label.operation", a.label_pos, [ ("name", name); ("signature", sigtext) ])
  | Some (a, n) when a.label = "" ->
    report ("wrong_label.missing", a.label_pos, [ ("expected", n); ("signature", sigtext) ])
  | Some (a, n) -> report ("wrong_label", a.label_pos, [ ("label", a.label); ("expected", n); ("signature", sigtext) ])
  | None -> ()

and check_args env scope name sigtext (params : (mode * ty * string) list) (args : arg list) name_pos =
  let n = List.length params and k = List.length args in
  if n <> k then
    report
      ( "wrong_arity", name_pos,
        [ ("name", name); ("args_n", count n); ("args_m", count k); ("signature", sigtext) ] )
  else begin
    check_labels ~operation:(List.mem name operations) ~name sigtext (List.map (fun (_, _, n) -> n) params) args;
    List.iteri
      (fun i ((pmode, pty, _), (a : arg)) ->
        mode_check name (i + 1) pmode a;
        let ctx = C_arg (name, i + 1, sigtext) in
        match a.mode with
        | M_inout ->
          let t = place env scope a.value in
          if t <> Poison && pty <> Poison && not (compat t pty) then check_value env ctx a.value t pty
        | M_sink ->
          let t = sink_arg env scope a.value in
          if t <> Poison && not (compat t pty) then check_value env ctx a.value t pty
        | M_let -> (
          match (pty, a.value.e) with
          | Slice _, _ ->
            let t = infer env scope ~pctx:P_arg a.value (if needs_context a.value then Some pty else None) in
            if not (compat t pty) then check_value env ctx a.value t pty
          | _ -> coerce env scope ~pctx:P_arg ctx a.value pty))
      (List.combine params args);
    exclusive args
  end

and builtin env scope fctx (e : expr) name (k : B.kind) (args : arg list) name_pos expected : ty =
  let sg = B.signature name in
  let n = B.arity k in
  if List.length args <> n then begin
    report
      ( "wrong_arity", name_pos,
        [ ("name", name); ("args_n", count n); ("args_m", count (List.length args)); ("signature", sg) ] );
    (* the call still has its declared result type (SPEC 8.1) *)
    match k with
    | B.Fixed (_, r, _) -> r
    | B.Len -> Int U64
    | B.Is_some -> Bool
    | B.Print | B.Swap_elems -> Void
    | B.Shared (_, _, B.R_bool) -> Bool
    | B.Shared (_, _, B.R_void) -> Void
    | B.Shared (_, _, B.R_same) | B.Fill | B.Bytes_of -> Poison
  end
  else
    let () = check_labels ~operation:(List.mem name operations) ~name sg (B.labels name) args in
    let extra_modes () = List.iteri (fun i a -> mode_check name (i + 1) M_let a) args in
    let arg1 =
      match args with a :: _ -> a | [] -> { mode = M_let; mpos = name_pos; value = e; label = ""; label_pos = name_pos }
    in
    (* MESSAGES.md 3: a literal where the expected type isn't a number is
       "a whole number" (or "a float") *)
    let untyped (a : arg) =
      match lit_of a.value with
      | Some (L_int _) -> a.value.ety <- Lit_int; Lit_int
      | Some (L_float _) -> a.value.ety <- Lit_float; Lit_float
      | None -> infer env scope ~pctx:P_arg a.value None
    in
    let wrong i (a : arg) expected_text t =
      report
        ( "type_mismatch.argument", a.value.epos,
          [ ("i", string_of_int i); ("name", name); ("expected", expected_text); ("actual", show t); ("signature", sg) ] )
    in
    match k with
    | B.Fixed (params, ret, fails) ->
      check_args env scope name sg params args name_pos;
      fallible fctx name fails ret name_pos;
      ret
    | B.Print ->
      extra_modes ();
      (match arg1.value.e with
       | E_str _ -> arg1.value.ety <- Str_lit
       | _ ->
         (* an operation's argument always has a context (SPEC section 6) *)
         let t =
           if needs_context arg1.value then infer env scope ~pctx:P_arg arg1.value (Some (Group "a string"))
           else untyped arg1
         in
         (match t with
          | Poison -> ()
          | Void -> report ("void_value", arg1.value.epos, [ ("name", call_name arg1.value) ])
          | _ -> report ("type_mismatch.print_argument", arg1.value.epos, [ ("actual", show t) ])));
      Void
    | B.Bytes_of -> (
      extra_modes ();
      match arg1.value.e with
      | E_str cps ->
        arg1.value.ety <- Str_lit;
        let b = Buffer.create 16 in
        List.iter (fun cp -> Buffer.add_utf_8_uchar b (Uchar.of_int cp)) cps;
        let len = Buffer.length b in
        if len = 0 then (report ("bad_array_size", arg1.value.epos, [ ("text", "0") ]); Poison)
        else Array (Int64.of_int len, Int U8)
      | _ ->
        let t =
          if needs_context arg1.value then infer env scope ~pctx:P_arg arg1.value (Some (Group "a string"))
          else untyped arg1
        in
        if t <> Poison then wrong 1 arg1 "a string" t;
        Poison)
    | B.Len -> (
      extra_modes ();
      let t = untyped arg1 in
      match t with
      | Array _ | Slice _ | Poison -> Int U64
      | Void -> report ("void_value", arg1.value.epos, [ ("name", call_name arg1.value) ]); Int U64
      | Str_lit ->
        report ("type_mismatch.string_argument", arg1.value.epos, [ ("i", "1"); ("name", name); ("expected", "an array or slice") ]);
        Int U64
      | _ -> wrong 1 arg1 "an array or slice" t; Int U64)
    | B.Is_some -> (
      extra_modes ();
      let t = untyped arg1 in
      match t with
      | Opt _ | Poison -> Bool
      | Void -> report ("void_value", arg1.value.epos, [ ("name", call_name arg1.value) ]); Bool
      | _ -> wrong 1 arg1 "an optional" t; Bool)
    | B.Fill -> (
      extra_modes ();
      match expected with
      | Some (Array (_, el) as t) -> elem_value env scope arg1.value el; t
      | Some Poison -> ignore (infer env scope arg1.value None); Poison
      | Some _ ->
        (* SPEC 5.2: an expected type of the wrong kind; the context reports it *)
        ignore (infer env scope arg1.value None);
        Group "an array"
      | None ->
        report ("no_type_context", e.epos, [ ("what", "`fill`") ]);
        ignore (infer env scope arg1.value None);
        Poison)
    | B.Swap_elems ->
      let a2 = List.nth args 1 and a3 = List.nth args 2 in
      mode_check name 1 M_inout arg1;
      mode_check name 2 M_let a2;
      mode_check name 3 M_let a3;
      let t =
        match arg1.mode with
        | M_inout -> place env scope arg1.value
        | _ -> infer env scope ~pctx:P_arg arg1.value None
      in
      (match t with Array _ | Slice _ | Poison -> () | _ -> wrong 1 arg1 "an array or slice" t);
      List.iteri
        (fun i (a : arg) -> coerce env scope (C_arg (name, i + 2, sg)) a.value (Int U64))
        [ a2; a3 ];
      exclusive args;
      Void
    | B.Shared (group, _, res) -> (
      extra_modes ();
      let lits = List.map (fun (a : arg) -> untyped_lit a.value) args in
      let strings = ref [] in
      (* SPEC 5.2: the first argument that is not untyped is checked with no
         expected type; every later one is checked against the shared type,
         so a later `none` takes it *)
      let first_plain =
        let rec go i = function
          | [] -> -1
          | ((a : arg), None) :: _ when (match a.value.e with E_str _ -> false | _ -> true) -> i
          | _ :: rest -> go (i + 1) rest
        in
        go 0 (List.combine args lits)
      in
      let deferred i (a : arg) l =
        l = None && i <> first_plain && first_plain >= 0 && (match a.value.e with E_str _ -> false | _ -> true)
      in
      (* the types of the arguments that are not literals *)
      let types =
        List.mapi
          (fun i ((a : arg), l) ->
            match l with
            | Some _ -> None
            | None when deferred i a l -> None
            | None ->
              (* SPEC 6: an operation's argument always has a context, so
                 none, fill and array literals are type_mismatch here *)
              let hint = if needs_context a.value then Some (Group (B.group_phrase group)) else None in
              let t = infer env scope ~pctx:P_arg a.value hint in
              let t =
                match t with
                | Void -> report ("void_value", a.value.epos, [ ("name", call_name a.value) ]); Poison
                | Str_lit -> strings := (i + 1, a) :: !strings; Str_lit
                | Handle _ -> Poison
                | t -> t
              in
              (* a string tells nothing about the shared type *)
              if t = Str_lit then None else Some t)
          (List.combine args lits)
      in
      (* a string argument: ${expected} is the group for argument 1, and
         argument 1's type for later ones (MESSAGES.md section 3) *)
      let report_strings g =
        List.iter
          (fun (i, (a : arg)) ->
            let expected = if i = 1 || g = Poison then B.group_phrase group else show g in
            report
              ( "type_mismatch.string_argument", a.value.epos,
                [ ("i", string_of_int i); ("name", name); ("expected", expected) ] ))
          (List.rev !strings)
      in
      let first_typed =
        let rec go i = function [] -> None | Some t :: _ -> Some (i, t) | None :: rest -> go (i + 1) rest in
        go 1 types
      in
      let g, from_literal =
        match first_typed with
        | Some (i, t) -> (t, Some i)
        | None -> (
          match expected with
          | Some t when res = B.R_same && B.group_accepts group t -> (t, None)
          | _ -> (
            match List.hd lits with
            | Some (L_float _) -> (Float F64, None)
            | _ -> (Int I64, None)))
      in
      let result () = match res with B.R_same -> g | B.R_bool -> Bool | B.R_void -> Void in
      report_strings g;
      (* the deferred arguments, when there is no shared type to check them against *)
      let infer_deferred () =
        List.iteri (fun i ((a : arg), l) -> if deferred i a l then ignore (infer env scope ~pctx:P_arg a.value (Some Poison)))
          (List.combine args lits)
      in
      if g = Poison then begin
        infer_deferred ();
        (* no shared type, so the literals have nothing to be checked against *)
        List.iter2 (fun (a : arg) l -> if l <> None then ignore (infer env scope a.value (Some Poison))) args lits;
        match res with B.R_same -> Poison | _ -> result ()
      end
      else if not (B.group_accepts group g) then begin
        infer_deferred ();
        (* SPEC section 6: an argument of a type the operation doesn't
           accept; the call then has no type *)
        (match from_literal with
         | Some i ->
           let a = List.nth args (i - 1) in
           if group = B.G_eq && is_noncomparable g then
             report ("type_mismatch.not_comparable", a.value.epos, [ ("name", name); ("actual", show g) ])
           else wrong i a (B.group_phrase group) g
         | None ->
           (* the untyped arguments' shared type, from the expected type or
              the first literal's default (SPEC section 5.2); the literal
              takes it first, so literal_range comes before this *)
           (match lit_of arg1.value with Some l -> ignore (type_literal arg1.value l (Some g)) | None -> ());
           wrong 1 arg1 (B.group_phrase group) g);
        Poison
      end
      else begin
        List.iteri
          (fun i ((a : arg), (l, t)) ->
            let d = deferred i a l in
            let i = i + 1 in
            match (l, t) with
            | None, None when d ->
              let t = infer env scope ~pctx:P_arg a.value (Some g) in
              if t <> Poison && not (compat t g) then
                report
                  ( "type_mismatch.operands", a.value.epos,
                    [ ("i", string_of_int i); ("name", name); ("actual", show t); ("expected", show g);
                      ("expected_bare", bare g) ] )
            | Some _, _ ->
              let lt = infer env scope a.value (Some g) in
              if lt <> Poison && lt <> g then
                if i = 1 then wrong 1 a (show g) lt
                else
                  report
                    ( "type_mismatch.operands", a.value.epos,
                      [ ("i", string_of_int i); ("name", name); ("actual", show lt); ("expected", show g);
                        ("expected_bare", bare g) ] )
            | None, Some t ->
              if t <> Poison && not (compat t g) then
                report
                  ( "type_mismatch.operands", a.value.epos,
                    [ ("i", string_of_int i); ("name", name); ("actual", show t); ("expected", show g);
                      ("expected_bare", bare g) ] )
            | None, None -> ())
          (List.combine args (List.combine lits types));
        result ()
      end)

(* ------------------------------------------------------------- statements *)

let kw_of_loop = function S_break -> "break" | _ -> "continue"

let is_exit_call (e : expr) =
  match e.e with E_call ({ root = "exit"; parts = []; res = R_builtin "exit"; _ }, _, _) -> true | _ -> false

(* SPEC section 8.4: the two bounds of a for, like an operation's arguments. *)
let for_range env scope (lo : expr) (hi : expr) : ty =
  let bounds = [ lo; hi ] in
  let lits = List.map untyped_lit bounds in
  let bad (x : expr) t = report ("type_mismatch.for_range", x.epos, [ ("actual", show t) ]) in
  let types =
    List.map2
      (fun (x : expr) l ->
        match l with
        | Some _ -> None
        | None -> (
          let t = infer env scope x None in
          match t with
          | Void -> report ("void_value", x.epos, [ ("name", call_name x) ]); Some Poison
          | Str_lit -> report ("type_mismatch.string", x.epos, []); Some Poison
          | t -> Some t))
      bounds lits
  in
  let g, src =
    match types with
    | Some t :: _ -> (t, Some lo)
    | None :: Some t :: _ -> (t, Some hi)
    | _ -> (Int I64, None)
  in
  match g with
  | Poison -> List.iter2 (fun x l -> if l <> None then ignore (infer env scope x None)) bounds lits; Poison
  | Int _ ->
    List.iter2
      (fun (x : expr) (l, t) ->
        match (l, t) with
        | Some _, _ ->
          let lt = infer env scope x (Some g) in
          if lt <> Poison && lt <> g then bad x lt
        | None, Some t -> if t <> Poison && t <> g then bad x t
        | None, None -> ())
      bounds (List.combine lits types);
    g
  | _ ->
    (match src with Some x -> bad x g | None -> ());
    Poison

let else_binding env (ec : else_clause) ~fails_with ~callee:_ =
  match (fails_with, ec.binding) with
  | Some _, B_none -> None
  | Some et, B_name (n, p) -> Some (declare env ~report n p L_binding et (bare et))
  | None, _ -> None

let close_scope env outer inner =
  List.iter (fun l -> if not (List.memq l outer) then Hashtbl.replace env.ended l.lpos ()) inner

let rec check_block env scope (b : block) : bool =
  let rec go scope ends = function
    | [] -> (ends, scope)
    | s :: rest ->
      pending := [];
      if ends then report ("unreachable_code", s.spos, []);
      let e, scope = check_stmt env scope s in
      go scope e rest
  in
  let ends, inner = go scope false b.stmts in
  close_scope env scope inner;
  ends

(* An else block: its statements, then else_not_ending. *)
and else_block env scope (ec : else_clause) (binding : local option) =
  let bscope = match binding with Some l -> l :: scope | None -> scope in
  ec.blocal <- binding;
  let ends = check_block env bscope ec.eblock in
  (match binding with Some l -> Hashtbl.replace env.ended l.lpos () | None -> ());
  if not ends then fail "else_not_ending" ec.eblock.close []

and check_stmt env scope (s : stmt) : bool * local list =
  match s.s with
  | S_decl d ->
    let t = if d.mutable_ then resolve_type report ~example:d.name d.ty else resolve_value_type report ~example:d.name d.ty in
    let l = declare env ~report d.name d.npos (if d.mutable_ then L_var else L_let) t d.ty.ttext in
    env.own_decl <- Some d.name;
    let is_call = match d.init.e with E_call _ -> true | _ -> false in
    let handle_var = match t with Handle _ -> true | _ -> false in
    let binding =
      if handle_var && not is_call then begin
        report ("handle_copy.source", d.init.epos, []);
        None
      end
      else
        match d.els with
        | None -> coerce env scope ~fctx:Top_no_else (C_decl d.name) d.init t; None
        | Some ec -> (
          match callee_fails scope d.init with
          | Some et ->
            coerce env scope ~fctx:Top_else (C_decl d.name) d.init t;
            else_binding env ec ~fails_with:(Some et) ~callee:(call_name d.init)
          | None -> (
            let it = infer env scope ~fctx:Top_else d.init (Some (Opt t)) in
            match it with
            | Opt inner ->
              (match ec.binding with
               | B_none -> ()
               | _ -> report ("bad_else.binding_on_optional", ec.else_pos, []));
              check_value env (C_decl d.name) d.init inner t;
              None
            | Poison -> None
            | Void -> report ("void_value", d.init.epos, [ ("name", call_name d.init) ]); None
            | _ -> report ("bad_else.not_fallible", ec.else_pos, []); None))
    in
    if handle_var && is_call then (
      match d.init.ety with Handle _ | Poison -> () | _ -> report ("handle_copy.source", d.init.epos, []));
    env.own_decl <- None;
    flush ();
    (match d.els with Some ec -> else_block env scope ec binding | None -> ());
    d.dty <- t;
    d.dlocal <- Some l;
    (false, l :: scope)
  | S_assign (p, eq, v) ->
    let target = assign_target env scope p eq in
    coerce env scope (C_assign p.ptext) v target;
    flush ();
    (false, scope)
  | S_discard v ->
    let t = infer env scope ~fctx:Top_no_else v None in
    check_value env C_discard v t t;
    flush ();
    (false, scope)
  | S_call (c, els) ->
    let fctx = if els = None then Top_no_else else Top_else in
    let t = infer env scope ~fctx c None in
    let gives_value =
      lit_of c <> None
      ||
      match c.e with
      | E_call ({ res = R_fn sg; _ }, _, _) -> sg.sret <> Void
      | E_call ({ res = R_builtin n; _ }, _, _) -> (
        match B.find n with
        | Some (B.Shared (_, _, B.R_void)) | Some B.Swap_elems | Some B.Print -> false
        | Some (B.Fixed (_, r, _)) -> r <> Void
        | Some _ -> true
        | None -> false)
      | E_struct _ -> t <> Poison
      | _ -> false
    in
    let unused () =
      if gives_value then begin
        (* `_ =` can't take a call that can fail, so the help shows the way that works *)
        let result =
          match c.e with
          | E_call ({ res = R_fn sg; _ }, _, _) -> Some sg.sret
          | E_call ({ res = R_builtin n; _ }, _, _) -> (
            match B.find n with Some (B.Fixed (_, r, _)) -> Some r | _ -> None)
          | _ -> None
        in
        match (callee_fails scope c, result) with
        | _, Some (Handle _ as r) -> report ("unused_result.handle", c.epos, [ ("name", call_name c); ("t", bare r) ])
        | Some _, Some r -> report ("unused_result.fallible", c.epos, [ ("name", call_name c); ("t", bare r) ])
        | _ -> report ("unused_result", c.epos, [ ("name", call_name c) ])
      end
    in
    let binding =
      match els with
      | None -> unused (); None
      | Some ec -> (
        match callee_fails scope c with
        | Some et ->
          unused ();
          else_binding env ec ~fails_with:(Some et) ~callee:(call_name c)
        | None -> (
          match t with
          | Opt _ ->
            (match ec.binding with B_none -> () | _ -> report ("bad_else.binding_on_optional", ec.else_pos, []));
            unused ();
            None
          | Poison -> None
          | _ ->
            unused ();
            report ("bad_else.not_fallible", ec.else_pos, []);
            None))
    in
    flush ();
    (match els with Some ec -> else_block env scope ec binding | None -> ());
    (is_exit_call c, scope)
  | S_if i -> (check_if env scope i, scope)
  | S_while (cond, body) ->
    coerce env scope (C_cond "while") cond Bool;
    flush ();
    env.loop_depth <- env.loop_depth + 1;
    ignore (check_block env scope body);
    env.loop_depth <- env.loop_depth - 1;
    (false, scope)
  | S_for f ->
    let t = for_range env scope f.lo f.hi in
    let l = declare env ~report f.fvar f.fvpos L_for t (bare t) in
    f.flocal <- Some l;
    flush ();
    env.loop_depth <- env.loop_depth + 1;
    ignore (check_block env (l :: scope) f.fbody);
    env.loop_depth <- env.loop_depth - 1;
    Hashtbl.replace env.ended l.lpos ();
    (false, scope)
  | S_match (v, arms, els, close) ->
    let t = infer env scope v None in
    (match t with
     | Int _ | Enum _ | Poison -> ()
     | Void -> report ("void_value", v.epos, [ ("name", call_name v) ])
     | Str_lit -> report ("type_mismatch.string", v.epos, [])
     | _ -> report ("type_mismatch.match_value", v.epos, [ ("actual", show t) ]));
    flush ();
    let seen = Hashtbl.create 8 in
    let all_end = ref true in
    List.iter
      (fun arm ->
        pending := [];
        List.iter
          (fun (ve : expr) ->
            let key =
              match t with
              | Int _ -> (
                match lit_of ve with
                | Some (L_int (neg, digits)) ->
                  ignore (infer env scope ve (Some t));
                  let l = lit_value neg digits in
                  Some (if l.mag = 0L then "0" else (if l.neg then "-" else "") ^ Printf.sprintf "%Lu" l.mag)
                | _ ->
                  let at =
                    match lit_of ve with
                    | Some (L_float _) -> ve.ety <- Lit_float; Lit_float
                    | _ -> infer env scope ve None
                  in
                  if at <> Poison then report ("type_mismatch.arm_value", ve.epos, [ ("expected", show t); ("actual", show at) ]);
                  None)
              | Enum r -> (
                let at = infer env scope ve (Some t) in
                match ve.e with
                | E_path { res = R_variant (r', i); _ } when r' = r -> Some (string_of_int i)
                | _ ->
                  if at <> Poison then report ("type_mismatch.arm_value", ve.epos, [ ("expected", show t); ("actual", show at) ]);
                  None)
              | _ -> ignore (infer env scope ve None); None
            in
            match key with
            | Some k -> (
              match Hashtbl.find_opt seen k with
              | Some line -> report ("duplicate_arm", ve.epos, [ ("value", ve.etext); ("line", string_of_int line) ])
              | None -> Hashtbl.replace seen k ve.epos.line)
            | None -> ())
          arm.values;
        flush ();
        if not (check_block env scope arm.ablock) then all_end := false)
      arms;
    (match (t, els) with
     | Enum _, Some (ep, _) -> fail "match_else.enum" ep []
     | Enum r, None -> (
       let vs = variants_of r in
       let rec first i = function
         | [] -> None
         | v :: rest -> if Hashtbl.mem seen (string_of_int i) then first (i + 1) rest else Some v
       in
       match first 0 vs with
       | Some v -> fail "missing_arm" close [ ("enum", ref_text r); ("variant", v) ]
       | None -> ())
     | Int _, None -> fail "match_else.missing" close []
     | _, Some (_, b) -> if not (check_block env scope b) then all_end := false
     | _, None -> ());
    (!all_end, scope)
  | S_return eo ->
    (match (env.ret, eo) with
     | Void, None -> ()
     | Void, Some e ->
       report ("type_mismatch.return_extra", s.spos, [ ("fn", env.fn_name) ]);
       ignore (infer env scope e None)
     | t, None -> report ("type_mismatch.return_missing", s.spos, [ ("fn", env.fn_name); ("type", show t) ])
     | (Handle _ as t), Some ({ e = E_path ({ parts = []; _ } as p); _ } as e)
       when (match lookup scope p.root with Some { lty = Handle _; _ } -> true | _ -> false) ->
       let lt, _ = root_type env scope p ~target:false in
       (* returning a handle moves it, as sink does *)
       (match p.res with R_local l -> l.assigned <- true | _ -> ());
       e.ety <- lt;
       check_value env C_return e lt t
     | t, Some e -> coerce env scope C_return e t);
    flush ();
    (true, scope)
  | S_fail e ->
    (match env.fails with
     | None ->
       report ("type_mismatch.fail_outside", s.spos, [ ("fn", env.fn_name) ]);
       ignore (infer env scope e None)
     | Some et -> coerce env scope C_fail e et);
    flush ();
    (true, scope)
  | S_break | S_continue ->
    if env.loop_depth = 0 then report ("break_outside", s.spos, [ ("kw", kw_of_loop s.s) ]);
    flush ();
    (true, scope)

and check_if env scope (i : if_stmt) : bool =
  coerce env scope (C_cond "if") i.cond Bool;
  flush ();
  let t = check_block env scope i.then_ in
  match i.else_ with
  | None -> false
  | Some (Else_block b) -> check_block env scope b && t
  | Some (Else_if (_, i2)) ->
    pending := [];
    check_if env scope i2 && t

(* The target of an assignment: its type, or Poison after an error. *)
and assign_target env scope (p : path) (eq : pos) : ty =
  let nv = [ ("name", p.root) ] in
  match lookup scope p.root with
  | Some l -> (
    p.res <- R_local l;
    match l.lkind with
    | L_var | L_param M_inout ->
      l.assigned <- true;
      (match (l.lty, p.parts) with Handle _, [] -> report ("handle_copy", eq, nv) | _ -> ());
      walk_parts env scope l.lty p.parts P_target
    | L_let ->
      report ("not_assignable.let", p.rpos, [ ("line", string_of_int l.lpos.line); ("t", l.ltext) ] @ nv);
      Poison
    | L_param _ -> report ("not_assignable.parameter", p.rpos, ("t", l.ltext) :: nv); Poison
    | L_for -> report ("not_assignable.for_variable", p.rpos, nv); Poison
    | L_binding -> report ("not_assignable.binding", p.rpos, nv); Poison)
  | None -> (
    match local_item p.root with
    | Some (Prog.Co c) -> report ("not_assignable.constant", p.rpos, ("t", c.cty_text.ttext) :: nv); Poison
    | Some (Prog.Fn _) -> report ("not_assignable.function", p.rpos, nv); Poison
    | _ when B.is_builtin p.root -> report ("not_assignable.function", p.rpos, nv); Poison
    | _ -> unknown_value env scope p.root p.rpos ~assign:true; Poison)

(* ------------------------------------------------------- the handle walk *)

(* SPEC section 11.3. A handle variable is live, or consumed on a line. *)
type hstate = Live | Consumed of int

type loop_ctx = { start : (local * hstate) list; mutable inner : local list }

let close_arg label name = if name = label then "sink " ^ name else label ^ ": sink " ^ name

let close_text (l : local) =
  match l.lty with
  (* the label is left out when the handle is named like the parameter (SPEC 8.1) *)
  | Handle H_file -> Printf.sprintf "`file_close(%s) else as failure`" (close_arg "handle" l.lname)
  | Handle H_conn -> Printf.sprintf "`connection_close(%s, linger_milliseconds: 1000) ...`" (close_arg "peer" l.lname)
  | _ -> Printf.sprintf "`listener_close(%s) ...`" (close_arg "server" l.lname)

let not_closed (l : local) p = fail "handle_not_closed" p [ ("name", l.lname); ("close", close_text l) ]

let handle_local (e : expr) =
  match e.e with
  | E_path { res = R_local ({ lty = Handle _; _ } as l); parts = []; _ } -> Some l
  | _ -> None

let state_of st l = List.assq_opt l st

(* Live or consumed; the line a handle was consumed on is only for messages. *)
let same_state a b =
  match (a, b) with
  | Some Live, Some Live | Some (Consumed _), Some (Consumed _) | None, None -> true
  | _ -> false

let set st l v = List.map (fun (x, s) -> if x == l then (x, v) else (x, s)) st

let rec walk_expr st (e : expr) =
  match e.e with
  | E_int _ | E_float _ | E_str _ | E_bool _ | E_none -> st
  | E_some v | E_conv (_, _, v) -> walk_expr st v
  | E_array es -> List.fold_left walk_expr st es
  | E_struct (_, _, fs, _) -> List.fold_left (fun st f -> walk_expr st f.fvalue) st fs
  | E_path p -> walk_path st p
  | E_call (p, _, args) ->
    let st = walk_path st p in
    List.fold_left
      (fun st (a : arg) ->
        match (a.mode, handle_local a.value) with
        | (M_sink | M_inout), Some l -> (
          match state_of st l with
          | Some (Consumed line) ->
            fail "handle_used_after_close" a.value.epos [ ("name", l.lname); ("line", string_of_int line) ]
          | Some Live -> if a.mode = M_sink then set st l (Consumed a.value.epos.line) else st
          | None -> st)
        | _ -> walk_expr st a.value)
      st args

and walk_path st (p : path) =
  List.fold_left
    (fun st part ->
      match part with
      | P_field _ -> st
      | P_index (_, i) -> walk_expr st i
      | P_slice (_, lo, _, hi) -> walk_expr (walk_expr st lo) hi)
    st p.parts

let live_in st (ls : local list) = List.filter (fun l -> state_of st l = Some Live) ls

let rec walk_block st (b : block) (decls : local list ref) (loop : loop_ctx option) =
  let rec go st = function
    | [] -> Some st
    | s :: rest -> (
      match walk_stmt st s decls loop with
      | None -> None
      | Some st -> go st rest)
  in
  match go st b.stmts with
  | None -> None
  | Some st ->
    (match live_in st (List.rev !decls) with l :: _ -> not_closed l b.close | [] -> ());
    Some (List.filter (fun (l, _) -> not (List.memq l !decls)) st)

and sub_block st b loop =
  let decls = ref [] in
  walk_block st b decls loop

and else_walk st (ec : else_clause option) loop =
  match ec with Some ec -> ignore (sub_block st ec.eblock loop) | None -> ()

(* The branches of an if or match that don't end must agree. *)
and merge (p : pos) (st : (local * hstate) list) (results : (local * hstate) list option list) =
  match List.filter_map Fun.id results with
  | [] -> None
  | first :: rest ->
    List.iter
      (fun (l, _) ->
        let v = state_of first l in
        if List.exists (fun r -> not (same_state (state_of r l) v)) rest then fail "handle_maybe_closed" p [ ("name", l.lname) ])
      st;
    Some first

and loop_body st body (p_end : pos) =
  let ctx = { start = st; inner = [] } in
  let decls = ref [] in
  (match walk_block st body decls (Some ctx) with
   | Some st' ->
     List.iter
       (fun (l, v) -> if not (same_state (state_of st' l) (Some v)) then fail "handle_closed_in_loop" p_end [ ("name", l.lname) ])
       st
   | None -> ());
  Some st

and leave st (p : pos) =
  match List.filter (fun (_, v) -> v = Live) st with (l, _) :: _ -> not_closed l p | [] -> None

and walk_stmt st (s : stmt) decls loop =
  match s.s with
  | S_decl d -> (
    let st = walk_expr st d.init in
    else_walk st d.els loop;
    match (d.dty, d.dlocal) with
    | Handle _, Some l ->
      decls := l :: !decls;
      (match loop with Some c -> c.inner <- l :: c.inner | None -> ());
      Some (st @ [ (l, Live) ])
    | _ -> Some st)
  | S_assign (p, _, v) -> Some (walk_expr (walk_path st p) v)
  | S_discard v -> Some (walk_expr st v)
  | S_call (c, els) ->
    let st = walk_expr st c in
    if is_exit_call c then None
    else begin
      else_walk st els loop;
      Some st
    end
  | S_if i -> walk_if st s.spos i loop
  | S_while (cond, body) -> loop_body (walk_expr st cond) body body.close
  | S_for f -> loop_body (walk_expr (walk_expr st f.lo) f.hi) f.fbody f.fbody.close
  | S_match (v, arms, els, _) ->
    let st = walk_expr st v in
    let rs = List.map (fun a -> sub_block st a.ablock loop) arms in
    let rs = match els with Some (_, b) -> rs @ [ sub_block st b loop ] | None -> rs in
    merge s.spos st rs
  | S_return eo ->
    let st =
      match eo with
      | Some e -> (
        match handle_local e with
        | Some l -> (
          match state_of st l with
          | Some (Consumed line) ->
            fail "handle_used_after_close" e.epos [ ("name", l.lname); ("line", string_of_int line) ]
          | _ -> set st l (Consumed e.epos.line))
        | None -> walk_expr st e)
      | None -> st
    in
    leave st s.spos
  | S_fail e -> leave (walk_expr st e) s.spos
  | S_break | S_continue -> (
    match loop with
    | None -> None
    | Some c ->
      (match live_in st (List.rev c.inner) with l :: _ -> not_closed l s.spos | [] -> ());
      List.iter
        (fun (l, v) -> if not (same_state (state_of st l) (Some v)) then fail "handle_closed_in_loop" s.spos [ ("name", l.lname) ])
        c.start;
      None)

and walk_if st (p : pos) (i : if_stmt) loop =
  let st = walk_expr st i.cond in
  let r1 = sub_block st i.then_ loop in
  let r2 =
    match i.else_ with
    | None -> Some st
    | Some (Else_block b) -> sub_block st b loop
    | Some (Else_if (p2, i2)) -> walk_if st p2 i2 loop
  in
  merge p st [ r1; r2 ]

(* ---------------------------------------------------------- one function *)

(* Every parameter, let and var of a body, in source order. *)
let declarations (params : param list) (body : block) =
  let acc = ref (List.rev_map (fun p -> (p.pname, p.ppos)) params) in
  let rec block b = List.iter stmt b.stmts
  and els = function Some ec -> block ec.eblock | None -> ()
  and stmt s =
    match s.s with
    | S_decl d -> acc := (d.name, d.npos) :: !acc; els d.els
    | S_call (_, e) -> els e
    | S_if i -> if_ i
    | S_while (_, b) -> block b
    | S_for f -> block f.fbody
    | S_match (_, arms, e, _) ->
      List.iter (fun a -> block a.ablock) arms;
      (match e with Some (_, b) -> block b | None -> ())
    | _ -> ()
  and if_ i =
    block i.then_;
    match i.else_ with None -> () | Some (Else_block b) -> block b | Some (Else_if (_, i)) -> if_ i
  in
  block body;
  List.rev !acc

(* The signature of a function, with its types resolved silently. *)
let silent_sig (mi : Prog.modinfo) (f : func) : fsig =
  enter mi;
  let quiet te = resolve_type ignore ~slice_ok:true ~unknown:true te in
  { smod = mi.mpath; sname = f.fname_;
    sparams = List.map (fun p -> (p.pmode, quiet p.pty, p.pname)) f.params;
    sret = (match f.ret with Some te -> resolve_type ignore ~unknown:true te | None -> Void);
    sfails = (match f.fails with Some te -> Some (resolve_type ignore te) | None -> None);
    stext = "" }

let check_body (mi : Prog.modinfo) ~fn_name ~fkey ~(params : param list) ~ret ~fails (body : block) =
  enter mi;
  let env =
    { ret = Void; fails = None; fn_name; fkey; all_decls = declarations params body; declared = Hashtbl.create 16;
      ended = Hashtbl.create 16; locals = []; loop_depth = 0; own_decl = None }
  in
  (* 7.1: the signature, left to right *)
  let scope =
    List.fold_left
      (fun scope p ->
        let kind = L_param p.pmode in
        collect (fun rep -> ignore (declare { env with locals = [] } ~report:rep p.pname p.ppos kind Poison ""));
        let t = collect (fun rep -> resolve_type rep ~slice_ok:true ~example:p.pname p.pty) in
        (match (p.pmode, t) with
         | M_sink, Handle _ | _, Poison -> ()
         | M_sink, _ -> fail "mode_mismatch.sink_param" p.ppos [ ("type", show t) ]
         | M_let, Handle _ -> fail "mode_mismatch.handle_param" p.ppos [ ("name", p.pname); ("t", p.pty.ttext) ]
         | _ -> ());
        let l = { lname = p.pname; lty = t; lkind = kind; ltext = p.pty.ttext; lpos = p.ppos; read = false; assigned = false } in
        env.locals <- l :: env.locals;
        l :: scope)
      [] params
  in
  let ret_t =
    match ret with
    | Some te -> collect (fun rep -> resolve_type rep ~example:"name" te)
    | None -> Void
  in
  let fails_t =
    match fails with
    | Some te ->
      let t = collect (fun rep -> resolve_type rep te) in
      (match t with Enum _ -> () | _ -> fail "type_mismatch.fails_type" te.tpos [ ("type", show t) ]);
      Some t
    | None -> None
  in
  let env = { env with ret = ret_t; fails = fails_t } in
  (* 7.2: the body *)
  let ends = check_block env scope body in
  (* 7.4: the handle walk *)
  let sinks = List.filter (fun l -> match (l.lkind, l.lty) with L_param M_sink, Handle _ -> true | _ -> false) (List.rev scope) in
  let decls = ref (List.rev sinks) in
  ignore (walk_block (List.map (fun l -> (l, Live)) sinks) body decls None);
  (* 7.5 *)
  List.iter
    (fun l ->
      let nv = [ ("name", l.lname) ] in
      if not (l.read || (l.lkind = L_param M_inout && l.assigned)) then
        fail
          (match l.lkind with
           | L_param _ -> (match l.lty with Handle _ -> "unused_variable.handle_parameter" | _ -> "unused_variable.parameter")
           | _ -> if l.assigned then "unused_variable.write_only" else "unused_variable.local")
          l.lpos nv;
      if l.lkind = L_var && not l.assigned then fail "var_never_assigned" l.lpos (("t", l.ltext) :: nv))
    (List.rev env.locals);
  (* 7.6 *)
  if ret <> None && not ends then fail "missing_return" body.close [ ("fn", fn_name); ("type", show ret_t) ]

(* --------------------------------------------------------- the program *)

type mode = Build | Test

let test_key i = "\000test " ^ string_of_int i

let check_program (p : Prog.t) ~(mode : mode) ~(program : bool) =
  prog := p;
  Hashtbl.reset used_uses;
  edges := [];
  let mods = p.modules in
  (* 3. use declarations *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (u : use_decl) ->
          let first_pos = snd (List.hd u.uparts) in
          let last, last_pos = List.nth u.uparts (List.length u.uparts - 1) in
          let path = String.concat "." (List.map fst u.uparts) in
          if p.single then fail "unknown_module.single_file" first_pos [];
          if Prog.find_module p path = None then
            fail "unknown_module" first_pos [ ("module", path); ("modules", modules_text ()) ];
          if path = mi.mpath then fail "unknown_module.self" first_pos [];
          (match List.find_opt (fun (n, _, _) -> n = last) mi.use_names with
           | Some (_, _, q) -> fail "duplicate_use" first_pos [ ("module", last); ("line", string_of_int q.line) ]
           | None -> ());
          (match B.reserved_key last with
           | Some k -> fail k last_pos [ ("name", last); ("kind", "module name") ]
           | None -> ());
          mi.use_names <- mi.use_names @ [ (last, path, first_pos) ])
        mi.ast.uses)
    mods;
  (* module_cycle *)
  let uses_of path = match Prog.find_module p path with Some mi -> List.map (fun (_, t, _) -> t) mi.use_names | None -> [] in
  let path_back from target =
    (* the shortest use path from [from] to [target], breadth first *)
    let seen = Hashtbl.create 8 in
    let rec bfs = function
      | [] -> None
      | (n, trail) :: rest ->
        if n = target then Some (List.rev trail)
        else if Hashtbl.mem seen n then bfs rest
        else begin
          Hashtbl.replace seen n ();
          bfs (rest @ List.map (fun x -> (x, x :: trail)) (uses_of n))
        end
    in
    bfs [ (from, [ from ]) ]
  in
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (_, target, pos) ->
          match path_back target mi.mpath with
          | Some trail ->
            let cycle = mi.mpath :: trail in
            fail "module_cycle" pos [ ("path", String.concat " \u{2192} " (List.map ticked cycle)) ]
          | None -> ())
        mi.use_names)
    mods;
  (* 4. item names *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun it ->
          let entry =
            match it with
            | I_fn f -> Some (f.fname_, f.fpos_, Prog.Fn { f; sg = silent_sig mi f })
            | I_struct s -> Some (s.sname, s.spos_, Prog.St { sname = s.sname; spos = s.spos_; spub = s.spub; sfields = s.fields })
            | I_enum e -> Some (e.ename, e.epos_, Prog.En { ename = e.ename; epos = e.epos_; epub = e.epub; variants = e.variants })
            | I_const c ->
              Some (c.cname, c.cpos, Prog.Co { cname = c.cname; cpos = c.cpos; cpub = c.cpub; cty_text = c.cty; cvalue = c.cvalue; cty = Poison })
            | I_test _ -> None
          in
          match entry with
          | None -> ()
          | Some (name, pos, info) ->
            (match B.reserved_key name with
             | Some k -> fail k pos [ ("name", name); ("kind", Prog.item_kind info) ]
             | None -> ());
            (match Words.check name with Some (k, vars) -> fail k pos vars | None -> ());
            (match List.find_opt (fun (n, _, _) -> n = name) mi.use_names with
             | Some (_, _, q) ->
               fail "duplicate_name" pos [ ("name", name); ("kind", "module name"); ("line", string_of_int q.line) ]
             | None -> ());
            (match Hashtbl.find_opt mi.items name with
             | Some (Prog.Fn _ as old) when (match info with Prog.Fn _ -> true | _ -> false) ->
               fail "duplicate_function" pos [ ("name", name); ("line", string_of_int (Prog.item_pos old).line) ]
             | Some old ->
               fail "duplicate_name" pos
                 [ ("name", name); ("kind", Prog.item_kind old); ("line", string_of_int (Prog.item_pos old).line) ]
             | None -> ());
            Hashtbl.replace mi.items name info;
            mi.order <- mi.order @ [ (name, info) ])
        mi.ast.items)
    mods;
  (* the signatures again, now that every item is known *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      List.iter (fun (_, it) -> match it with Prog.Fn r -> r.sg <- silent_sig mi r.f | _ -> ()) mi.order)
    mods;
  (* tests, in check order; duplicate_test *)
  let tests = ref [] in
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (function
          | I_test t ->
            (match List.find_opt (fun (x : Prog.test) -> x.tmod = mi.mpath && x.desc = t.desc) !tests with
             | Some old ->
               let b = Buffer.create 16 in
               List.iter (fun cp -> Buffer.add_utf_8_uchar b (Uchar.of_int cp)) t.desc;
               fail "duplicate_test" t.dpos [ ("desc", Buffer.contents b); ("line", string_of_int old.dpos.line) ]
             | None -> ());
            tests := !tests @ [ { Prog.tmod = mi.mpath; desc = t.desc; dpos = t.dpos; tbody = t.tbody; index = List.length !tests } ]
          | _ -> ())
        mi.ast.items)
    mods;
  p.tests <- !tests;
  (* enums and the built-in error enums *)
  List.iter (fun (n, vs) -> Hashtbl.replace p.enums { tmod = ""; tname = n } vs) error_enums;
  List.iter
    (fun (mi : Prog.modinfo) ->
      List.iter
        (fun (_, it) ->
          match it with
          | Prog.En e -> Hashtbl.replace p.enums { tmod = mi.mpath; tname = e.ename } (List.map fst e.variants)
          | _ -> ())
        mi.order)
    mods;
  (* 5. struct and enum declarations *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (_, it) ->
          match it with
          | Prog.St s ->
            let seen = Hashtbl.create 8 in
            List.iter
              (fun (n, np, _) ->
                (match Words.check n with Some (k, vars) -> fail k np vars | None -> ());
                if Hashtbl.mem seen n then fail "duplicate_field" np [ ("field", n) ];
                Hashtbl.replace seen n ())
              s.sfields;
            let fs =
              List.map (fun (n, _, te) -> (n, collect (fun rep -> resolve_value_type rep ~example:n te))) s.sfields
            in
            Hashtbl.replace p.structs { tmod = mi.mpath; tname = s.sname } fs
          | Prog.En e ->
            let seen = Hashtbl.create 8 in
            List.iter
              (fun (n, np) ->
                (match Words.check n with Some (k, vars) -> fail k np vars | None -> ());
                if Hashtbl.mem seen n then fail "duplicate_variant" np [ ("variant", n) ];
                Hashtbl.replace seen n ())
              e.variants
          | _ -> ())
        mi.order)
    mods;
  (* recursive_type *)
  let rec structs_in = function
    | Struct r -> [ r ]
    | Array (_, t) | Opt t -> structs_in t
    | _ -> []
  in
  let rec reaches seen (r : tref) target =
    r = target
    || (not (List.mem r seen))
       && List.exists (fun (_, t) -> List.exists (fun r' -> reaches (r :: seen) r' target) (structs_in t)) (fields_of r)
  in
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (_, it) ->
          match it with
          | Prog.St s ->
            let me = { tmod = mi.mpath; tname = s.sname } in
            List.iter2
              (fun (n, _, (te : texpr)) (_, t) ->
                if List.exists (fun r -> reaches [] r me) (structs_in t) then
                  fail "recursive_type" te.tpos [ ("struct", s.sname); ("field", n) ])
              s.sfields (fields_of me)
          | _ -> ())
        mi.order)
    mods;
  (* 6. constants *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (_, it) ->
          match it with
          | Prog.Co c ->
            let t = collect (fun rep -> resolve_value_type rep ~example:c.cname c.cty_text) in
            (* not_constant: the first part that isn't a literal *)
            let rec literal (e : expr) =
              ignore (struct_call [] e);
              match lit_of e with
              | Some _ -> ()
              | None -> (
                match e.e with
                | E_bool _ -> ()
                | E_call ({ root = "bytes_of"; parts = []; _ }, _, [ { mode = M_let; value = { e = E_str _; _ }; _ } ]) -> ()
                | E_array es -> List.iter literal es
                | E_struct (_, _, fs, _) -> List.iter (fun f -> literal f.fvalue) fs
                | E_path pth when is_variant_path pth -> ()
                | _ -> fail "not_constant" e.epos [])
            and is_variant_path (pth : path) =
              match (local_item pth.root, pth.parts) with
              | Some (Prog.En _), [ P_field _ ] -> true
              | None, [ P_field (n, _); P_field _ ] -> (
                match use_target pth.root with
                | Some path -> (match Prog.item p path n with Some (Prog.En _) -> true | _ -> false)
                | None -> false)
              | _ -> false
            in
            literal c.cvalue;
            pending := [];
            let env = { (empty_env ()) with fn_name = c.cname } in
            coerce env [] (C_decl c.cname) c.cvalue t;
            flush ();
            c.cty <- t
          | _ -> ())
        mi.order)
    mods;
  (* 7. functions and tests, in module order and source order *)
  fn_counter := 0;
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun it ->
          incr fn_counter;
          match it with
          | I_fn f ->
            check_body mi ~fn_name:f.fname_ ~fkey:(mi.mpath, f.fname_) ~params:f.params ~ret:f.ret ~fails:f.fails f.body
          | I_test t ->
            let tt = List.find (fun (x : Prog.test) -> x.tmod = mi.mpath && x.dpos = t.dpos) p.tests in
            check_body mi ~fn_name:Diag.test_marker ~fkey:(mi.mpath, test_key tt.index) ~params:[] ~ret:None ~fails:None t.tbody
          | _ -> ())
        mi.ast.items)
    mods;
  (* 8. unused_use *)
  List.iter
    (fun (mi : Prog.modinfo) ->
      enter mi;
      List.iter
        (fun (u, path, pos) ->
          if not (Hashtbl.mem used_uses (mi.mpath, u)) then fail "unused_use" pos [ ("module", path) ])
        mi.use_names)
    mods;
  (* 9. main *)
  (match Prog.find_module p "main" with
   | None -> if program && mode = Build then begin Diag.current_file := "motl.toml"; fail "missing_main" { line = 1; col = 1 } [] end
   | Some mi -> (
     enter mi;
     match Hashtbl.find_opt mi.items "main" with
     | Some (Prog.Fn { f; _ }) ->
       if f.params <> [] then fail "bad_main.parameters" f.fpos_ [];
       if f.ret <> None then fail "bad_main.result" f.fpos_ [];
       if f.fails <> None then fail "bad_main.fails" f.fpos_ []
     | _ -> if program && mode = Build then fail "missing_main" mi.end_pos []));
  (* 10. recursion *)
  let es =
    List.stable_sort
      (fun (_, _, (p1 : pos), _, i1) (_, _, (p2 : pos), _, i2) -> compare (i1, p1.line, p1.col) (i2, p2.line, p2.col))
      (List.rev !edges)
  in
  let reaches_fn from target =
    let seen = Hashtbl.create 16 in
    let rec go n =
      n = target
      || (not (Hashtbl.mem seen n))
         && begin
           Hashtbl.replace seen n ();
           List.exists (fun (a, b, _, _, _) -> a = n && go b) es
         end
    in
    go from
  in
  match List.find_opt (fun (caller, callee, _, _, _) -> reaches_fn callee caller) es with
  | Some (caller, callee, pos, file, _) ->
    Diag.current_file := file;
    if caller = callee then fail "recursion.self" pos [ ("fn", snd caller) ]
    else fail "recursion.cycle" pos [ ("fn", snd caller); ("callee", snd callee) ]
  | None -> ()
