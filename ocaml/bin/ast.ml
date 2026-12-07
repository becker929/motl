(* SPEC section 4: the syntax tree. Every node keeps the positions the
   checker reports errors at. *)

type pos = Diag.pos

(* A type as written. [text] is its source text. *)
type texpr = { t : tkind; tpos : pos; ttext : string }

and tkind =
  | T_array of string * pos * texpr  (* the INT as written, its position, element *)
  | T_slice of texpr
  | T_opt of texpr
  | T_name of string                  (* at tpos *)
  | T_qual of string * string * pos   (* module, name, position of name *)

type mode = Ty.mode = M_let | M_inout | M_sink

(* A function's signature, for checking calls and for messages. *)
type fsig = {
  smod : string;                          (* module path *)
  sname : string;
  sparams : (mode * Ty.ty * string) list;
  sret : Ty.ty;                           (* Void if none *)
  sfails : Ty.ty option;
  stext : string;                         (* ${signature} *)
}

type lkind = L_param of mode | L_let | L_var | L_for | L_binding

(* A parameter, local, for variable or else binding. *)
type local = {
  lname : string;
  lty : Ty.ty;
  lkind : lkind;
  ltext : string;  (* the declared type as written *)
  lpos : pos;
  mutable read : bool;
  mutable assigned : bool;
}

(* What a path's first name (and the parts it consumes) resolved to. *)
type root =
  | R_none
  | R_local of local
  | R_const of string * string            (* module, name *)
  | R_variant of Ty.tref * int            (* enum, ordinal *)
  | R_fn of fsig
  | R_builtin of string

type expr = {
  mutable e : ekind; (* a call on a struct becomes E_struct when checked (SPEC section 8.2) *)
  epos : pos;
  etext : string; (* source text *)
  mutable ety : Ty.ty;
  mutable eclose : pos; (* E_call: the ) *)
}

and ekind =
  | E_int of string                   (* the token text *)
  | E_float of string
  | E_str of int list
  | E_bool of bool
  | E_none
  | E_some of expr
  | E_conv of string * texpr * expr   (* convert / truncate / bitcast *)
  | E_array of expr list
  | E_path of path
  | E_call of path * pos * arg list   (* callee, position of (, arguments *)
  | E_struct of path * pos * field_init list * pos  (* path, (, fields, ) *)

and path = {
  root : string;
  rpos : pos;
  parts : part list;
  ptext : string;
  mutable res : root;
  mutable skip : int;  (* leading parts consumed by [res] *)
}

and part =
  | P_field of string * pos           (* .name, at the name *)
  | P_index of pos * expr             (* at, its position *)
  | P_slice of pos * expr * pos * expr  (* from at pos, lo, to at pos, hi *)

and arg = { mode : mode; mpos : pos (* the mode keyword, or the value *); value : expr; label : string; label_pos : pos }

and field_init = { fname : string; fpos : pos; fvalue : expr; fmode : mode; fmpos : pos }

type binding = B_name of string * pos (* else as NAME *) | B_none

type else_clause = { else_pos : pos; binding : binding; eblock : block; mutable blocal : local option }

and stmt = { s : skind; spos : pos (* first token *) }

and skind =
  | S_decl of decl
  | S_assign of path * pos * expr     (* target, to, value *)
  | S_discard of expr
  | S_call of expr * else_clause option  (* an E_call *)
  | S_if of if_stmt
  | S_while of expr * block
  | S_for of for_stmt
  | S_match of expr * arm list * (pos * block) option * pos  (* value, arms, else, end *)
  | S_return of expr option
  | S_fail of expr
  | S_break
  | S_continue

and decl = {
  mutable_ : bool;
  name : string;
  npos : pos;
  ty : texpr;
  init : expr;
  els : else_clause option;
  mutable dty : Ty.ty;
  mutable dlocal : local option;
}

and for_stmt = { fvar : string; fvpos : pos; lo : expr; hi : expr; fbody : block; mutable flocal : local option }

and if_stmt = { cond : expr; then_ : block; else_ : else_part option }
and else_part = Else_block of block | Else_if of pos * if_stmt
and arm = { wpos : pos; values : expr list; ablock : block }
and block = { stmts : stmt list; open_ : pos; close : pos }

type param = { pmode : mode; pname : string; ppos : pos; pty : texpr }

let mk_expr e epos etext = { e; epos; etext; ety = Ty.Poison; eclose = epos }

type func = {
  fname_ : string;
  fpos_ : pos;
  params : param list;
  ret : texpr option;
  fails : texpr option;
  body : block;
  fpub : bool;
}

type item =
  | I_fn of func
  | I_struct of { sname : string; spos_ : pos; fields : (string * pos * texpr) list; spub : bool }
  | I_enum of { ename : string; epos_ : pos; variants : (string * pos) list; epub : bool }
  | I_const of { cname : string; cpos : pos; cty : texpr; cvalue : expr; cpub : bool }
  | I_test of { desc : int list; dpos : pos; tbody : block }

type use_decl = { uparts : (string * pos) list }

type file = { uses : use_decl list; items : item list }
