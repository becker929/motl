(* SPEC sections 6 and 9: the built-in operations and runtime functions,
   with their MESSAGES.md signature texts. *)

open Ty

(* The types an operation over several types accepts (SPEC section 6). *)
type group = G_num | G_int | G_uint | G_neg | G_float | G_eq | G_cmp | G_expect_eq

type result = R_same | R_bool | R_void

type kind =
  | Shared of group * int * result     (* all arguments share one type; arity *)
  | Fixed of (mode * ty * string) list * ty * ty option  (* params, result, fails *)
  | Len | Fill | Bytes_of | Is_some | Swap_elems | Print

let group_accepts g t =
  match (g, t) with
  | G_num, (Int _ | Float _) -> true
  | G_int, Int _ -> true
  | G_uint, Int k -> not (signed k)
  | G_neg, Int k -> signed k
  | G_neg, Float _ -> true
  | G_float, Float _ -> true
  | G_eq, (Int _ | Float _ | Bool | Enum _) -> true
  | G_cmp, (Int _ | Float _) -> true
  | G_expect_eq, (Int _ | Bool) -> true
  | _ -> false

(* ${expected} for argument 1 *)
let group_phrase = function
  | G_num | G_cmp -> "a number"
  | G_int -> "an integer"
  | G_uint -> "an unsigned integer"
  | G_neg -> "a signed integer or float"
  | G_float -> "a float"
  | G_eq -> "a number, bool or enum"
  | G_expect_eq -> "an integer or bool"

let slice_u8 = Slice (Int U8)
let u64 = Int U64
let u32 = Int U32
let fe n = Some (Enum { tmod = ""; tname = n })

let table : (string * kind) list =
  List.map (fun n -> (n, Shared (G_num, 2, R_same))) [ "add"; "sub"; "mul" ]
  @ [ ("neg", Shared (G_neg, 1, R_same)); ("div", Shared (G_float, 2, R_same)) ]
  @ List.map (fun n -> (n, Shared (G_int, 2, R_same)))
      [ "div_trunc"; "div_floor"; "rem"; "mod"; "wrap_add"; "wrap_sub"; "wrap_mul" ]
  @ List.map (fun n -> (n, Shared (G_uint, 2, R_same))) [ "bit_and"; "bit_or"; "bit_xor"; "shl"; "shr" ]
  @ [ ("bit_not", Shared (G_uint, 1, R_same)); ("fma", Shared (G_float, 3, R_same)) ]
  @ List.map (fun n -> (n, Shared (G_eq, 2, R_bool))) [ "eq"; "ne" ]
  @ List.map (fun n -> (n, Shared (G_cmp, 2, R_bool))) [ "lt"; "le"; "gt"; "ge" ]
  @ [ ("and", Fixed ([ (M_let, Bool, ""); (M_let, Bool, "") ], Bool, None));
      ("or", Fixed ([ (M_let, Bool, ""); (M_let, Bool, "") ], Bool, None));
      ("not", Fixed ([ (M_let, Bool, "") ], Bool, None));
      ("len", Len); ("fill", Fill); ("bytes_of", Bytes_of); ("is_some", Is_some);
      ("swap_elems", Swap_elems);
      ("copy_bytes",
        Fixed ([ (M_inout, slice_u8, "dst"); (M_let, u64, "pos"); (M_let, slice_u8, "src") ], u64, fe "format_error"));
      ("print", Print);
      ("print_i64", Fixed ([ (M_let, Int I64, "") ], Void, None));
      ("print_u64", Fixed ([ (M_let, u64, "") ], Void, None));
      ("print_bool", Fixed ([ (M_let, Bool, "") ], Void, None));
      ("print_bytes", Fixed ([ (M_let, slice_u8, "") ], Void, None));
      ("exit", Fixed ([ (M_let, Int I64, "") ], Void, None));
      ("expect", Fixed ([ (M_let, Bool, "") ], Void, None));
      ("expect_eq", Shared (G_expect_eq, 2, R_void));
      (* section 9 *)
      ("write_stdout", Fixed ([ (M_let, slice_u8, "bytes") ], u64, fe "io_error"));
      ("file_open_read", Fixed ([ (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_create", Fixed ([ (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_open_under",
        Fixed ([ (M_let, slice_u8, "root"); (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_size", Fixed ([ (M_inout, Handle H_file, "handle") ], u64, fe "file_error"));
      ("file_read", Fixed ([ (M_inout, Handle H_file, "handle"); (M_inout, slice_u8, "buf") ], u64, fe "file_error"));
      ("file_write", Fixed ([ (M_inout, Handle H_file, "handle"); (M_let, slice_u8, "bytes") ], u64, fe "file_error"));
      ("file_close", Fixed ([ (M_sink, Handle H_file, "handle") ], Void, fe "file_error"));
      ("tcp_listen",
        Fixed ([ (M_let, Array (4L, Int U8), "address"); (M_let, Int U16, "port"); (M_let, u32, "backlog") ],
          Handle H_listener, fe "net_error"));
      ("tcp_accept", Fixed ([ (M_inout, Handle H_listener, "server") ], Handle H_conn, fe "net_error"));
      ("conn_read",
        Fixed ([ (M_inout, Handle H_conn, "peer"); (M_inout, slice_u8, "buf"); (M_let, u32, "timeout_ms") ], u64,
          fe "net_error"));
      ("conn_write",
        Fixed ([ (M_inout, Handle H_conn, "peer"); (M_let, slice_u8, "bytes"); (M_let, u32, "timeout_ms") ], u64,
          fe "net_error"));
      ("conn_close", Fixed ([ (M_sink, Handle H_conn, "peer"); (M_let, u32, "linger_ms") ], Void, fe "net_error"));
      ("conn_abort", Fixed ([ (M_sink, Handle H_conn, "peer") ], Void, None));
      ("listener_close", Fixed ([ (M_sink, Handle H_listener, "server") ], Void, fe "net_error"));
      ("clock_mono_ns", Fixed ([], u64, None));
      ("sleep_ms", Fixed ([ (M_let, u32, "ms") ], Void, None));
      ("format_u64",
        Fixed ([ (M_inout, slice_u8, "buf"); (M_let, u64, "pos"); (M_let, u64, "value") ], u64, fe "format_error"));
    ]

let names = List.map fst table
let is_builtin n = List.mem_assoc n table
let find n = List.assoc_opt n table

let mode_word = function M_let -> "" | M_inout -> "inout " | M_sink -> "sink "

(* A user or runtime signature, `name(param: type, ...): type fails error`. *)
let signature_text name (params : (mode * ty * string) list) ret fails =
  Printf.sprintf "`%s(%s)%s%s`" name
    (String.concat ", " (List.map (fun (m, t, n) -> mode_word m ^ n ^ ": " ^ bare t) params))
    (if ret = Void then "" else ": " ^ bare ret)
    (match fails with None -> "" | Some e -> " fails " ^ bare e)

(* ${signature} of a built-in. *)
let signature name =
  match name with
  | "and" | "or" -> "`" ^ name ^ "(bool, bool): bool`"
  | "not" -> "`not(bool): bool`"
  | "print" -> "`print(string)`"
  | "print_i64" -> "`print_i64(i64)`"
  | "print_u64" -> "`print_u64(u64)`"
  | "print_bool" -> "`print_bool(bool)`"
  | "print_bytes" -> "`print_bytes([]u8)`"
  | "exit" -> "`exit(i64)`"
  | "expect" -> "`expect(bool)`"
  | "len" -> "`len(array): u64`"
  | "is_some" -> "`is_some(optional): bool`"
  | "swap_elems" -> "`swap_elems(inout array, u64, u64)`"
  | "copy_bytes" -> "`copy_bytes(inout dst: []u8, pos: u64, src: []u8): u64 fails format_error`"
  | "bytes_of" -> "`bytes_of(\"text\")`"
  | "fill" -> "`fill(value)`"
  | "add" | "sub" | "mul" -> Printf.sprintf "`%s(aa, bb)`, where both are the same number type" name
  | "wrap_add" | "wrap_sub" | "wrap_mul" | "div_trunc" | "div_floor" | "rem" | "mod" ->
    Printf.sprintf "`%s(aa, bb)`, where both are the same integer type" name
  | "div" -> "`div(aa, bb)`, where both are the same float type"
  | "neg" -> "`neg(aa)`, where it is a signed integer or a float"
  | "bit_and" | "bit_or" | "bit_xor" | "shl" | "shr" ->
    Printf.sprintf "`%s(aa, bb)`, where both are the same unsigned type" name
  | "bit_not" -> "`bit_not(aa)`, where it is an unsigned type"
  | "fma" -> "`fma(aa, bb, cc)`, where all three are the same float type"
  | "eq" | "ne" -> Printf.sprintf "`%s(aa, bb)`, where both are the same number type, `bool`, or enum" name
  | "lt" | "le" | "gt" | "ge" -> Printf.sprintf "`%s(aa, bb)`, where both are the same number type" name
  | "expect_eq" -> "`expect_eq(got, expected)`, where both are the same integer type or `bool`"
  | _ -> (
    match find name with
    | Some (Fixed (ps, r, f)) -> signature_text name ps r f
    | _ -> "`" ^ name ^ "`")

(* The arity of a built-in. *)
let arity = function
  | Shared (_, n, _) -> n
  | Fixed (ps, _, _) -> List.length ps
  | Len | Fill | Bytes_of | Is_some | Print -> 1
  | Swap_elems -> 3

(* SPEC 7.1: reserved words. *)
let future_words = [ "loop"; "do"; "until"; "repeat"; "foreach"; "switch"; "case"; "select"; "elif"; "elsif"; "elseif" ]

let reserved_key name =
  if List.mem name builtin_type_names then Some "reserved_name.type"
  else if List.mem name future_words then Some "reserved_name.future"
  else if is_builtin name then Some "reserved_name.builtin"
  else None
