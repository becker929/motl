(* SPEC section 4: the syntax tree. Every node keeps the position the
   checker reports errors at. *)

type pos = Diag.pos

type expr =
  | Int of int64 * pos
  | Str of int list * pos
  | Bool of bool * pos
  | Var of string * pos
  | Call of call

and call = { callee : string; cpos : pos; args : expr list }

type stmt =
  | Decl of decl                         (* let or var *)
  | Assign of string * pos * expr
  | Discard of pos * expr
  | If of if_stmt
  | While of pos * expr * block
  | Return of pos * expr option
  | Call_stmt of call

and decl = {
  mutable_ : bool;
  dpos : pos;      (* the let/var keyword *)
  name : string;
  npos : pos;
  ty : string;
  tpos : pos;
  init : expr;
}

and if_stmt = { ipos : pos; cond : expr; then_ : block; else_ : else_part option }
and else_part = Else_block of block | Else_if of if_stmt
and block = { stmts : stmt list; close : pos }

type param = { pname : string; ppos : pos; pty : string; ptpos : pos }

type func = {
  fname : string;
  fpos : pos;
  params : param list;
  ret : (string * pos) option;
  body : block;
}

let expr_pos = function
  | Int (_, p) | Str (_, p) | Bool (_, p) | Var (_, p) -> p
  | Call c -> c.cpos

let stmt_pos = function
  | Decl d -> d.dpos
  | Assign (_, p, _) | Discard (p, _) | While (p, _, _) | Return (p, _) -> p
  | If i -> i.ipos
  | Call_stmt c -> c.cpos
