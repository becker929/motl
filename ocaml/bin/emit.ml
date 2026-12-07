(* SPEC section 14: emit C99 for a checked program. Every call is evaluated
   into its own temporary, left to right, before the statement that uses
   it; every line of a function body has its own #line directive. *)

open Ast
open Ty

(* ------------------------------------------------------------- C strings *)

(* A C string literal: printable ASCII as is, except '"', '\' and '?';
   every other byte as a 3-digit octal escape. *)
let c_string (bytes : string) : string =
  let b = Buffer.create (String.length bytes + 2) in
  Buffer.add_char b '"';
  String.iter
    (fun c ->
      let k = Char.code c in
      if k >= 0x20 && k <= 0x7e && c <> '"' && c <> '\\' && c <> '?' then Buffer.add_char b c
      else Buffer.add_string b (Printf.sprintf "\\%03o" k))
    bytes;
  Buffer.add_char b '"';
  Buffer.contents b

let utf8 (cps : int list) =
  let b = Buffer.create 16 in
  List.iter (fun cp -> Buffer.add_utf_8_uchar b (Uchar.of_int cp)) cps;
  Buffer.contents b

(* ------------------------------------------------------------------ types *)

let prog : Prog.t ref = ref { Prog.modules = []; single = true; structs = Hashtbl.create 1; enums = Hashtbl.create 1; tests = [] }

let types_buf = Buffer.create 4096
let defined : (string, unit) Hashtbl.t = Hashtbl.create 32

let struct_c r = Prog.c_item_name r.tmod r.tname

let rec mangle = function
  | Int k -> iname k
  | Float k -> fname k
  | Bool -> "b"
  | Enum _ -> "u32"
  | Handle h -> "h" ^ hname h
  | Array (n, t) -> "a" ^ Int64.to_string n ^ "_" ^ mangle t
  | Opt t -> "o" ^ mangle t
  | Slice t -> "r" ^ mangle t
  | Struct r -> "s" ^ struct_c r
  | _ -> "x"

(* The C type of a MotL type. Slices are read-only views unless [writable]. *)
let rec cty ?(writable = false) (t : ty) : string =
  match t with
  | Int I8 -> "int8_t" | Int I16 -> "int16_t" | Int I32 -> "int32_t" | Int I64 -> "int64_t"
  | Int U8 -> "uint8_t" | Int U16 -> "uint16_t" | Int U32 -> "uint32_t" | Int U64 -> "uint64_t"
  | Float F32 -> "float"
  | Float F64 -> "double"
  | Bool -> "bool"
  | Enum _ -> "uint32_t"
  | Handle H_file -> "motl_file"
  | Handle H_listener -> "motl_listener"
  | Handle H_conn -> "motl_conn"
  | Void -> "void"
  | Array (n, el) ->
    let name = "t_0" ^ mangle t in
    define name (fun () -> Printf.sprintf "struct %s {\n    %s t_0[%Ld];\n};\n" name (cty el) n);
    "struct " ^ name
  | Opt el ->
    let name = "t_0" ^ mangle t in
    define name (fun () -> Printf.sprintf "struct %s {\n    bool t_0;\n    %s t_1;\n};\n" name (cty el));
    "struct " ^ name
  | Slice el ->
    let name = (if writable then "t_0w" else "t_0r") ^ mangle el in
    define name (fun () ->
        Printf.sprintf "struct %s {\n    %s%s *t_0;\n    uint64_t t_1;\n};\n" name
          (if writable then "" else "const ") (cty el));
    "struct " ^ name
  | Struct r ->
    let name = struct_c r in
    define name (fun () ->
        let fields = match Hashtbl.find_opt !prog.structs r with Some f -> f | None -> [] in
        let lines = List.map (fun (f, ft) -> Printf.sprintf "    %s v_%s;\n" (cty ft) f) fields in
        Printf.sprintf "struct %s {\n%s};\n" name (String.concat "" lines));
    "struct " ^ name
  | Lit_int | Lit_float | Str_lit | Poison | Unknown _ | Group _ -> "int64_t"

(* Defines a C struct once, after the types it needs. *)
and define name (body : unit -> string) =
  if not (Hashtbl.mem defined name) then begin
    Hashtbl.replace defined name ();
    let text = body () in
    Buffer.add_string types_buf ("\n" ^ text)
  end

let is_aggregate = function Array _ | Opt _ | Struct _ | Handle _ | Slice _ -> true | _ -> false

let zero t = if is_aggregate t then "{0}" else match t with Bool -> "false" | Float _ -> "0" | _ -> "0"

(* ---------------------------------------------------------------- literals *)

let c_int (k : ikind) neg (mag : int64) =
  if mag = 0L then "0"
  else if neg then
    if k = I64 && mag = Int64.min_int then "INT64_MIN" else Printf.sprintf "(-%Lu)" mag
  else if signed k then Printf.sprintf "%Lu" mag
  else Printf.sprintf "%Luu" mag

let c_float k neg text = (if neg then "(-" else "") ^ text ^ (if k = F32 then "f" else "") ^ if neg then ")" else ""

(* ---------------------------------------------------------- function state *)

let out = Buffer.create 65536
let depth = ref 1
let cur_line = ref 1
let line_path = ref ""
let temp = ref 0
let used_consts : (string * string, unit) Hashtbl.t = Hashtbl.create 16
let consts_buf = Buffer.create 1024

(* One line of a function body, with its #line directive. *)
let line s =
  Printf.bprintf out "#line %d %s\n%s%s\n" !cur_line (c_string !line_path) (String.make (4 * !depth) ' ') s

let fresh () = incr temp; Printf.sprintf "t_%d" !temp

let tmp ctype rhs =
  let t = fresh () in
  line (Printf.sprintf "%s %s = %s;" ctype t rhs);
  t

let cur_mod : Prog.modinfo option ref = ref None
let cur_fails = ref false
let cur_ret = ref Void

let where (p : Diag.pos) =
  let m = match !cur_mod with Some m -> m | None -> failwith "no module" in
  if m.file = "" then Printf.sprintf "%d:%d" p.line p.col else Printf.sprintf "%s:%d:%d" m.file p.line p.col

(* ------------------------------------------------------------- constants *)

let rec const_init (e : expr) : string =
  match Check.lit_of e with
  | Some (Check.L_int (neg, digits)) -> (
    let mag = Check.size_of digits in
    match e.ety with
    | Int k -> c_int k neg mag
    | Float k -> c_float k neg (Printf.sprintf "%Lu.0" mag)
    | _ -> "0")
  | Some (Check.L_float (neg, text)) -> (match e.ety with Float k -> c_float k neg text | _ -> text)
  | None -> (
    match e.e with
    | E_bool b -> if b then "true" else "false"
    | E_path { res = R_variant (_, i); _ } -> Printf.sprintf "%du" i
    | E_call (_, _, [ { value = { e = E_str cps; _ }; _ } ]) ->
      let s = utf8 cps in
      "{ { " ^ String.concat ", " (List.init (String.length s) (fun i -> string_of_int (Char.code s.[i]))) ^ " } }"
    | E_array es -> "{ { " ^ String.concat ", " (List.map const_init es) ^ " } }"
    | E_struct (_, _, fs, _) -> "{ " ^ String.concat ", " (List.map (fun f -> const_init f.fvalue) fs) ^ " }"
    | _ -> "0")

let use_const mpath name =
  if not (Hashtbl.mem used_consts (mpath, name)) then begin
    Hashtbl.replace used_consts (mpath, name) ();
    match Prog.item !prog mpath name with
    | Some (Prog.Co c) ->
      let ct = cty c.cty in
      Printf.bprintf consts_buf "static const %s %s = %s;\n" ct (Prog.c_item_name mpath name) (const_init c.cvalue)
    | _ -> ()
  end

(* ------------------------------------------------------------ expressions *)

let field_type r f =
  match Hashtbl.find_opt !prog.structs r with
  | Some fs -> ( match List.assoc_opt f fs with Some t -> t | None -> Poison)
  | None -> Poison

let local_ref (l : local) =
  match (l.lkind, l.lty) with
  | L_param M_inout, Slice _ -> "v_" ^ l.lname
  | L_param M_inout, _ -> "(*v_" ^ l.lname ^ ")"
  | _ -> "v_" ^ l.lname

let length_of base = function Array (n, _) -> Printf.sprintf "%Luu" n | _ -> base ^ ".t_1"

(* Is this a call to a user function, which may change its inout
   arguments? *)
let rec has_user_call (e : expr) =
  match e.e with
  | E_call ({ res = R_fn _; _ }, _, _) -> true
  | E_call (p, _, args) -> path_calls p || List.exists (fun (a : arg) -> has_user_call a.value) args
  | E_some v | E_conv (_, _, v) -> has_user_call v
  | E_array es -> List.exists has_user_call es
  | E_struct (_, _, fs, _) -> List.exists (fun f -> has_user_call f.fvalue) fs
  | E_path p -> path_calls p
  | _ -> false

and path_calls p =
  List.exists
    (function
      | P_field _ -> false
      | P_index (_, i) -> has_user_call i
      | P_slice (_, lo, _, hi) -> has_user_call lo || has_user_call hi)
    p.parts

let rec drop n l = if n <= 0 then l else match l with [] -> [] | _ :: r -> drop (n - 1) r

(* The C place of a path (all of its parts), and its type. Index checks are
   emitted on the way. *)
let rec place (p : path) : string * ty =
  let base, t =
    match p.res with
    | R_local l -> (local_ref l, l.lty)
    | R_const (mp, n) ->
      use_const mp n;
      let t = match Prog.item !prog mp n with Some (Prog.Co c) -> c.cty | _ -> Poison in
      (Prog.c_item_name mp n, t)
    | R_variant (r, i) -> (Printf.sprintf "%du" i, Enum r)
    | _ -> failwith ("unresolved path " ^ p.ptext)
  in
  parts base t (drop p.skip p.parts)

and parts base t = function
  | [] -> (base, t)
  | P_field (f, _) :: rest -> (
    match t with
    | Struct r -> parts (base ^ ".v_" ^ f) (field_type r f) rest
    | _ -> failwith "field of a non-struct")
  | P_index (_, ie) :: rest ->
    let i = ex ie in
    let k = tmp "uint64_t" (Printf.sprintf "motl_check_index(%s, %s)" i (length_of base t)) in
    let el = match t with Array (_, el) | Slice el -> el | _ -> Poison in
    parts (Printf.sprintf "%s.t_0[%s]" base k) el rest
  | P_slice _ :: _ -> failwith "slice inside a path"

(* A slice argument: a path ending in [lo..hi], or a slice parameter. *)
and slice_arg ~writable (v : expr) : string =
  let el = match v.ety with Slice el -> el | _ -> Poison in
  let st = cty ~writable (Slice el) in
  match v.e with
  | E_path p -> (
    match List.rev p.parts with
    | P_slice (_, lo, _, hi) :: rev_rest ->
      let base, bt = place { p with parts = List.rev rev_rest } in
      let lo = ex lo in
      let hi = ex hi in
      let s = tmp "uint64_t" (Printf.sprintf "motl_check_slice(%s, %s, %s)" lo hi (length_of base bt)) in
      let n = tmp "uint64_t" (Printf.sprintf "motl_sub_u64(%s, %s)" hi lo) in
      tmp st (Printf.sprintf "{ &%s.t_0[%s], %s }" base s n)
    | _ -> (
      let base, _ = place p in
      match p.res with
      | R_local { lkind = L_param M_inout; _ } when not writable -> tmp st (Printf.sprintf "{ %s.t_0, %s.t_1 }" base base)
      | _ -> base))
  | _ -> failwith "slice argument"

(* Arguments, left to right: (C argument texts). A value that a later
   argument's call could change is copied first. *)
and args_c (params : (mode * ty) list) (args : arg list) ~runtime : string list =
  let rec go acc ps args =
    match (ps, args) with
    | (pm, pt) :: ps, (a : arg) :: rest ->
      let later = List.exists (fun (b : arg) -> has_user_call b.value) rest in
      let texts =
        match (pm, pt) with
        | M_let, Slice _ ->
          let s = slice_arg ~writable:false a.value in
          if runtime then [ s ^ ".t_0"; s ^ ".t_1" ] else [ s ]
        | M_inout, Slice _ ->
          let s = slice_arg ~writable:true a.value in
          if runtime then [ s ^ ".t_0"; s ^ ".t_1" ] else [ s ]
        | M_inout, _ -> [ address a.value ]
        | M_sink, _ -> [ ex a.value ]
        | M_let, _ ->
          let v = ex a.value in
          (match a.value.e with
           | E_path { res = R_local _; _ } when later -> [ tmp (cty pt) v ]
           | _ -> [ v ])
      in
      go (List.rev_append texts acc) ps rest
    | _ -> List.rev acc
  in
  go [] params args

and address (v : expr) : string =
  match v.e with
  | E_path ({ res = R_local ({ lkind = L_param M_inout; _ } as l); parts = []; _ }) -> "v_" ^ l.lname
  | E_path p -> "&" ^ fst (place p)
  | _ -> failwith "address"

(* Operands of a built-in operation, left to right. *)
and operands (args : arg list) : string list =
  let rec go acc = function
    | [] -> List.rev acc
    | (a : arg) :: rest ->
      let later = List.exists (fun (b : arg) -> has_user_call b.value) rest in
      let v = ex a.value in
      let v = match a.value.e with E_path { res = R_local _; _ } when later -> tmp (cty a.value.ety) v | _ -> v in
      go (v :: acc) rest
  in
  go [] args

(* An expression's value as a C atom: a temporary, variable, place or
   literal. Calls are emitted first. *)
and ex (e : expr) : string =
  match Check.lit_of e with
  | Some (Check.L_int (neg, digits)) -> (
    let mag = Check.size_of digits in
    match e.ety with Int k -> c_int k neg mag | _ -> Printf.sprintf "%Lu" mag)
  | Some (Check.L_float (neg, text)) -> (match e.ety with Float k -> c_float k neg text | _ -> text)
  | None -> (
    match e.e with
    | E_int _ | E_float _ -> "0"
    | E_str _ -> failwith "string value"
    | E_bool b -> if b then "true" else "false"
    | E_none -> tmp (cty e.ety) "{0}"
    | E_some v ->
      let a = ex v in
      tmp (cty e.ety) (Printf.sprintf "{ true, %s }" a)
    | E_conv (kw, _, v) -> conversion kw v e.ety
    | E_array es ->
      let atoms = operands (List.map (fun x -> { mode = M_let; mpos = x.epos; value = x; label = ""; label_pos = x.epos }) es) in
      tmp (cty e.ety) ("{ { " ^ String.concat ", " atoms ^ " } }")
    | E_struct (_, _, fs, _) ->
      let atoms = operands (List.map (fun f -> { mode = M_let; mpos = f.fpos; value = f.fvalue; label = ""; label_pos = f.fpos }) fs) in
      tmp (cty e.ety) ("{ " ^ String.concat ", " atoms ^ " }")
    | E_path p -> fst (place p)
    | E_call (p, _, args) -> (
      match p.res with
      | R_fn sg ->
        let atoms = args_c (List.map (fun (m, t, _) -> (m, t)) sg.sparams) args ~runtime:false in
        let call = Printf.sprintf "%s(%s)" (Prog.c_item_name sg.smod sg.sname) (String.concat ", " atoms) in
        if sg.sret = Void then (line (call ^ ";"); "") else tmp (cty sg.sret) call
      | R_builtin name -> builtin e name args
      | _ -> failwith "unresolved call"))

and conversion kw (v : expr) (target : ty) : string =
  let a = ex v in
  let tn = function Int k -> iname k | Float k -> fname k | _ -> "" in
  match (v.ety, target) with
  | Enum _, Int U32 -> tmp "uint32_t" a
  | Enum _, Int k -> tmp (cty target) (Printf.sprintf "motl_as_u32_%s(%s)" (iname k) a)
  | from, Enum r ->
    let n = match Hashtbl.find_opt !prog.enums r with Some vs -> List.length vs | None -> 0 in
    let u = if from = Int U32 then tmp "uint32_t" a else tmp "uint32_t" (Printf.sprintf "motl_as_%s_u32(%s)" (tn from) a) in
    let ok = tmp "bool" (Printf.sprintf "%s < %du" u n) in
    line (Printf.sprintf "if (!%s) motl_trap(MOTL_TRAP_CONVERSION);" ok);
    u
  | from, _ ->
    let kw = if kw = "convert" then "as" else kw in
    tmp (cty target) (Printf.sprintf "motl_%s_%s_%s(%s)" kw (tn from) (tn target) a)

and builtin (e : expr) name (args : arg list) : string =
  let arg i = (List.nth args i).value in
  let g = match args with a :: _ -> a.value.ety | [] -> Poison in
  let runtime_call ?(ret = Void) cname texts =
    let call = Printf.sprintf "%s(%s)" cname (String.concat ", " texts) in
    if ret = Void then (line (call ^ ";"); "") else tmp (cty ret) call
  in
  match name with
  | "print" -> (
    match (arg 0).e with
    | E_str cps ->
      let s = utf8 cps in
      line (Printf.sprintf "motl_print(%s, %d);" (c_string s) (String.length s));
      ""
    | _ -> failwith "print")
  | "bytes_of" -> (
    match (arg 0).e with
    | E_str cps ->
      let s = utf8 cps in
      tmp (cty e.ety) ("{ { " ^ String.concat ", " (List.init (String.length s) (fun i -> string_of_int (Char.code s.[i]))) ^ " } }")
    | _ -> failwith "bytes_of")
  | "length" -> (
    let v = arg 0 in
    match v.ety with
    | Array (n, _) ->
      (match v.e with
       | E_path p -> let b, _ = place p in line (Printf.sprintf "(void)%s;" b)
       | _ -> ignore (ex v));
      Printf.sprintf "%Luu" n
    | _ ->
      let s = slice_arg ~writable:false v in
      s ^ ".t_1")
  | "is_some" -> ex (arg 0) ^ ".t_0"
  | "fill" ->
    let v = ex (arg 0) in
    let n = match e.ety with Array (n, _) -> n | _ -> 0L in
    let t = tmp (cty e.ety) "{0}" in
    let i = tmp "uint64_t" "0" in
    line "while (1) {";
    incr depth;
    let c = tmp "bool" (Printf.sprintf "%s < %Luu" i n) in
    line (Printf.sprintf "if (!%s) break;" c);
    line (Printf.sprintf "%s.t_0[%s] = %s;" t i v);
    line (Printf.sprintf "%s = motl_add_u64(%s, 1u);" i i);
    decr depth;
    line "}";
    t
  | "swap_elements" ->
    let base, bt =
      match (arg 0).e with E_path p -> place p | _ -> failwith "swap"
    in
    let i = ex (arg 1) in
    let j = ex (arg 2) in
    let len = length_of base bt in
    let a = tmp "uint64_t" (Printf.sprintf "motl_check_index(%s, %s)" i len) in
    let b = tmp "uint64_t" (Printf.sprintf "motl_check_index(%s, %s)" j len) in
    let el = match bt with Array (_, el) | Slice el -> el | _ -> Poison in
    let x = tmp (cty el) (Printf.sprintf "%s.t_0[%s]" base a) in
    line (Printf.sprintf "%s.t_0[%s] = %s.t_0[%s];" base a base b);
    line (Printf.sprintf "%s.t_0[%s] = %s;" base b x);
    ""
  | "and" | "or" ->
    let xs = operands args in
    tmp "bool" (String.concat (if name = "and" then " && " else " || ") xs)
  | "not" -> tmp "bool" ("!" ^ List.hd (operands args))
  | "print_i64" | "print_u64" | "print_bool" | "exit" | "sleep_milliseconds" ->
    runtime_call ("motl_" ^ Builtins.runtime_name name) (operands args)
  | "print_bytes" -> runtime_call "motl_print_bytes" (let s = slice_arg ~writable:false (arg 0) in [ s ^ ".t_0"; s ^ ".t_1" ])
  | "connection_abort" ->
    (* the one runtime function that takes a handle and can't fail *)
    runtime_call "motl_conn_abort" (args_c [ (M_sink, Handle H_conn) ] args ~runtime:true)
  | "clock_monotonic_nanoseconds" -> runtime_call ~ret:(Int U64) "motl_clock_mono_ns" []
  | "expect" -> runtime_call "motl_expect" (operands args @ [ c_string (where e.epos) ])
  | "expect_equal" ->
    let suffix = match g with Bool -> "bool" | Int k when signed k -> "i64" | _ -> "u64" in
    runtime_call ("motl_expect_eq_" ^ suffix) (operands args @ [ c_string (where e.epos) ])
  | _ -> (
    let xs = operands args in
    let bin op = match xs with [ a; b ] -> tmp (cty g) (Printf.sprintf "%s %s %s" a op b) | _ -> failwith op in
    let cmp op =
      match xs with
      | [ a; b ] ->
        (* comparisons work on temporaries of the operands' type *)
        let a = tmp (cty g) a in
        let b = tmp (cty g) b in
        tmp "bool" (Printf.sprintf "%s %s %s" a op b)
      | _ -> failwith op
    in
    match (name, g) with
    | ("add" | "subtract" | "multiply"), Float _ -> bin (match name with "add" -> "+" | "subtract" -> "-" | _ -> "*")
    | "divide", _ -> bin "/"
    | "negate", Float _ -> tmp (cty g) ("-(" ^ List.hd xs ^ ")")
    | "fused_multiply_add", Float k -> tmp (cty g) (Printf.sprintf "motl_fma_%s(%s)" (fname k) (String.concat ", " xs))
    | "equal", _ -> cmp "=="
    | "not_equal", _ -> cmp "!="
    | "less", _ -> cmp "<"
    | "less_or_equal", _ -> cmp "<="
    | "greater", _ -> cmp ">"
    | "greater_or_equal", _ -> cmp ">="
    | _, Int k -> tmp (cty g) (Printf.sprintf "motl_%s_%s(%s)" (Builtins.runtime_name name) (iname k) (String.concat ", " xs))
    | _ -> failwith ("builtin " ^ name))

(* A call to a function that fails: returns (status, result) atoms; the
   result is "" when there is none. *)
let fallible_call (e : expr) : string * string =
  match e.e with
  | E_call (p, _, args) -> (
    let result_of ret =
      if ret = Void then ("", [])
      else
        let r = fresh () in
        line (Printf.sprintf "%s %s = %s;" (cty ret) r (zero ret));
        (r, [ "&" ^ r ])
    in
    match p.res with
    | R_fn sg ->
      let atoms = args_c (List.map (fun (m, t, _) -> (m, t)) sg.sparams) args ~runtime:false in
      let r, out = result_of sg.sret in
      let s = tmp "uint32_t" (Printf.sprintf "%s(%s)" (Prog.c_item_name sg.smod sg.sname) (String.concat ", " (atoms @ out))) in
      (s, r)
    | R_builtin name -> (
      match Builtins.find name with
      | Some (Builtins.Fixed (params, ret, _)) ->
        let atoms =
          if name = "tcp_listen" then begin
            match args with
            | a :: rest ->
              let addr = ex a.value in
              let addr = if List.exists (fun (b : arg) -> has_user_call b.value) rest then tmp (cty a.value.ety) addr else addr in
              List.init 4 (fun i -> Printf.sprintf "%s.t_0[%d]" addr i)
              @ args_c (List.map (fun (m, t, _) -> (m, t)) (List.tl params)) rest ~runtime:true
            | [] -> []
          end
          else args_c (List.map (fun (m, t, _) -> (m, t)) params) args ~runtime:true
        in
        let r, out = result_of ret in
        let s = tmp "uint32_t" (Printf.sprintf "motl_%s(%s)" (Builtins.runtime_name name) (String.concat ", " (atoms @ out))) in
        (s, r)
      | _ -> failwith "fallible builtin")
    | _ -> failwith "fallible call")
  | _ -> failwith "fallible call"

(* ------------------------------------------------------------ statements *)

let rec block (b : block) = List.iter stmt b.stmts

and at (p : Diag.pos) = cur_line := p.line

and braces f =
  incr depth;
  f ();
  decr depth

(* The else block of a failing call whose status is [s]. *)
and else_of_status s (ec : else_clause) =
  let l = !cur_line in
  line (Printf.sprintf "if (%s != 0u) {" s);
  braces (fun () ->
      (match ec.blocal with
       | Some bl -> line (Printf.sprintf "uint32_t v_%s = motl_sub_u32(%s, 1u);" bl.lname s)
       | None -> ());
      block ec.eblock);
  cur_line := l;
  line "}"

and stmt (s : stmt) =
  at s.spos;
  match s.s with
  | S_decl d -> (
    let name = "v_" ^ d.name in
    match d.els with
    | None -> line (Printf.sprintf "%s %s = %s;" (cty d.dty) name (ex d.init))
    | Some ec -> (
      match d.init.e with
      | E_call ({ res = R_fn { sfails = Some _; _ }; _ }, _, _) ->
        let st, r = fallible_call d.init in
        else_of_status st ec;
        line (Printf.sprintf "%s %s = %s;" (cty d.dty) name r)
      | E_call ({ res = R_builtin bn; _ }, _, _)
        when (match Builtins.find bn with Some (Builtins.Fixed (_, _, Some _)) -> true | _ -> false) ->
        let st, r = fallible_call d.init in
        else_of_status st ec;
        line (Printf.sprintf "%s %s = %s;" (cty d.dty) name r)
      | _ ->
        let o = ex d.init in
        let l = !cur_line in
        line (Printf.sprintf "if (!%s.t_0) {" o);
        braces (fun () -> block ec.eblock);
        cur_line := l;
        line "}";
        line (Printf.sprintf "%s %s = %s.t_1;" (cty d.dty) name o)))
  | S_assign (p, _, v) ->
    let target, _ = place p in
    let value = ex v in
    line (Printf.sprintf "%s = %s;" target value)
  | S_discard v ->
    let a = ex v in
    if a <> "" then line (Printf.sprintf "(void)%s;" a)
  | S_call (c, els) -> (
    match els with
    | None -> ignore (ex c)
    | Some ec ->
      let st, r = fallible_call c in
      ignore r;
      else_of_status st ec)
  | S_if i -> if_ s.spos i
  | S_while (cond, body) ->
    let l = s.spos.line in
    line "while (1) {";
    braces (fun () ->
        let c = ex cond in
        cur_line := l;
        line (Printf.sprintf "if (!%s) break;" c);
        block body);
    at body.close;
    line "}"
  | S_for f ->
    let l = s.spos.line in
    let t = match f.flocal with Some x -> x.lty | None -> Int I64 in
    let ct = cty t in
    let lo = ex f.lo in
    let hi = ex f.hi in
    cur_line := l;
    let c = tmp ct lo in
    let h = tmp ct hi in
    line "while (1) {";
    braces (fun () ->
        cur_line := l;
        let k = tmp "bool" (Printf.sprintf "%s < %s" c h) in
        line (Printf.sprintf "if (!%s) break;" k);
        line (Printf.sprintf "%s v_%s = %s;" ct f.fvar c);
        let one = match t with Int k when not (signed k) -> "1u" | _ -> "1" in
        let ik = match t with Int k -> iname k | _ -> "i64" in
        line (Printf.sprintf "%s = motl_add_%s(%s, %s);" c ik c one);
        block f.fbody);
    at f.fbody.close;
    line "}"
  | S_match (v, arms, els, close) ->
    let x = ex v in
    let t = v.ety in
    let x = match Check.lit_of v with Some _ -> tmp (cty t) x | None -> x in
    let l = s.spos.line in
    let enum = match t with Enum _ -> true | _ -> false in
    let rec chain = function
      | [] -> (match els with Some (_, b) -> block b | None -> ())
      | [ arm ] when enum && els = None ->
        (* every variant is covered: the last arm needs no test *)
        block arm.ablock
      | arm :: rest ->
        cur_line := arm.wpos.line;
        let tests =
          List.map
            (fun (ve : expr) ->
              let a = ex ve in
              let a = if Check.lit_of ve <> None then tmp (cty t) a else a in
              tmp "bool" (Printf.sprintf "%s == %s" x a))
            arm.values
        in
        let c = match tests with [ one ] -> one | _ -> tmp "bool" (String.concat " || " tests) in
        line (Printf.sprintf "if (%s) {" c);
        braces (fun () -> block arm.ablock);
        cur_line := arm.wpos.line;
        if rest = [] && els = None then line "}"
        else begin
          line "} else {";
          braces (fun () -> chain rest);
          at close;
          line "}"
        end
    in
    ignore l;
    (match arms with [ _ ] when enum && els = None -> line (Printf.sprintf "(void)%s;" x) | _ -> ());
    chain arms
  | S_return eo -> (
    match eo with
    | None -> line (if !cur_fails then "return 0u;" else "return;")
    | Some e ->
      let a = ex e in
      if !cur_fails then begin
        line (Printf.sprintf "*t_0 = %s;" a);
        line "return 0u;"
      end
      else line (Printf.sprintf "return %s;" a))
  | S_fail e -> (
    match e.e with
    | E_path { res = R_variant (_, i); parts; skip; _ } when List.length parts = skip ->
      line (Printf.sprintf "return %du;" (i + 1))
    | _ ->
      let a = ex e in
      let r = tmp "uint32_t" (Printf.sprintf "motl_add_u32(%s, 1u)" a) in
      line (Printf.sprintf "return %s;" r))
  | S_break -> line "break;"
  | S_continue -> line "continue;"

and if_ (p : Diag.pos) (i : if_stmt) =
  cur_line := p.line;
  let c = ex i.cond in
  line (Printf.sprintf "if (%s) {" c);
  braces (fun () -> block i.then_);
  at i.then_.close;
  match i.else_ with
  | None -> line "}"
  | Some (Else_block b) ->
    line "} else {";
    braces (fun () -> block b);
    at b.close;
    line "}"
  | Some (Else_if (p2, i2)) ->
    line "} else {";
    braces (fun () -> if_ p2 i2);
    at i.then_.close;
    line "}"

(* ------------------------------------------------------------- functions *)

let param_c (pm, pt, pname) =
  match (pm, pt) with
  | M_inout, Slice _ -> cty ~writable:true pt ^ " v_" ^ pname
  | M_inout, _ -> cty pt ^ " *v_" ^ pname
  | _ -> cty pt ^ " v_" ^ pname

let fn_header cname (sg : fsig) =
  let ps = List.map param_c sg.sparams in
  let ps, ret =
    match sg.sfails with
    | Some _ -> ((if sg.sret = Void then ps else ps @ [ cty sg.sret ^ " *t_0" ]), "uint32_t")
    | None -> (ps, cty sg.sret)
  in
  Printf.sprintf "static %s %s(%s)" ret cname (match ps with [] -> "void" | _ -> String.concat ", " ps)

type unit_fn = { cname : string; header : string; body : block; fmod : Prog.modinfo; fails : bool; ret : ty }

let emit_fn (u : unit_fn) =
  cur_mod := Some u.fmod;
  line_path := u.fmod.line_path;
  cur_fails := u.fails;
  cur_ret := u.ret;
  temp := 0;
  depth := 1;
  Printf.bprintf out "\n%s {\n" u.header;
  block u.body;
  cur_line := u.body.close.line;
  if u.fails && u.ret = Void then line "return 0u;"
  else if u.ret <> Void then line "motl_trap_internal();";
  depth := 0;
  line "}"

(* Emits a checked program; [tests]: a test build. *)
let emit (p : Prog.t) ~(tests : bool) : string =
  prog := p;
  Buffer.clear out;
  Buffer.clear types_buf;
  Buffer.clear consts_buf;
  Hashtbl.reset defined;
  Hashtbl.reset used_consts;
  (* reachable functions *)
  let edges = !Check.edges in
  let reach = Hashtbl.create 32 in
  let rec visit k =
    if not (Hashtbl.mem reach k) then begin
      Hashtbl.replace reach k ();
      List.iter (fun (a, b, _, _, _) -> if a = k then visit b) edges
    end
  in
  if tests then List.iter (fun (t : Prog.test) -> visit (t.tmod, Check.test_key t.index)) p.tests
  else visit ("main", "main");
  let units = ref [] in
  List.iter
    (fun (mi : Prog.modinfo) ->
      List.iter
        (fun (name, it) ->
          match it with
          | Prog.Fn { f; sg } when Hashtbl.mem reach (mi.mpath, name) ->
            let cname = Prog.c_item_name mi.mpath name in
            units := { cname; header = fn_header cname sg; body = f.body; fmod = mi; fails = sg.sfails <> None; ret = sg.sret } :: !units
          | _ -> ())
        mi.order)
    p.modules;
  if tests then
    List.iter
      (fun (t : Prog.test) ->
        match Prog.find_module p t.tmod with
        | Some mi ->
          let cname = "t_" ^ string_of_int t.index in
          units := { cname; header = Printf.sprintf "static void %s(void)" cname; body = t.tbody; fmod = mi; fails = false; ret = Void } :: !units
        | None -> ())
      p.tests;
  let units = List.rev !units in
  (* headers first, so their types are defined *)
  let protos = List.map (fun u -> u.header ^ ";\n") units in
  List.iter emit_fn units;
  let b = Buffer.create (Buffer.length out + 8192) in
  Buffer.add_string b "/* Generated by the OCaml MotL compiler. */\n#include \"motl_rt.h\"\n";
  Buffer.add_buffer b types_buf;
  Buffer.add_string b "\n";
  Buffer.add_buffer b consts_buf;
  Buffer.add_string b "\n";
  List.iter (Buffer.add_string b) protos;
  Buffer.add_buffer b out;
  if tests then begin
    let n = List.length p.tests in
    let names =
      List.map
        (fun (t : Prog.test) -> c_string (t.tmod ^ ": " ^ utf8 t.desc))
        p.tests
    in
    Printf.bprintf b "\nstatic const char *const t_0names[%d] = { %s };\n" (max n 1)
      (if n = 0 then "\"\"" else String.concat ", " names);
    Buffer.add_string b "\nint main(int argc, char **argv) {\n    motl_start();\n";
    Printf.bprintf b "    motl_test_start(argc, argv, %du, t_0names);\n" n;
    Buffer.add_string b "    int64_t t_0next = motl_test_next();\n    switch (t_0next) {\n";
    List.iter (fun (t : Prog.test) -> Printf.bprintf b "    case %d:\n        t_%d();\n        break;\n" t.index t.index) p.tests;
    Buffer.add_string b "    default:\n        motl_trap_internal();\n    }\n    motl_test_pass();\n}\n"
  end
  else Buffer.add_string b "\nint main(void) {\n    motl_start();\n    m_main();\n    return motl_finish();\n}\n";
  Buffer.contents b
