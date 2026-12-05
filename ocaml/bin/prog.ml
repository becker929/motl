(* The program being compiled: its modules, their items, and the facts the
   checker settles for the emitter. *)

open Ast

type item_info =
  | Fn of { f : func; mutable sg : fsig }
  | St of { sname : string; spos : pos; spub : bool; sfields : (string * pos * texpr) list }
  | En of { ename : string; epos : pos; epub : bool; variants : (string * pos) list }
  | Co of { cname : string; cpos : pos; cpub : bool; cty_text : texpr; cvalue : expr; mutable cty : Ty.ty }

type test = { tmod : string; desc : int list; dpos : pos; tbody : block; index : int }

type modinfo = {
  mpath : string;          (* "main", "net.http" *)
  file : string;           (* path relative to the package directory; "" for a single file *)
  line_path : string;      (* the path #line names *)
  end_pos : pos;
  ast : file;
  mutable use_names : (string * string * pos) list;  (* use name, module path, first part *)
  items : (string, item_info) Hashtbl.t;
  mutable order : (string * item_info) list;  (* items in source order *)
}

type t = {
  modules : modinfo list;  (* in module order *)
  single : bool;           (* motlc FILE *)
  structs : (Ty.tref, (string * Ty.ty) list) Hashtbl.t;
  enums : (Ty.tref, string list) Hashtbl.t;
  mutable tests : test list;  (* in check order *)
}

let find_module (p : t) path = List.find_opt (fun m -> m.mpath = path) p.modules

let item (p : t) mpath name =
  match find_module p mpath with Some m -> Hashtbl.find_opt m.items name | None -> None

let item_pub = function
  | Fn { f; _ } -> f.fpub
  | St { spub; _ } -> spub
  | En { epub; _ } -> epub
  | Co { cpub; _ } -> cpub

let item_kind = function Fn _ -> "function" | St _ -> "struct" | En _ -> "choice" | Co _ -> "constant"

let item_pos = function
  | Fn { f; _ } -> f.fpos_
  | St { spos; _ } -> spos
  | En { epos; _ } -> epos
  | Co { cpos; _ } -> cpos

(* C names, SPEC section 14.2. *)
let c_item_name mpath name =
  if mpath = "main" then "m_" ^ name else "m_" ^ Str_util.replace_all mpath "." "__" ^ "__" ^ name
