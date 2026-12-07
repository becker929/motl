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
  | G_eq -> "a number, bool or choice"
  | G_expect_eq -> "an integer or bool"

let slice_u8 = Slice (Int U8)
let u64 = Int U64
let u32 = Int U32
let fe n = Some (Enum { tmod = ""; tname = n })

let table : (string * kind) list =
  List.map (fun n -> (n, Shared (G_num, 2, R_same))) [ "add"; "subtract"; "multiply" ]
  @ [ ("negate", Shared (G_neg, 1, R_same)); ("divide", Shared (G_float, 2, R_same)) ]
  @ List.map (fun n -> (n, Shared (G_int, 2, R_same)))
      [ "divide_truncate"; "divide_floor"; "remainder"; "modulo"; "wrap_add"; "wrap_subtract"; "wrap_multiply" ]
  @ List.map (fun n -> (n, Shared (G_uint, 2, R_same))) [ "bit_and"; "bit_or"; "bit_exclusive_or"; "shift_left"; "shift_right" ]
  @ [ ("bit_not", Shared (G_uint, 1, R_same)); ("fused_multiply_add", Shared (G_float, 3, R_same)) ]
  @ List.map (fun n -> (n, Shared (G_eq, 2, R_bool))) [ "equal"; "not_equal" ]
  @ List.map (fun n -> (n, Shared (G_cmp, 2, R_bool))) [ "less"; "less_or_equal"; "greater"; "greater_or_equal" ]
  @ [ ("and", Fixed ([ (M_let, Bool, "left"); (M_let, Bool, "right") ], Bool, None));
      ("or", Fixed ([ (M_let, Bool, "left"); (M_let, Bool, "right") ], Bool, None));
      ("not", Fixed ([ (M_let, Bool, "value") ], Bool, None));
      ("length", Len); ("fill", Fill); ("bytes_of", Bytes_of); ("is_some", Is_some);
      ("swap_elements", Swap_elems);
      ("copy_bytes",
        Fixed ([ (M_inout, slice_u8, "destination"); (M_let, u64, "position"); (M_let, slice_u8, "source") ], u64, fe "format_error"));
      ("print", Print);
      ("print_i64", Fixed ([ (M_let, Int I64, "value") ], Void, None));
      ("print_u64", Fixed ([ (M_let, u64, "value") ], Void, None));
      ("print_bool", Fixed ([ (M_let, Bool, "value") ], Void, None));
      ("print_bytes", Fixed ([ (M_let, slice_u8, "bytes") ], Void, None));
      ("exit", Fixed ([ (M_let, Int I64, "code") ], Void, None));
      ("expect", Fixed ([ (M_let, Bool, "condition") ], Void, None));
      ("expect_equal", Shared (G_expect_eq, 2, R_void));
      (* section 9 *)
      ("write_standard_output", Fixed ([ (M_let, slice_u8, "bytes") ], u64, fe "io_error"));
      ("file_open_read", Fixed ([ (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_create", Fixed ([ (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_open_under",
        Fixed ([ (M_let, slice_u8, "root"); (M_let, slice_u8, "path") ], Handle H_file, fe "file_error"));
      ("file_size", Fixed ([ (M_inout, Handle H_file, "handle") ], u64, fe "file_error"));
      ("file_read", Fixed ([ (M_inout, Handle H_file, "handle"); (M_inout, slice_u8, "buffer") ], u64, fe "file_error"));
      ("file_write", Fixed ([ (M_inout, Handle H_file, "handle"); (M_let, slice_u8, "bytes") ], u64, fe "file_error"));
      ("file_close", Fixed ([ (M_sink, Handle H_file, "handle") ], Void, fe "file_error"));
      ("tcp_listen",
        Fixed ([ (M_let, Array (4L, Int U8), "address"); (M_let, Int U16, "port"); (M_let, u32, "backlog") ],
          Handle H_listener, fe "net_error"));
      ("tcp_accept", Fixed ([ (M_inout, Handle H_listener, "server") ], Handle H_conn, fe "net_error"));
      ("connection_read",
        Fixed ([ (M_inout, Handle H_conn, "peer"); (M_inout, slice_u8, "buffer"); (M_let, u32, "timeout_milliseconds") ], u64,
          fe "net_error"));
      ("connection_write",
        Fixed ([ (M_inout, Handle H_conn, "peer"); (M_let, slice_u8, "bytes"); (M_let, u32, "timeout_milliseconds") ], u64,
          fe "net_error"));
      ("connection_close",
        Fixed ([ (M_sink, Handle H_conn, "peer"); (M_let, u32, "linger_milliseconds") ], Void, fe "net_error"));
      ("connection_abort", Fixed ([ (M_sink, Handle H_conn, "peer") ], Void, None));
      ("listener_close", Fixed ([ (M_sink, Handle H_listener, "server") ], Void, fe "net_error"));
      ("clock_monotonic_nanoseconds", Fixed ([], u64, None));
      ("sleep_milliseconds", Fixed ([ (M_let, u32, "milliseconds") ], Void, None));
      ("format_u64",
        Fixed ([ (M_inout, slice_u8, "buffer"); (M_let, u64, "position"); (M_let, u64, "value") ], u64, fe "format_error"));
    ]

let names = List.map fst table

(* The runtime keeps the short C names of its functions (SPEC section 14.2). *)
let runtime_name = function
  | "subtract" -> "sub"
  | "multiply" -> "mul"
  | "negate" -> "neg"
  | "divide" -> "div"
  | "divide_truncate" -> "div_trunc"
  | "divide_floor" -> "div_floor"
  | "remainder" -> "rem"
  | "modulo" -> "mod"
  | "wrap_subtract" -> "wrap_sub"
  | "wrap_multiply" -> "wrap_mul"
  | "bit_exclusive_or" -> "bit_xor"
  | "shift_left" -> "shl"
  | "shift_right" -> "shr"
  | "fused_multiply_add" -> "fma"
  | "equal" -> "eq"
  | "not_equal" -> "ne"
  | "less" -> "lt"
  | "less_or_equal" -> "le"
  | "greater" -> "gt"
  | "greater_or_equal" -> "ge"
  | "length" -> "len"
  | "swap_elements" -> "swap_elems"
  | "expect_equal" -> "expect_eq"
  | "write_standard_output" -> "write_stdout"
  | "connection_read" -> "conn_read"
  | "connection_write" -> "conn_write"
  | "connection_close" -> "conn_close"
  | "connection_abort" -> "conn_abort"
  | "clock_monotonic_nanoseconds" -> "clock_mono_ns"
  | "sleep_milliseconds" -> "sleep_ms"
  | n -> n
let is_builtin n = List.mem_assoc n table
let find n = List.assoc_opt n table

let mode_word = function M_let -> "" | M_inout -> "inout " | M_sink -> "sink "

(* A user or runtime signature, `name takes param: type, ... returns type fails error`. *)
let signature_text name (params : (mode * ty * string) list) ret fails =
  Printf.sprintf "`%s%s%s%s`" name
    (if params = [] then ""
     else " takes " ^ String.concat ", " (List.map (fun (m, t, n) -> mode_word m ^ n ^ ": " ^ bare t) params))
    (if ret = Void then "" else " returns " ^ bare ret)
    (match fails with None -> "" | Some e -> " fails " ^ bare e)

(* ${signature} of a built-in. *)
let signature name =
  match name with
  | "and" | "or" -> "`" ^ name ^ "(bool, bool)`, which returns `bool`"
  | "not" -> "`not(bool)`, which returns `bool`"
  | "print" -> "`print takes text: string`"
  | "print_i64" -> "`print_i64 takes value: i64`"
  | "print_u64" -> "`print_u64 takes value: u64`"
  | "print_bool" -> "`print_bool takes value: bool`"
  | "print_bytes" -> "`print_bytes takes bytes: slice of u8`"
  | "exit" -> "`exit takes code: i64`"
  | "expect" -> "`expect takes condition: bool`"
  | "length" -> "`length takes values: array returns u64`"
  | "is_some" -> "`is_some takes value: optional returns bool`"
  | "swap_elements" -> "`swap_elements takes inout values: array, first: u64, second: u64`"
  | "copy_bytes" -> "`copy_bytes takes inout destination: slice of u8, position: u64, source: slice of u8 returns u64 fails format_error`"
  | "bytes_of" -> "`bytes_of takes text: string`"
  | "fill" -> "`fill takes value`"
  | "add" | "subtract" | "multiply" -> Printf.sprintf "`%s(..., ...)`, where both are the same number type" name
  | "wrap_add" | "wrap_subtract" | "wrap_multiply" | "divide_truncate" | "divide_floor" | "remainder" | "modulo" ->
    Printf.sprintf "`%s(..., ...)`, where both are the same integer type" name
  | "divide" -> "`divide(..., ...)`, where both are the same float type"
  | "negate" -> "`negate(...)`, where it is a signed integer or a float"
  | "bit_and" | "bit_or" | "bit_exclusive_or" | "shift_left" | "shift_right" ->
    Printf.sprintf "`%s(..., ...)`, where both are the same unsigned type" name
  | "bit_not" -> "`bit_not(...)`, where it is an unsigned type"
  | "fused_multiply_add" -> "`fused_multiply_add(..., ..., ...)`, where all three are the same float type"
  | "equal" | "not_equal" -> Printf.sprintf "`%s(..., ...)`, where both are the same number type, `bool`, or choice" name
  | "less" | "less_or_equal" | "greater" | "greater_or_equal" -> Printf.sprintf "`%s(..., ...)`, where both are the same number type" name
  | "expect_equal" -> "`expect_equal(got: ..., expected: ...)`, where both are the same integer type or `bool`"
  | _ -> (
    match find name with
    | Some (Fixed (ps, r, f)) -> signature_text name ps r f
    | _ -> "`" ^ name ^ "`")

(* SPEC sections 6 and 9: the labels of a built-in's arguments. *)
let labels name =
  match (name, find name) with
  | "fused_multiply_add", _ -> [ "first"; "second"; "third" ]
  | "expect_equal", _ -> [ "got"; "expected" ]
  | ("negate" | "bit_not" | "not" | "fill" | "is_some" | "print_i64" | "print_u64" | "print_bool"), _ -> [ "value" ]
  | ("print" | "bytes_of"), _ -> [ "text" ]
  | "print_bytes", _ -> [ "bytes" ]
  | "exit", _ -> [ "code" ]
  | "expect", _ -> [ "condition" ]
  | "length", _ -> [ "values" ]
  | "swap_elements", _ -> [ "values"; "first"; "second" ]
  | ("and" | "or"), _ -> [ "left"; "right" ]
  | _, Some (Shared (_, 2, _)) -> [ "left"; "right" ]
  | _, Some (Fixed (ps, _, _)) -> List.map (fun (_, _, n) -> n) ps
  | _ -> []

(* The arity of a built-in. *)
let arity = function
  | Shared (_, n, _) -> n
  | Fixed (ps, _, _) -> List.length ps
  | Len | Fill | Bytes_of | Is_some | Print -> 1
  | Swap_elems -> 3

(* SPEC 7.1: reserved words. *)
let future_words = [ "loop"; "until"; "repeat"; "foreach"; "switch"; "case"; "select"; "elif"; "elsif"; "elseif" ]

let reserved_key name =
  if List.mem name builtin_type_names then Some "reserved_name.type"
  else if List.mem name future_words then Some "reserved_name.future"
  else if is_builtin name then Some "reserved_name.builtin"
  else None
